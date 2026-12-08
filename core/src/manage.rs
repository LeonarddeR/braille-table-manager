use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::config::{self, ConfigError, Entry};
use crate::files::write_atomic;
use crate::meta::Grade;
use crate::profile::used_in_profile;
pub use crate::registry::Installed;
use crate::registry::Registry;
use crate::resolve::Plan;
use crate::scan::valid_name;

/// Where the app keeps its files and finds the firmware's.
#[derive(Debug, Clone)]
pub struct Paths {
    pub tables: PathBuf,
    pub registry: PathBuf,
    pub config: PathBuf,
    pub profiles: PathBuf,
    pub firmware_tables: PathBuf,
}

impl Paths {
    /// The paths on a Braille Reader.
    pub fn reader() -> Paths {
        let lib = Path::new("/opt/var/lib/braille-table-manager");
        Paths {
            tables: lib.join("tables"),
            registry: lib.join("installed.json"),
            config: "/etc/braille/translators_config_model_DEFAULT.xml".into(),
            profiles: "/mnt/profile/userprofile/global_languageprofile.xml".into(),
            firmware_tables: "/usr/share/liblouis/tables".into(),
        }
    }

    /// The tables folder as written in a `tableId`.
    pub fn tables_text(&self) -> String {
        self.tables.to_string_lossy().trim_end_matches(['/', '\\']).to_string()
    }

    /// The copy of the config taken before the first change.
    pub fn config_original(&self) -> PathBuf {
        let mut path = self.config.as_os_str().to_owned();
        path.push(".btm-original");
        path.into()
    }
}

/// What the user chose in the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub name: String,
    pub locale: String,
    pub grade: Grade,
}

#[derive(Debug, PartialEq, Eq)]
pub enum InstallError {
    /// The table checker's output.
    Check(String),
    Config(ConfigError),
    Io(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum RemoveError {
    NotInstalled(String),
    /// The nickname of the profile that uses the table.
    InUse(String),
    Io(String),
}

/// Copies the planned files into a new folder, checks the table, adds its entry to the config and
/// records it. On failure the folder is deleted and the config and registry are left as they were.
pub fn install(
    paths: &Paths,
    plan: &Plan,
    choice: &Choice,
    check: &dyn Fn(&Path) -> Result<(), String>,
    now: u64,
) -> Result<Installed, InstallError> {
    let io = |e: io::Error| InstallError::Io(e.to_string());
    let mut registry = Registry::load(&paths.registry).map_err(io)?;
    let config = fs::read_to_string(&paths.config).map_err(io)?;
    let mut number = registry.next_folder().parse::<u64>().unwrap_or(1);
    while paths.tables.join(number.to_string()).exists() {
        number += 1;
    }
    let folder = number.to_string();
    let dir = paths.tables.join(&folder);
    let entry = Entry {
        name: choice.name.clone(),
        locale: choice.locale.clone(),
        grade: choice.grade,
        table: format!("{}/{folder}/{}", paths.tables_text(), plan.main),
    };
    let new_config = config::add(&config, &entry).map_err(InstallError::Config)?;
    let result = (|| {
        fs::create_dir_all(&dir).map_err(io)?;
        for file in std::iter::once(&plan.main).chain(&plan.copies) {
            fs::copy(plan.folder.join(file), dir.join(file)).map_err(io)?;
        }
        check(&dir.join(&plan.main)).map_err(InstallError::Check)?;
        let original = paths.config_original();
        if !original.exists() {
            fs::copy(&paths.config, &original).map_err(io)?;
        }
        write_atomic(&paths.config, new_config.as_bytes()).map_err(io)?;
        let record = Installed {
            name: choice.name.clone(),
            folder: folder.clone(),
            main: plan.main.clone(),
            includes: plan.copies.clone(),
            locale: choice.locale.clone(),
            grade: choice.grade,
            installed_at: now,
        };
        registry.tables.push(record.clone());
        if let Err(e) = registry.save(&paths.registry) {
            let _ = write_atomic(&paths.config, config.as_bytes());
            return Err(io(e));
        }
        Ok(record)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&dir);
    }
    result
}

/// Removes an installed table's entry, folder and record, unless a profile uses it.
pub fn remove(paths: &Paths, name: &str) -> Result<(), RemoveError> {
    let io = |e: io::Error| RemoveError::Io(e.to_string());
    let mut registry = Registry::load(&paths.registry).map_err(io)?;
    let index = registry
        .tables
        .iter()
        .position(|t| t.name == name)
        .ok_or_else(|| RemoveError::NotInstalled(name.to_string()))?;
    let profiles = fs::read_to_string(&paths.profiles).map_err(io)?;
    if let Some(nickname) = used_in_profile(&profiles, name) {
        return Err(RemoveError::InUse(nickname));
    }
    let folder = registry.tables[index].folder.clone();
    if !valid_name(&folder) {
        return Err(RemoveError::Io(format!("invalid folder name {folder:?}")));
    }
    let config = fs::read_to_string(&paths.config).map_err(io)?;
    if let Ok(new_config) = config::remove(&config, name, &paths.tables_text()) {
        write_atomic(&paths.config, new_config.as_bytes()).map_err(io)?;
    }
    for dir in [folder.clone(), format!("{folder}.new"), format!("{folder}.old")] {
        remove_dir(&paths.tables.join(dir)).map_err(io)?;
    }
    registry.tables.remove(index);
    registry.save(&paths.registry).map_err(io)
}

/// Replaces the files of the installed table whose main file is `plan.main`: copies them into
/// `<folder>.new`, checks the table there and swaps the folders. The config is left as it is.
pub fn update(
    paths: &Paths,
    plan: &Plan,
    check: &dyn Fn(&Path) -> Result<(), String>,
    now: u64,
) -> Result<Installed, InstallError> {
    let io = |e: io::Error| InstallError::Io(e.to_string());
    let mut registry = Registry::load(&paths.registry).map_err(io)?;
    let index = registry
        .tables
        .iter()
        .position(|t| t.main == plan.main)
        .ok_or_else(|| InstallError::Io(format!("no installed table uses {}", plan.main)))?;
    let folder = registry.tables[index].folder.clone();
    if !valid_name(&folder) {
        return Err(InstallError::Io(format!("invalid folder name {folder:?}")));
    }
    let dir = paths.tables.join(&folder);
    let staged = paths.tables.join(format!("{folder}.new"));
    let old = paths.tables.join(format!("{folder}.old"));
    if !dir.exists() && old.exists() {
        fs::rename(&old, &dir).map_err(io)?;
    }
    remove_dir(&staged).map_err(io)?;
    remove_dir(&old).map_err(io)?;
    let staging = (|| {
        fs::create_dir_all(&staged).map_err(io)?;
        for file in std::iter::once(&plan.main).chain(&plan.copies) {
            fs::copy(plan.folder.join(file), staged.join(file)).map_err(io)?;
        }
        check(&staged.join(&plan.main)).map_err(InstallError::Check)
    })();
    if let Err(e) = staging {
        let _ = fs::remove_dir_all(&staged);
        return Err(e);
    }
    let had_folder = dir.exists();
    if had_folder {
        fs::rename(&dir, &old).map_err(io)?;
    }
    if let Err(e) = fs::rename(&staged, &dir) {
        if had_folder {
            let _ = fs::rename(&old, &dir);
        }
        return Err(io(e));
    }
    let record = &mut registry.tables[index];
    record.includes = plan.copies.clone();
    record.installed_at = now;
    let record = record.clone();
    if let Err(e) = registry.save(&paths.registry) {
        if had_folder && fs::rename(&dir, &staged).is_ok() {
            let _ = fs::rename(&old, &dir);
            let _ = fs::remove_dir_all(&staged);
        }
        return Err(io(e));
    }
    let _ = fs::remove_dir_all(&old);
    Ok(record)
}

/// Deletes a folder and its contents. A missing folder is not an error.
fn remove_dir(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::Grade;
    use crate::registry::Registry;
    use crate::resolve::resolve;
    use std::cell::RefCell;
    use std::fs;

    const CONFIG: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<translators>\n    <translator name=\"Alpha Liblouis computer\"\n                type=\"liblouis\"\n                Locale=\"xa\"\n                computer=\"true\"\n                Grade=\"0\">\n        <tableId>alpha.utb</tableId>\n    </translator>\n</translators>\n";

    fn profiles(table: &str) -> String {
        format!(
            "<LanguageProfile>\n    <Profile>\n        <Nickname>First</Nickname>\n        <Braille>\n            <Grade0BrailleTable>{table}</Grade0BrailleTable>\n        </Braille>\n    </Profile>\n</LanguageProfile>\n"
        )
    }

    struct Setup {
        _root: tempfile::TempDir,
        paths: Paths,
        storage: std::path::PathBuf,
    }

    fn setup() -> Setup {
        let root = tempfile::tempdir().unwrap();
        let r = root.path();
        let storage = r.join("storage");
        let firmware = r.join("firmware");
        for dir in [&storage, &firmware, &r.join("etc"), &r.join("profile")] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(storage.join("main.utb"), "include local.uti\ninclude fw.utb\n").unwrap();
        fs::write(storage.join("local.uti"), "sign a 1\n").unwrap();
        fs::write(firmware.join("fw.utb"), "sign b 2\n").unwrap();
        let paths = Paths {
            tables: r.join("lib").join("tables"),
            registry: r.join("lib").join("installed.json"),
            config: r.join("etc").join("config.xml"),
            profiles: r.join("profile").join("profiles.xml"),
            firmware_tables: firmware,
        };
        fs::write(&paths.config, CONFIG).unwrap();
        fs::write(&paths.profiles, profiles("Alpha Liblouis computer")).unwrap();
        Setup { _root: root, paths, storage }
    }

    fn install_gamma(s: &Setup, check: &dyn Fn(&Path) -> Result<(), String>) -> Result<Installed, InstallError> {
        let plan = resolve(&s.storage.join("main.utb"), &s.paths.firmware_tables).unwrap();
        let choice = Choice { name: "Gamma Liblouis".to_string(), locale: "xa".to_string(), grade: Grade::Grade2 };
        install(&s.paths, &plan, &choice, check, 1_700_000_000)
    }

    #[test]
    fn install_copies_the_files_adds_the_entry_and_records_the_table() {
        let s = setup();
        let checked = RefCell::new(None);
        let record = install_gamma(&s, &|p: &Path| {
            *checked.borrow_mut() = Some(p.to_path_buf());
            Ok(())
        })
        .unwrap();
        let folder = s.paths.tables.join("1");
        assert_eq!(checked.into_inner(), Some(folder.join("main.utb")));
        assert_eq!(fs::read_to_string(folder.join("local.uti")).unwrap(), "sign a 1\n");
        assert!(folder.join("main.utb").is_file());
        assert!(!folder.join("fw.utb").exists());
        let config = fs::read_to_string(&s.paths.config).unwrap();
        assert!(config.contains(&format!("<tableId>{}/1/main.utb</tableId>", s.paths.tables_text())));
        assert_eq!(fs::read_to_string(s.paths.config_original()).unwrap(), CONFIG);
        assert_eq!(record.includes, vec!["local.uti".to_string()]);
        assert_eq!(Registry::load(&s.paths.registry).unwrap().tables, vec![record]);
    }

    #[test]
    fn a_failing_check_changes_nothing() {
        let s = setup();
        let result = install_gamma(&s, &|_: &Path| Err("main.utb:3: error".to_string()));
        assert_eq!(result, Err(InstallError::Check("main.utb:3: error".to_string())));
        assert!(!s.paths.tables.join("1").exists());
        assert_eq!(fs::read_to_string(&s.paths.config).unwrap(), CONFIG);
        assert!(!s.paths.config_original().exists());
        assert!(!s.paths.registry.exists());
    }

    #[test]
    fn remove_deletes_the_folder_the_entry_and_the_record() {
        let s = setup();
        install_gamma(&s, &|_: &Path| Ok(())).unwrap();
        remove(&s.paths, "Gamma Liblouis").unwrap();
        assert!(!s.paths.tables.join("1").exists());
        assert_eq!(fs::read_to_string(&s.paths.config).unwrap(), CONFIG);
        assert!(Registry::load(&s.paths.registry).unwrap().tables.is_empty());
    }

    #[test]
    fn remove_refuses_a_table_in_a_profile() {
        let s = setup();
        install_gamma(&s, &|_: &Path| Ok(())).unwrap();
        fs::write(&s.paths.profiles, profiles("Gamma Liblouis")).unwrap();
        assert_eq!(remove(&s.paths, "Gamma Liblouis"), Err(RemoveError::InUse("First".to_string())));
        assert!(s.paths.tables.join("1").join("main.utb").is_file());
    }

    #[test]
    fn remove_refuses_a_table_it_did_not_install() {
        let s = setup();
        assert_eq!(
            remove(&s.paths, "Alpha Liblouis computer"),
            Err(RemoveError::NotInstalled("Alpha Liblouis computer".to_string()))
        );
    }

    /// Rewrites the table on storage to include other.uti instead of local.uti.
    fn new_version(s: &Setup) -> Plan {
        fs::write(s.storage.join("main.utb"), "include other.uti\ninclude fw.utb\n").unwrap();
        fs::write(s.storage.join("other.uti"), "sign c 3\n").unwrap();
        resolve(&s.storage.join("main.utb"), &s.paths.firmware_tables).unwrap()
    }

    #[test]
    fn update_replaces_the_files_and_keeps_the_config() {
        let s = setup();
        let old = install_gamma(&s, &|_: &Path| Ok(())).unwrap();
        let config = fs::read(&s.paths.config).unwrap();
        let plan = new_version(&s);
        let checked = RefCell::new(None);
        let record = update(
            &s.paths,
            &plan,
            &|p: &Path| {
                *checked.borrow_mut() = Some(p.to_path_buf());
                Ok(())
            },
            1_700_000_100,
        )
        .unwrap();
        assert_eq!(checked.into_inner(), Some(s.paths.tables.join("1.new").join("main.utb")));
        let folder = s.paths.tables.join("1");
        assert!(folder.join("other.uti").is_file());
        assert!(!folder.join("local.uti").exists());
        assert_eq!(fs::read_to_string(folder.join("main.utb")).unwrap(), "include other.uti\ninclude fw.utb\n");
        assert_eq!(fs::read(&s.paths.config).unwrap(), config);
        assert_eq!(record, Installed { includes: vec!["other.uti".to_string()], installed_at: 1_700_000_100, ..old });
        assert_eq!(Registry::load(&s.paths.registry).unwrap().tables, vec![record]);
        assert!(!s.paths.tables.join("1.new").exists());
        assert!(!s.paths.tables.join("1.old").exists());
    }

    #[test]
    fn a_failing_update_check_changes_nothing() {
        let s = setup();
        install_gamma(&s, &|_: &Path| Ok(())).unwrap();
        let config = fs::read(&s.paths.config).unwrap();
        let registry = Registry::load(&s.paths.registry).unwrap();
        let plan = new_version(&s);
        let result = update(&s.paths, &plan, &|_: &Path| Err("main.utb:1: error".to_string()), 1_700_000_100);
        assert_eq!(result, Err(InstallError::Check("main.utb:1: error".to_string())));
        let folder = s.paths.tables.join("1");
        assert_eq!(fs::read_to_string(folder.join("local.uti")).unwrap(), "sign a 1\n");
        assert_eq!(fs::read_to_string(folder.join("main.utb")).unwrap(), "include local.uti\ninclude fw.utb\n");
        assert_eq!(Registry::load(&s.paths.registry).unwrap(), registry);
        assert_eq!(fs::read(&s.paths.config).unwrap(), config);
        assert!(!s.paths.tables.join("1.new").exists());
    }

    #[test]
    fn a_leftover_staging_folder_does_not_block_the_update() {
        let s = setup();
        install_gamma(&s, &|_: &Path| Ok(())).unwrap();
        fs::create_dir_all(s.paths.tables.join("1.new")).unwrap();
        fs::write(s.paths.tables.join("1.new").join("stale.uti"), "sign d 4\n").unwrap();
        fs::create_dir_all(s.paths.tables.join("1.old")).unwrap();
        let plan = new_version(&s);
        assert!(update(&s.paths, &plan, &|_: &Path| Ok(()), 1_700_000_100).is_ok());
        assert!(!s.paths.tables.join("1").join("stale.uti").exists());
        assert!(!s.paths.tables.join("1.new").exists());
        assert!(!s.paths.tables.join("1.old").exists());
    }

    #[test]
    fn update_restores_a_folder_left_in_old() {
        let s = setup();
        install_gamma(&s, &|_: &Path| Ok(())).unwrap();
        fs::rename(s.paths.tables.join("1"), s.paths.tables.join("1.old")).unwrap();
        let plan = new_version(&s);
        let result = update(&s.paths, &plan, &|_: &Path| Err("main.utb:1: error".to_string()), 1_700_000_100);
        assert_eq!(result, Err(InstallError::Check("main.utb:1: error".to_string())));
        let folder = s.paths.tables.join("1");
        assert_eq!(fs::read_to_string(folder.join("main.utb")).unwrap(), "include local.uti\ninclude fw.utb\n");
        assert_eq!(fs::read_to_string(folder.join("local.uti")).unwrap(), "sign a 1\n");
        assert!(!s.paths.tables.join("1.old").exists());
    }

    #[test]
    fn update_rebuilds_a_missing_folder() {
        let s = setup();
        install_gamma(&s, &|_: &Path| Ok(())).unwrap();
        fs::remove_dir_all(s.paths.tables.join("1")).unwrap();
        let plan = new_version(&s);
        assert!(update(&s.paths, &plan, &|_: &Path| Ok(()), 1_700_000_100).is_ok());
        let folder = s.paths.tables.join("1");
        assert_eq!(fs::read_to_string(folder.join("main.utb")).unwrap(), "include other.uti\ninclude fw.utb\n");
        assert!(!s.paths.tables.join("1.new").exists());
        assert!(!s.paths.tables.join("1.old").exists());
    }

    #[test]
    fn a_failing_registry_save_keeps_the_old_files() {
        let s = setup();
        install_gamma(&s, &|_: &Path| Ok(())).unwrap();
        let registry = Registry::load(&s.paths.registry).unwrap();
        let mut temp = s.paths.registry.as_os_str().to_owned();
        temp.push(".tmp");
        fs::create_dir(&temp).unwrap();
        let plan = new_version(&s);
        let result = update(&s.paths, &plan, &|_: &Path| Ok(()), 1_700_000_100);
        assert!(matches!(result, Err(InstallError::Io(_))));
        let folder = s.paths.tables.join("1");
        assert_eq!(fs::read_to_string(folder.join("main.utb")).unwrap(), "include local.uti\ninclude fw.utb\n");
        assert_eq!(fs::read_to_string(folder.join("local.uti")).unwrap(), "sign a 1\n");
        assert_eq!(Registry::load(&s.paths.registry).unwrap(), registry);
        assert!(!s.paths.tables.join("1.new").exists());
        assert!(!s.paths.tables.join("1.old").exists());
    }

    #[test]
    fn remove_deletes_leftover_staging_folders() {
        let s = setup();
        install_gamma(&s, &|_: &Path| Ok(())).unwrap();
        fs::create_dir_all(s.paths.tables.join("1.new")).unwrap();
        fs::create_dir_all(s.paths.tables.join("1.old")).unwrap();
        remove(&s.paths, "Gamma Liblouis").unwrap();
        assert!(!s.paths.tables.join("1.new").exists());
        assert!(!s.paths.tables.join("1.old").exists());
    }

    #[test]
    fn update_refuses_a_table_it_did_not_install() {
        let s = setup();
        let plan = new_version(&s);
        assert!(matches!(update(&s.paths, &plan, &|_: &Path| Ok(()), 1_700_000_100), Err(InstallError::Io(_))));
        assert!(!s.paths.tables.exists());
    }
}
