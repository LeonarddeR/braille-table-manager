use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::files::write_atomic;
use crate::meta::Grade;

/// A table the app installed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installed {
    /// The translator name in the config.
    pub name: String,
    /// The table's folder name under the tables folder.
    pub folder: String,
    /// The main table's file name.
    pub main: String,
    /// The includes copied along.
    pub includes: Vec<String>,
    pub locale: String,
    pub grade: Grade,
    /// Seconds since the Unix epoch.
    pub installed_at: u64,
}

/// The installed tables, kept as JSON.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registry {
    pub tables: Vec<Installed>,
}

impl Registry {
    /// Reads the registry. A missing file is an empty registry.
    pub fn load(path: &Path) -> io::Result<Registry> {
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Registry::default()),
            Err(e) => Err(e),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let json = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        write_atomic(path, &json)
    }

    /// One more than the highest numbered folder.
    pub fn next_folder(&self) -> String {
        let highest = self.tables.iter().filter_map(|t| t.folder.parse::<u64>().ok()).max().unwrap_or(0);
        (highest + 1).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::Grade;

    fn record(name: &str, folder: &str) -> Installed {
        Installed {
            name: name.to_string(),
            folder: folder.to_string(),
            main: "main.utb".to_string(),
            includes: vec!["local.uti".to_string()],
            locale: "xa".to_string(),
            grade: Grade::Grade2,
            installed_at: 1_700_000_000,
        }
    }

    #[test]
    fn saves_and_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("installed.json");
        let registry = Registry { tables: vec![record("Gamma Liblouis", "1"), record("Delta Liblouis", "4")] };
        registry.save(&path).unwrap();
        assert_eq!(Registry::load(&path).unwrap(), registry);
    }

    #[test]
    fn loads_a_missing_file_as_empty() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Registry::load(&dir.path().join("installed.json")).unwrap(), Registry::default());
    }

    #[test]
    fn numbers_the_next_folder() {
        assert_eq!(Registry::default().next_folder(), "1");
        let registry = Registry { tables: vec![record("A Liblouis", "1"), record("B Liblouis", "4")] };
        assert_eq!(registry.next_folder(), "5");
    }
}
