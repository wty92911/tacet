use std::path::PathBuf;
use tacet_core::config::PolicyConfig;

pub const LAUNCH_AGENT_LABEL: &str = "io.github.wty92911.tacet";

#[derive(Debug, Clone)]
pub struct TacetPaths {
    pub data_dir: PathBuf,
    pub config_file: PathBuf,
    pub db_file: PathBuf,
    pub socket_file: PathBuf,
    pub pid_file: PathBuf,
    pub launch_agent_plist: PathBuf,
}

impl TacetPaths {
    pub fn resolve() -> Self {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/tmp"));

        let data_dir = std::env::var_os("TACET_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("Library/Application Support/Tacet"));

        let launch_agent_plist = home
            .join("Library/LaunchAgents")
            .join(format!("{LAUNCH_AGENT_LABEL}.plist"));

        Self {
            config_file: data_dir.join("config.toml"),
            db_file: data_dir.join("history.db"),
            socket_file: data_dir.join("tacet.sock"),
            pid_file: data_dir.join("tacet.pid"),
            data_dir,
            launch_agent_plist,
        }
    }

    pub fn load_or_create_config(&self) -> Result<PolicyConfig, String> {
        std::fs::create_dir_all(&self.data_dir)
            .map_err(|e| format!("failed to create {}: {e}", self.data_dir.display()))?;

        if !self.config_file.exists() {
            let cfg = PolicyConfig::default();
            let raw = cfg
                .to_toml_string()
                .map_err(|e| format!("failed to serialize default config: {e}"))?;
            std::fs::write(&self.config_file, raw)
                .map_err(|e| format!("failed to write {}: {e}", self.config_file.display()))?;
            return Ok(cfg);
        }

        let raw = std::fs::read_to_string(&self.config_file)
            .map_err(|e| format!("failed to read {}: {e}", self.config_file.display()))?;
        PolicyConfig::from_toml_str(&raw)
            .map_err(|e| format!("invalid config {}: {e}", self.config_file.display()))
    }

    pub fn save_config(&self, cfg: &PolicyConfig) -> Result<(), String> {
        cfg.validate().map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&self.data_dir)
            .map_err(|e| format!("failed to create {}: {e}", self.data_dir.display()))?;
        let raw = cfg.to_toml_string().map_err(|e| e.to_string())?;
        let tmp = self.config_file.with_extension("toml.tmp");
        std::fs::write(&tmp, raw).map_err(|e| format!("failed to write temp config: {e}"))?;
        std::fs::rename(&tmp, &self.config_file)
            .map_err(|e| format!("failed to save config: {e}"))?;
        Ok(())
    }
}
