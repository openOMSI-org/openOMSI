//! What the launcher remembers (`launcher.cfg` beside it): the OMSI 2 folder, the
//! server.cfg, and whether to start the server again after a crash. In the terminal mode
//! the same can come from the command line or the environment (Docker).

use crate::supervisor::Plan;
use omsi_server::cfg_edit;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Settings {
    pub file: PathBuf,
    pub root: PathBuf,
    pub config: PathBuf,
    pub restart: bool,
    pub max_restarts: u32,
    /// The map of this run instead of server.cfg's (`--server-map`); not remembered.
    pub map: Option<String>,
    pub dir: PathBuf,
    /// Why `launcher.cfg` could not be read: it is not saved over then.
    pub unread: Option<String>,
}

impl Settings {
    /// `launcher.cfg` in `dir` (the launcher's folder), its defaults where it says nothing.
    pub fn load(dir: &Path) -> Settings {
        let file = dir.join("launcher.cfg");
        let read = cfg_edit::read_or(&file, "");
        let text = read.as_deref().unwrap_or_default();
        let get = |k: &str| cfg_edit::get(text, k).filter(|v| !v.is_empty());
        Settings {
            root: get("omsi_root").map(PathBuf::from).unwrap_or_default(),
            config: get("server_cfg")
                .map(PathBuf::from)
                .unwrap_or_else(|| dir.join("server.cfg")),
            restart: get("restart").is_none_or(|v| v != "0"),
            max_restarts: get("max_restarts_per_hour")
                .and_then(|v| v.parse().ok())
                .unwrap_or(10)
                .clamp(1, 60),
            map: None,
            dir: dir.to_path_buf(),
            unread: read.err(),
            file,
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        if let Some(why) = &self.unread {
            return Err(std::io::Error::other(why.clone()));
        }
        let new = "# openOMSI server launcher: the OMSI 2 folder, the server.cfg it starts, and\n# whether a crashed server is started again.\n";
        let mut text = cfg_edit::read_or(&self.file, new).map_err(std::io::Error::other)?;
        text = cfg_edit::set(&text, "omsi_root", &self.root.display().to_string());
        text = cfg_edit::set(&text, "server_cfg", &self.config.display().to_string());
        text = cfg_edit::set(&text, "restart", if self.restart { "1" } else { "0" });
        text = cfg_edit::set(
            &text,
            "max_restarts_per_hour",
            &self.max_restarts.to_string(),
        );
        cfg_edit::write(&self.file, &text)
    }

    /// What the supervisor runs: `openomsi-server` beside the launcher (or where
    /// `OPENOMSI_SERVER_BIN` says), its log beside server.cfg.
    pub fn plan(&self, echo: bool) -> Plan {
        let exe = std::env::var_os("OPENOMSI_SERVER_BIN")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                self.dir
                    .join(format!("openomsi-server{}", std::env::consts::EXE_SUFFIX))
            });
        let log = self
            .config
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
            .join("server.log");
        Plan {
            exe,
            root: self.root.clone(),
            config: self.config.clone(),
            map: self.map.clone(),
            log,
            restart: self.restart,
            max_restarts: self.max_restarts,
            echo,
        }
    }
}
