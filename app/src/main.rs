//! Custom Braille table manager: installs liblouis tables from storage for the braille settings,
//! lists them and removes them. Arguments: app name, activity, service (the firmware menu passes
//! them); `--sdk-abi` and `--probe` check without opening a UI.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use bread_app::{App, Options, WaitFlags};
use bread_ui::{run, Ctx, Feedback, Field, Item, ListScreen, Picker};
use braille_table_manager_core::config::{self, ConfigError};
use braille_table_manager_core::manage::{self, Choice, InstallError, Paths, RemoveError};
use braille_table_manager_core::meta::{pick_locale, prefill, Grade};
use braille_table_manager_core::name::{final_name, NameError};
use braille_table_manager_core::profile::used_in_profile;
use braille_table_manager_core::registry::Registry;
use braille_table_manager_core::resolve::{resolve, Plan, ResolveError};

const APP_ID: &str = "org.librebraille.braille-table-manager";
const GRADES: [&str; 3] = ["computer", "grade 1", "grade 2"];
const GRADE_VALUES: [Grade; 3] = [Grade::Computer, Grade::Grade1, Grade::Grade2];

struct State {
    paths: Paths,
    /// The folder the file picker was last left in.
    folder: Option<PathBuf>,
    /// The list screen's rows: name and detail.
    rows: Vec<(String, String)>,
}

/// The add form's values.
struct Details {
    name: String,
    language: usize,
    grade: usize,
}

fn log(what: impl AsRef<str>) {
    eprintln!("braille-table-manager: {}", what.as_ref());
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn uptime() -> u64 {
    fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|t| t.split('.').next().and_then(|s| s.parse().ok()))
        .unwrap_or(0)
}

fn grade_text(grade: Grade) -> &'static str {
    GRADES[GRADE_VALUES.iter().position(|g| *g == grade).unwrap_or(0)]
}

/// Runs the firmware's table checker on `table`: its output when the table has errors.
fn check_table(table: &Path) -> Result<(), String> {
    let out = Command::new("/usr/bin/lou_checktable")
        .arg(table)
        .env("LOUIS_TABLEPATH", "/usr/share/liblouis/tables/")
        .current_dir("/")
        .output()
        .map_err(|e| format!("lou_checktable: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let text = format!("{}{}", String::from_utf8_lossy(&out.stderr), String::from_utf8_lossy(&out.stdout));
    Err(text.trim().to_string())
}

/// The name the braille translator answers for `name`: the same name when it loaded the table.
fn loaded_name(name: &str) -> Option<String> {
    let out = Command::new("dbus-send")
        .args([
            "--system",
            "--print-reply",
            "--dest=com.humanware.service.brailletranslator",
            "/translator",
            "braille.translator.getTranslatorByName",
        ])
        .arg(format!("string:{name}"))
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().filter(|l| l.trim_start().starts_with("string \"")).last()?;
    let value = line.trim().strip_prefix("string \"")?.strip_suffix('"')?;
    Some(value.to_string())
}

fn add(s: &mut State, ui: &mut Ctx<State>) {
    let mut picker = Picker::file().extensions(&["utb", "ctb"]);
    if let Some(folder) = &s.folder {
        picker = picker.start(folder.clone());
    }
    ui.pick(picker, |s: &mut State, ui, picked| {
        s.folder = picked.folder.clone();
        let Some(path) = picked.path else { return };
        let plan = match resolve(&path, &s.paths.firmware_tables) {
            Ok(plan) => plan,
            Err(ResolveError::Missing(names)) => {
                log(format!("missing includes {names:?}"));
                return ui.document(format!(
                    "This table cannot be installed. These includes are missing: {}.",
                    names.join(", ")
                ));
            }
            Err(ResolveError::BadName(name)) => {
                return ui.message(format!("{name}: a file name cannot hold spaces, commas or folders"), None);
            }
            Err(ResolveError::Read(name, e)) => return ui.message(format!("cannot read {name}: {e}"), None),
        };
        let installed = Registry::load(&s.paths.registry)
            .ok()
            .and_then(|r| r.tables.into_iter().find(|t| t.main == plan.main));
        if let Some(installed) = installed {
            let name = installed.name;
            return ui.confirm(format!("update {name}?"), move |s: &mut State, ui, yes| {
                if yes {
                    update(s, ui, plan, name);
                }
            });
        }
        let table = fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let found = prefill(&table);
        let codes: Vec<String> = fs::read_to_string(&s.paths.config)
            .map(|c| config::locales(&c).into_iter().map(|(code, _)| code).collect())
            .unwrap_or_default();
        let language = found.language.and_then(|l| pick_locale(&l, &codes)).unwrap_or(0);
        let grade = found.grade.map_or(0, |g| GRADE_VALUES.iter().position(|v| *v == g).unwrap_or(0));
        let stem = plan.main.rsplit_once('.').map_or(plan.main.as_str(), |(stem, _)| stem);
        let name = found.display_name.unwrap_or_else(|| stem.to_string());
        ask_details(s, ui, plan, Details { name, language, grade }, None);
    });
}

fn ask_details(s: &mut State, ui: &mut Ctx<State>, plan: Plan, details: Details, refusal: Option<String>) {
    let config_text = match fs::read_to_string(&s.paths.config) {
        Ok(text) => text,
        Err(e) => return ui.message(format!("cannot read the braille settings: {e}"), None),
    };
    let locales = config::locales(&config_text);
    if locales.is_empty() {
        return ui.message("the braille settings list no languages", None);
    }
    let options: Vec<String> = locales.iter().map(|(code, first)| format!("{code}, {first}")).collect();
    let options: Vec<&str> = options.iter().map(String::as_str).collect();
    let mut fields = Vec::new();
    if let Some(refusal) = &refusal {
        fields.push(Field::text("refusal", refusal));
    }
    fields.push(Field::line("name", "name", &details.name));
    fields.push(Field::choice("language", "language", &options, details.language.min(options.len() - 1)));
    fields.push(Field::choice("grade", "grade", &GRADES, details.grade.min(GRADES.len() - 1)));
    ui.form("add table", fields, move |s: &mut State, ui, values| {
        let Some(values) = values else { return };
        let details = Details {
            name: values.text("name").to_string(),
            language: values.choice("language"),
            grade: values.choice("grade"),
        };
        let name = match final_name(&details.name, &config::names(&config_text)) {
            Ok(name) => name,
            Err(e) => {
                let refusal = match e {
                    NameError::Empty => "a name is needed".to_string(),
                    NameError::Taken(name) => format!("{name} is already in use"),
                };
                ui.sound(Feedback::Error);
                return ask_details(s, ui, plan, details, Some(refusal));
            }
        };
        let Some((locale, _)) = locales.get(details.language).cloned() else { return };
        let choice = Choice { name, locale, grade: GRADE_VALUES[details.grade.min(GRADES.len() - 1)] };
        install(s, ui, plan, choice);
    });
}

fn install(s: &mut State, ui: &mut Ctx<State>, plan: Plan, choice: Choice) {
    let wait = ui.wait("installing", WaitFlags { percent: false, step: false }, None);
    let paths = s.paths.clone();
    let name = choice.name.clone();
    ui.spawn(
        move || manage::install(&paths, &plan, &choice, &check_table, now()),
        move |_: &mut State, ui, result| {
            ui.end_wait(wait);
            match result {
                Ok(_) => {
                    log(format!("installed {name}"));
                    ui.message(format!("{name} is installed. Restart the reader to use it."), None);
                }
                Err(InstallError::Check(output)) => {
                    log(format!("{name} has errors: {output}"));
                    ui.document(format!("{name} has errors and was not installed.\n\n{output}"));
                }
                Err(InstallError::Config(ConfigError::Taken(taken))) => {
                    ui.message(format!("{taken} is already in use"), None);
                }
                Err(e) => {
                    log(format!("installing {name} failed: {e:?}"));
                    ui.message(format!("installing failed: {e:?}"), None);
                }
            }
        },
    );
}

/// Replaces the files of the installed table `name` with the planned ones.
fn update(s: &mut State, ui: &mut Ctx<State>, plan: Plan, name: String) {
    let wait = ui.wait("updating", WaitFlags { percent: false, step: false }, None);
    let paths = s.paths.clone();
    ui.spawn(
        move || manage::update(&paths, &plan, &check_table, now()),
        move |_: &mut State, ui, result| {
            ui.end_wait(wait);
            match result {
                Ok(_) => {
                    log(format!("updated {name}"));
                    ui.message(format!("{name} is updated. Restart the reader to use it."), None);
                }
                Err(InstallError::Check(output)) => {
                    log(format!("{name} has errors: {output}"));
                    ui.document(format!("{name} has errors and was not updated.\n\n{output}"));
                }
                Err(e) => {
                    log(format!("updating {name} failed: {e:?}"));
                    ui.message(format!("updating failed: {e:?}"), None);
                }
            }
        },
    );
}

/// Removes `name` after the profile check and a confirmation, and drops its row from the list.
fn remove(s: &mut State, ui: &mut Ctx<State>, name: String) {
    let in_use = fs::read_to_string(&s.paths.profiles).ok().and_then(|p| used_in_profile(&p, &name));
    if let Some(profile) = in_use {
        ui.sound(Feedback::Error);
        return ui.message(format!("{name} is used in the profile {profile}. Choose another table there first."), None);
    }
    ui.confirm(format!("remove {name}?"), move |s: &mut State, ui, yes| {
        if !yes {
            return;
        }
        match manage::remove(&s.paths, &name) {
            Ok(()) => {
                log(format!("removed {name}"));
                s.rows.retain(|(row, _)| *row != name);
                ui.message(format!("{name} is removed. Restart the reader to finish."), None);
            }
            Err(RemoveError::InUse(profile)) => {
                ui.message(format!("{name} is used in the profile {profile}. Choose another table there first."), None);
            }
            Err(e) => {
                log(format!("removing {name} failed: {e:?}"));
                ui.message(format!("removing failed: {e:?}"), None);
            }
        }
    });
}

fn list(s: &mut State, ui: &mut Ctx<State>) {
    let registry = match Registry::load(&s.paths.registry) {
        Ok(registry) => registry,
        Err(e) => return ui.message(format!("cannot read the installed tables: {e}"), None),
    };
    let booted = now().saturating_sub(uptime());
    s.rows = registry
        .tables
        .iter()
        .map(|t| {
            let status = if t.installed_at >= booted {
                ", restart needed"
            } else if loaded_name(&t.name).as_deref() != Some(t.name.as_str()) {
                ", not loaded"
            } else {
                ""
            };
            (t.name.clone(), format!("{}, {}{status}", t.locale, grade_text(t.grade)))
        })
        .collect();
    ui.push(ListScreen::new("no tables installed", |s: &State| {
        s.rows
            .iter()
            .map(|(name, detail)| {
                let table = name.clone();
                Item::new(name.as_str(), name.as_str())
                    .detail(detail.as_str())
                    .open(move |s: &mut State, ui: &mut Ctx<State>| remove(s, ui, table.clone()))
            })
            .collect()
    }));
}

fn main() -> bread_app::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--sdk-abi") => {
            println!("{}", App::sdk_abi());
            return Ok(());
        }
        Some("--probe") => std::process::exit(if App::probe() { 0 } else { 3 }),
        _ => {}
    }
    let arg = |i: usize, default: &str| args.get(i).cloned().unwrap_or_else(|| default.into());
    let options = Options::from_env().unwrap_or_else(|| Options {
        name: arg(1, APP_ID),
        activity: arg(2, "1").parse().unwrap_or(1),
        service: arg(3, APP_ID),
        width: None,
        widgets: false,
    });
    let app = App::open(&Options { width: App::cells().or(Some(20)), widgets: true, ..options })?;
    let state = State { paths: Paths::reader(), folder: None, rows: Vec::new() };
    let screen = ListScreen::new("", |_: &State| {
        vec![
            Item::new("add", "add table").open(add),
            Item::new("list", "list or remove tables").open(list),
        ]
    });
    log("ready");
    run(app, state, screen)
}
