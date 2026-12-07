use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};

use crate::scan::{includes, valid_name, BadName};

/// The files a table needs, as found on storage and in the firmware.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The folder on storage that holds the main table.
    pub folder: PathBuf,
    /// The main table's file name.
    pub main: String,
    /// Includes in `folder` to copy along, in the order they were found.
    pub copies: Vec<String>,
    /// Includes found in the firmware tables folder.
    pub firmware: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ResolveError {
    /// A file name with a path, comma or whitespace.
    BadName(String),
    /// Includes found neither on storage nor in the firmware.
    Missing(Vec<String>),
    /// A file that could not be read, with the reason.
    Read(String, String),
}

impl From<BadName> for ResolveError {
    fn from(BadName(name): BadName) -> Self {
        ResolveError::BadName(name)
    }
}

/// Follows the includes of `main` the way liblouis does: the table's own folder first, then
/// `firmware_dir`. Includes on storage are followed in turn.
pub fn resolve(main: &Path, firmware_dir: &Path) -> Result<Plan, ResolveError> {
    let name = main.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if !valid_name(&name) {
        return Err(ResolveError::BadName(name));
    }
    let folder = main.parent().unwrap_or(Path::new("")).to_path_buf();
    let mut plan = Plan { folder, main: name.clone(), copies: Vec::new(), firmware: Vec::new() };
    let mut missing = Vec::new();
    let mut queue = VecDeque::from([name]);
    while let Some(file) = queue.pop_front() {
        let bytes = fs::read(plan.folder.join(&file))
            .map_err(|e| ResolveError::Read(file.clone(), e.to_string()))?;
        for include in includes(&String::from_utf8_lossy(&bytes))? {
            let known = include == plan.main
                || plan.copies.contains(&include)
                || plan.firmware.contains(&include)
                || missing.contains(&include);
            if known {
                continue;
            }
            if plan.folder.join(&include).is_file() {
                plan.copies.push(include.clone());
                queue.push_back(include);
            } else if firmware_dir.join(&include).is_file() {
                plan.firmware.push(include);
            } else {
                missing.push(include);
            }
        }
    }
    if missing.is_empty() { Ok(plan) } else { Err(ResolveError::Missing(missing)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn folders() -> (tempfile::TempDir, tempfile::TempDir) {
        let storage = tempfile::tempdir().unwrap();
        let firmware = tempfile::tempdir().unwrap();
        fs::write(firmware.path().join("fw.utb"), "sign a 1\n").unwrap();
        (storage, firmware)
    }

    #[test]
    fn plans_local_includes_and_references_firmware_ones() {
        let (storage, firmware) = folders();
        let s = storage.path();
        fs::write(s.join("main.utb"), "include local.uti\ninclude fw.utb\n").unwrap();
        fs::write(s.join("local.uti"), "include nested.uti\ninclude fw.utb\n").unwrap();
        fs::write(s.join("nested.uti"), "sign b 2\n").unwrap();
        let plan = resolve(&s.join("main.utb"), firmware.path()).unwrap();
        assert_eq!(plan.copies, vec!["local.uti".to_string(), "nested.uti".to_string()]);
        assert_eq!(plan.firmware, vec!["fw.utb".to_string()]);
    }

    #[test]
    fn prefers_a_local_include_over_the_firmware_one() {
        let (storage, firmware) = folders();
        let s = storage.path();
        fs::write(s.join("main.utb"), "include fw.utb\n").unwrap();
        fs::write(s.join("fw.utb"), "sign c 3\n").unwrap();
        let plan = resolve(&s.join("main.utb"), firmware.path()).unwrap();
        assert_eq!(plan.copies, vec!["fw.utb".to_string()]);
        assert!(plan.firmware.is_empty());
    }

    #[test]
    fn reports_every_missing_include() {
        let (storage, firmware) = folders();
        let s = storage.path();
        fs::write(s.join("main.utb"), "include gone.uti\ninclude local.uti\n").unwrap();
        fs::write(s.join("local.uti"), "include lost.uti\ninclude gone.uti\n").unwrap();
        let err = resolve(&s.join("main.utb"), firmware.path()).unwrap_err();
        assert_eq!(err, ResolveError::Missing(vec!["gone.uti".to_string(), "lost.uti".to_string()]));
    }

    #[test]
    fn refuses_a_main_table_name_with_whitespace() {
        let (storage, firmware) = folders();
        let main = storage.path().join("my table.utb");
        fs::write(&main, "sign a 1\n").unwrap();
        assert_eq!(
            resolve(&main, firmware.path()).unwrap_err(),
            ResolveError::BadName("my table.utb".to_string())
        );
    }
}
