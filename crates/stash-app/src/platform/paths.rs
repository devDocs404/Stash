use std::env;
use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};

/// Where Stash keeps its database and logs.
///
/// * database: `%APPDATA%\Stash\stash.db`
/// * logs:     `%LOCALAPPDATA%\Stash\logs\stash.log`
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub log_dir: PathBuf,
    pub log_path: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> Result<Self> {
        let roaming = env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| {
                env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData\\Roaming"))
            })
            .context("APPDATA is not set")?;
        let local = env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData\\Local")))
            .context("LOCALAPPDATA is not set")?;

        let data_dir = roaming.join("Stash");
        let log_dir = local.join("Stash").join("logs");
        Ok(Self {
            db_path: data_dir.join("stash.db"),
            log_path: log_dir.join("stash.log"),
            data_dir,
            log_dir,
        })
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        fs::create_dir_all(&self.data_dir)
            .with_context(|| format!("creating data directory {}", self.data_dir.display()))?;
        fs::create_dir_all(&self.log_dir)
            .with_context(|| format!("creating log directory {}", self.log_dir.display()))?;
        Ok(())
    }
}
