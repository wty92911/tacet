use crate::ProbeError;
use crate::system::{detect_transport, query_anthropic_routes, query_system_proxy};
use chrono::Utc;
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tacet_core::model::{EgressSnapshot, Ipv6Egress};

const CLAUDE_TRACE_URL: &str = "https://claude.ai/cdn-cgi/trace";
const ANTHROPIC_TRACE_URL: &str = "https://www.anthropic.com/cdn-cgi/trace";
const IPV6_CHECK_URL: &str = "https://api6.ipify.org";
const GENERAL_IPINFO_URL: &str = "https://ipinfo.io/json";

#[derive(Debug, Clone)]
struct GeoEnrichment {
    country: Option<String>,
    region: Option<String>,
    city: Option<String>,
    asn: Option<String>,
    isp: Option<String>,
}

#[derive(Debug, Deserialize)]
struct IpInfoResponse {
    ip: Option<String>,
    country: Option<String>,
    region: Option<String>,
    city: Option<String>,
    org: Option<String>,
}

#[derive(Debug, Deserialize)]
struct IpWhoResponse {
    success: Option<bool>,
    country_code: Option<String>,
    region: Option<String>,
    city: Option<String>,
    connection: Option<IpWhoConnection>,
}

#[derive(Debug, Deserialize)]
struct IpWhoConnection {
    asn: Option<u64>,
    isp: Option<String>,
    org: Option<String>,
}

#[derive(Debug, Default)]
struct CachedClient {
    proxy_key: Option<String>,
    client: Option<Client>,
}

#[derive(Debug, Default)]
pub struct EgressProber {
    geo_cache: Mutex<HashMap<IpAddr, GeoEnrichment>>,
    pooled: Mutex<CachedClient>,
}

impl EgressProber {
    pub fn new() -> Self {
        Self::default()
    }

    /// Full probe: authoritative Claude edge trace + GeoIP/ASN enrichment + IPv6 consistency +
    /// general egress comparison (highlights split-routing such as iOA sandbox HK vs Claude US).
    pub async fn probe(
        &self,
        explicit_proxy: Option<&str>,
        self_listen_addr: Option<&str>,
    ) -> Result<EgressSnapshot, ProbeError> {
        self.probe_inner(explicit_proxy, self_listen_addr, false)
            .await
    }

    /// Sub-second application-layer heartbeat / pre-connect verification:
    /// Reuses a pooled TLS keep-alive client against `claude.ai/cdn-cgi/trace`, skipping slow
    /// general-IP and IPv6 calls when the exit IP is already in the GeoIP cache.
    /// Still fails closed immediately if the proxy/iOA hangs, resets, or changes exit IP.
    pub async fn probe_fast(
        &self,
        explicit_proxy: Option<&str>,
        self_listen_addr: Option<&str>,
    ) -> Result<EgressSnapshot, ProbeError> {
        self.probe_inner(explicit_proxy, self_listen_addr, true)
            .await
    }

    async fn probe_inner(
        &self,
        explicit_proxy: Option<&str>,
        self_listen_addr: Option<&str>,
        fast: bool,
    ) -> Result<EgressSnapshot, ProbeError> {
        let start = Instant::now();
        let (sys_proxy, route) = tokio::join!(query_system_proxy(), query_anthropic_routes());
        let transport = detect_transport(explicit_proxy, &sys_proxy, &route);

        let proxy_url = explicit_proxy
            .filter(|s| !s.trim().is_empty())
            .map(ToString::to_string)
            .or_else(|| sys_proxy.preferred_proxy_url_excluding(self_listen_addr));

        let timeout = if fast {
            Duration::from_secs(4)
        } else {
            Duration::from_secs(6)
        };
        let client = self.get_or_build_client(proxy_url.as_deref(), timeout)?;

        // 1. Authoritative Claude edge trace (never trust proxy/TUN health alone).
        let trace = match fetch_cloudflare_trace(&client, CLAUDE_TRACE_URL).await {
            Ok(t) => t,
            Err(first_err) => {
                // Drop pooled connection in case upstream proxy/iOA died mid-keepalive.
                self.invalidate_client();
                let fresh = build_client(proxy_url.as_deref(), timeout)?;
                fetch_cloudflare_trace(&fresh, ANTHROPIC_TRACE_URL)
                    .await
                    .map_err(|_| first_err)?
            }
        };

        let exit_ip = trace
            .ip
            .parse::<IpAddr>()
            .map_err(|e| ProbeError::Parse(format!("invalid exit ip '{}': {e}", trace.ip)))?;

        // 2. Enrich Claude's exact exit IP (cached in memory for steady-state sub-second checks).
        let (geo_opt, v6_opt, general_opt) = if fast {
            let geo = self.enrich_ip(&client, exit_ip).await;
            (geo, None, None)
        } else {
            let v6_client = build_client(proxy_url.as_deref(), Duration::from_secs(3)).ok();
            tokio::join!(
                self.enrich_ip(&client, exit_ip),
                self.probe_ipv6(v6_client.as_ref()),
                fetch_general_ipinfo(&client),
            )
        };

        let country = geo_opt
            .as_ref()
            .and_then(|g| g.country.clone())
            .or(trace.loc)
            .unwrap_or_else(|| "UNKNOWN".into())
            .to_ascii_uppercase();

        let elapsed_ms = start.elapsed().as_millis() as u64;

        Ok(EgressSnapshot {
            checked_at: Utc::now(),
            exit_ip,
            country,
            region: geo_opt.as_ref().and_then(|g| g.region.clone()),
            city: geo_opt.as_ref().and_then(|g| g.city.clone()),
            asn: geo_opt.as_ref().and_then(|g| g.asn.clone()),
            isp: geo_opt.as_ref().and_then(|g| g.isp.clone()),
            colo: trace.colo,
            ipv6: v6_opt,
            transport,
            general_exit_ip: general_opt.as_ref().map(|(ip, _)| *ip),
            general_country: general_opt.and_then(|(_, c)| c),
            probe_latency_ms: elapsed_ms,
        })
    }

    fn get_or_build_client(
        &self,
        proxy_url: Option<&str>,
        timeout: Duration,
    ) -> Result<Client, ProbeError> {
        let key = proxy_url.map(ToString::to_string);
        if let Ok(guard) = self.pooled.lock()
            && guard.proxy_key == key
            && let Some(ref c) = guard.client
        {
            return Ok(c.clone());
        }
        let client = build_client(proxy_url, timeout)?;
        if let Ok(mut guard) = self.pooled.lock() {
            guard.proxy_key = key;
            guard.client = Some(client.clone());
        }
        Ok(client)
    }

    fn invalidate_client(&self) {
        if let Ok(mut guard) = self.pooled.lock() {
            guard.client = None;
        }
    }

    async fn enrich_ip(&self, client: &Client, ip: IpAddr) -> Option<GeoEnrichment> {
        if let Ok(cache) = self.geo_cache.lock()
            && let Some(hit) = cache.get(&ip)
        {
            return Some(hit.clone());
        }

        let enriched = match fetch_ipinfo_for_ip(client, ip).await {
            Some(g) => Some(g),
            None => fetch_ipwho_for_ip(client, ip).await,
        };

        if let Some(ref g) = enriched
            && let Ok(mut cache) = self.geo_cache.lock()
        {
            if cache.len() > 256 {
                cache.clear();
            }
            cache.insert(ip, g.clone());
        }
        enriched
    }

    async fn probe_ipv6(&self, client: Option<&Client>) -> Option<Ipv6Egress> {
        let client = client?;
        let resp = client.get(IPV6_CHECK_URL).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let text = resp.text().await.ok()?;
        let ip: IpAddr = text.trim().parse().ok()?;
        if !ip.is_ipv6() {
            return None;
        }
        let geo = self.enrich_ip(client, ip).await;
        Some(Ipv6Egress {
            ip,
            country: geo.as_ref().and_then(|g| g.country.clone()),
            asn: geo.as_ref().and_then(|g| g.asn.clone()),
            isp: geo.as_ref().and_then(|g| g.isp.clone()),
        })
    }
}

fn build_client(proxy_url: Option<&str>, timeout: Duration) -> Result<Client, ProbeError> {
    let mut builder = Client::builder()
        .timeout(timeout)
        .pool_idle_timeout(Duration::from_secs(45))
        .user_agent("tacet-guard/0.1")
        .no_proxy();
    if let Some(url) = proxy_url {
        let proxy = reqwest::Proxy::all(url)
            .map_err(|e| ProbeError::Http(format!("invalid proxy '{url}': {e}")))?;
        builder = builder.proxy(proxy);
    }
    builder.build().map_err(|e| ProbeError::Http(e.to_string()))
}

pub struct TraceResult {
    pub ip: String,
    pub loc: Option<String>,
    pub colo: Option<String>,
}

async fn fetch_cloudflare_trace(client: &Client, url: &str) -> Result<TraceResult, ProbeError> {
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| ProbeError::Http(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(ProbeError::Http(format!(
            "{url} returned HTTP {}",
            resp.status()
        )));
    }
    let body = resp
        .text()
        .await
        .map_err(|e| ProbeError::Http(e.to_string()))?;
    parse_cloudflare_trace(&body)
}

pub fn parse_cloudflare_trace(body: &str) -> Result<TraceResult, ProbeError> {
    let mut ip = None;
    let mut loc = None;
    let mut colo = None;
    for line in body.lines() {
        if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "ip" => ip = Some(v.trim().to_string()),
                "loc" => loc = Some(v.trim().to_string()),
                "colo" => colo = Some(v.trim().to_string()),
                _ => {}
            }
        }
    }
    let ip = ip.ok_or_else(|| ProbeError::Parse("missing 'ip=' in cloudflare trace".into()))?;
    Ok(TraceResult { ip, loc, colo })
}

async fn fetch_ipinfo_for_ip(client: &Client, ip: IpAddr) -> Option<GeoEnrichment> {
    let url = format!("https://ipinfo.io/{ip}/json");
    let resp = client.get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let data: IpInfoResponse = resp.json().await.ok()?;
    let (asn, isp) = split_ipinfo_org(data.org.as_deref());
    Some(GeoEnrichment {
        country: data.country.map(|c| c.to_ascii_uppercase()),
        region: data.region,
        city: data.city,
        asn,
        isp,
    })
}

async fn fetch_ipwho_for_ip(client: &Client, ip: IpAddr) -> Option<GeoEnrichment> {
    let url = format!("https://ipwho.is/{ip}");
    let resp = client.get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let data: IpWhoResponse = resp.json().await.ok()?;
    if data.success == Some(false) {
        return None;
    }
    let asn = data
        .connection
        .as_ref()
        .and_then(|c| c.asn)
        .map(|n| format!("AS{n}"));
    let isp = data
        .connection
        .as_ref()
        .and_then(|c| c.isp.clone().or_else(|| c.org.clone()));
    Some(GeoEnrichment {
        country: data.country_code.map(|c| c.to_ascii_uppercase()),
        region: data.region,
        city: data.city,
        asn,
        isp,
    })
}

async fn fetch_general_ipinfo(client: &Client) -> Option<(IpAddr, Option<String>)> {
    let resp = client.get(GENERAL_IPINFO_URL).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let data: IpInfoResponse = resp.json().await.ok()?;
    let ip: IpAddr = data.ip?.parse().ok()?;
    Some((ip, data.country.map(|c| c.to_ascii_uppercase())))
}

pub fn split_ipinfo_org(org: Option<&str>) -> (Option<String>, Option<String>) {
    let Some(raw) = org.map(str::trim).filter(|s| !s.is_empty()) else {
        return (None, None);
    };
    if let Some((first, rest)) = raw.split_once(' ')
        && first.starts_with("AS")
    {
        return (Some(first.to_string()), Some(rest.trim().to_string()));
    }
    (None, Some(raw.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cloudflare_trace_and_ipinfo_org() {
        let trace = "fl=123\nh=claude.ai\nip=209.95.132.243\ncolo=SJC\nloc=US\n";
        let parsed = parse_cloudflare_trace(trace);
        assert!(parsed.is_ok());
        if let Ok(t) = parsed {
            assert_eq!(t.ip, "209.95.132.243");
            assert_eq!(t.loc.as_deref(), Some("US"));
            assert_eq!(t.colo.as_deref(), Some("SJC"));
        }

        let (asn, isp) = split_ipinfo_org(Some("AS1299 Arelion Sweden AB"));
        assert_eq!(asn.as_deref(), Some("AS1299"));
        assert_eq!(isp.as_deref(), Some("Arelion Sweden AB"));
    }
}
