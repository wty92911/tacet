#![forbid(unsafe_code)]

use chrono::{DateTime, Duration, Utc};
use rusqlite::{Connection, params};
use std::path::Path;
use std::sync::Mutex;
use tacet_core::model::{EgressSnapshot, EventKind, EventSeverity, GuardEvent};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("json serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("store lock poisoned")]
    LockPoisoned,
}

pub struct Store {
    conn: Mutex<Connection>,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> Result<Self, StoreError> {
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            CREATE TABLE IF NOT EXISTS egress_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                checked_at TEXT NOT NULL,
                exit_ip TEXT NOT NULL,
                country TEXT NOT NULL,
                snapshot_json TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_egress_checked_at
                ON egress_history(checked_at DESC);

            CREATE TABLE IF NOT EXISTS guard_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                timestamp TEXT NOT NULL,
                kind TEXT NOT NULL,
                severity TEXT NOT NULL,
                title TEXT NOT NULL,
                detail TEXT NOT NULL,
                affected_apps_json TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_events_timestamp
                ON guard_events(timestamp DESC);
            ",
        )?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn record_egress(&self, snapshot: &EgressSnapshot) -> Result<(), StoreError> {
        let json = serde_json::to_string(snapshot)?;
        let conn = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        conn.execute(
            "INSERT INTO egress_history (checked_at, exit_ip, country, snapshot_json)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                snapshot.checked_at.to_rfc3339(),
                snapshot.exit_ip.to_string(),
                snapshot.country,
                json,
            ],
        )?;
        Ok(())
    }

    pub fn recent_egress(&self, limit: usize) -> Result<Vec<EgressSnapshot>, StoreError> {
        let conn = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        let mut stmt =
            conn.prepare("SELECT snapshot_json FROM egress_history ORDER BY id DESC LIMIT ?1")?;
        let rows = stmt.query_map(params![limit.min(500) as i64], |row| {
            let raw: String = row.get(0)?;
            Ok(raw)
        })?;
        let mut out = Vec::new();
        for row in rows {
            let raw = row?;
            if let Ok(snap) = serde_json::from_str::<EgressSnapshot>(&raw) {
                out.push(snap);
            }
        }
        Ok(out)
    }

    pub fn record_event(
        &self,
        timestamp: DateTime<Utc>,
        kind: EventKind,
        severity: EventSeverity,
        title: &str,
        detail: &str,
        affected_apps: &[String],
    ) -> Result<i64, StoreError> {
        let kind_json = serde_json::to_string(&kind)?;
        let sev_json = serde_json::to_string(&severity)?;
        let apps_json = serde_json::to_string(affected_apps)?;
        let conn = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        conn.execute(
            "INSERT INTO guard_events (timestamp, kind, severity, title, detail, affected_apps_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                timestamp.to_rfc3339(),
                kind_json,
                sev_json,
                title,
                detail,
                apps_json,
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn recent_events(&self, limit: usize) -> Result<Vec<GuardEvent>, StoreError> {
        let conn = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        let mut stmt = conn.prepare(
            "SELECT id, timestamp, kind, severity, title, detail, affected_apps_json
             FROM guard_events ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit.min(500) as i64], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, ts_str, kind_str, sev_str, title, detail, apps_str) = row?;
            let timestamp = DateTime::parse_from_rfc3339(&ts_str)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now());
            let kind: EventKind = serde_json::from_str(&kind_str).unwrap_or(EventKind::Blocked);
            let severity: EventSeverity =
                serde_json::from_str(&sev_str).unwrap_or(EventSeverity::Info);
            let affected_apps: Vec<String> = serde_json::from_str(&apps_str).unwrap_or_default();
            out.push(GuardEvent {
                id,
                timestamp,
                kind,
                severity,
                title,
                detail,
                affected_apps,
            });
        }
        Ok(out)
    }

    pub fn prune_older_than_days(&self, days: i64) -> Result<(), StoreError> {
        let cutoff = (Utc::now() - Duration::days(days.max(1))).to_rfc3339();
        let conn = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        conn.execute(
            "DELETE FROM egress_history WHERE checked_at < ?1",
            params![cutoff],
        )?;
        conn.execute(
            "DELETE FROM guard_events WHERE timestamp < ?1",
            params![cutoff],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::IpAddr;
    use tacet_core::model::TransportMode;

    #[test]
    fn round_trips_egress_and_events_in_memory() {
        let store = match Store::open_in_memory() {
            Ok(s) => s,
            Err(e) => {
                assert_eq!(e.to_string(), "");
                return;
            }
        };
        let snap = EgressSnapshot {
            checked_at: Utc::now(),
            exit_ip: IpAddr::from([209, 95, 132, 243]),
            country: "US".into(),
            region: Some("California".into()),
            city: Some("San Jose".into()),
            asn: Some("AS1299".into()),
            isp: Some("Arelion Sweden AB".into()),
            colo: Some("SJC".into()),
            ipv6: None,
            transport: TransportMode::TunAndProxy {
                tun_iface: "utun4".into(),
                proxy_addr: "127.0.0.1:7890".into(),
            },
            general_exit_ip: Some(IpAddr::from([103, 7, 29, 8])),
            general_country: Some("HK".into()),
            probe_latency_ms: 740,
        };
        assert!(store.record_egress(&snap).is_ok());
        let hist = store.recent_egress(10).unwrap_or_default();
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0].exit_ip, snap.exit_ip);

        assert!(
            store
                .record_event(
                    Utc::now(),
                    EventKind::Blocked,
                    EventSeverity::Critical,
                    "Blocked",
                    "Disallowed region",
                    &["Claude Code".into()],
                )
                .is_ok()
        );
        let events = store.recent_events(10).unwrap_or_default();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].affected_apps, vec!["Claude Code"]);
    }
}
