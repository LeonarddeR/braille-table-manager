use crate::meta::Grade;
use crate::name::{xml_escape, xml_unescape};

/// A liblouis translator entry to add.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub locale: String,
    pub grade: Grade,
    /// The main table's full path.
    pub table: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ConfigError {
    /// A translator with this name exists.
    Taken(String),
    /// No entry with this name whose table is in the tables folder.
    NotFound(String),
    /// `</translators>` is missing or not at the start of a line.
    NoClosingTag,
}

/// A `<translator ...>` start tag outside comments.
struct Tag<'a> {
    start: usize,
    end: usize,
    head: &'a str,
}

fn tags(config: &str) -> Vec<Tag<'_>> {
    let mut found = Vec::new();
    let mut pos = 0;
    while let Some(offset) = config[pos..].find('<') {
        let start = pos + offset;
        let rest = &config[start..];
        if rest.starts_with("<!--") {
            pos = rest.find("-->").map_or(config.len(), |e| start + e + 3);
            continue;
        }
        let is_translator = rest.strip_prefix("<translator").is_some_and(|r| r.starts_with(char::is_whitespace));
        let Some(close) = rest.find('>') else { break };
        if is_translator {
            found.push(Tag { start, end: start + close + 1, head: &rest[..close] });
        }
        pos = start + 1;
    }
    found
}

fn attr(head: &str, key: &str) -> Option<String> {
    let pattern = format!("{key}=\"");
    let mut from = 0;
    while let Some(i) = head[from..].find(&pattern) {
        let at = from + i;
        if head[..at].ends_with(char::is_whitespace) {
            let value = &head[at + pattern.len()..];
            return value.find('"').map(|e| xml_unescape(&value[..e]));
        }
        from = at + 1;
    }
    None
}

/// Every translator name, in file order.
pub fn names(config: &str) -> Vec<String> {
    tags(config).iter().filter_map(|t| attr(t.head, "name")).collect()
}

/// Each distinct Locale with the first translator name that uses it, sorted by Locale.
pub fn locales(config: &str) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for tag in tags(config) {
        let (Some(locale), Some(name)) = (attr(tag.head, "Locale"), attr(tag.head, "name")) else {
            continue;
        };
        if !found.iter().any(|(l, _)| *l == locale) {
            found.push((locale, name));
        }
    }
    found.sort();
    found
}

fn render(entry: &Entry) -> String {
    let (computer, grade) = match entry.grade {
        Grade::Computer => ("true", "0"),
        Grade::Grade1 => ("false", "1"),
        Grade::Grade2 => ("false", "2"),
    };
    format!(
        "    <translator name=\"{}\"\n                type=\"liblouis\"\n                Locale=\"{}\"\n                computer=\"{computer}\"\n                Grade=\"{grade}\">\n        <tableId>{}</tableId>\n    </translator>\n",
        xml_escape(&entry.name),
        xml_escape(&entry.locale),
        xml_escape(&entry.table),
    )
}

fn line_start(text: &str, at: usize) -> Option<usize> {
    let start = text[..at].rfind('\n').map_or(0, |n| n + 1);
    text[start..at].trim().is_empty().then_some(start)
}

/// The config with `entry` added on its own lines before `</translators>`.
pub fn add(config: &str, entry: &Entry) -> Result<String, ConfigError> {
    if names(config).contains(&entry.name) {
        return Err(ConfigError::Taken(entry.name.clone()));
    }
    let close = config.rfind("</translators>").ok_or(ConfigError::NoClosingTag)?;
    let at = line_start(config, close).ok_or(ConfigError::NoClosingTag)?;
    Ok(format!("{}{}{}", &config[..at], render(entry), &config[at..]))
}

/// The config without the entry called `name`, if its table is in `tables_dir`.
pub fn remove(config: &str, name: &str, tables_dir: &str) -> Result<String, ConfigError> {
    let not_found = || ConfigError::NotFound(name.to_string());
    let tag = tags(config)
        .into_iter()
        .find(|t| attr(t.head, "name").as_deref() == Some(name))
        .ok_or_else(not_found)?;
    let close = config[tag.end..].find("</translator>").ok_or_else(not_found)? + tag.end;
    let body = &config[tag.end..close];
    let table = body
        .split_once("<tableId>")
        .and_then(|(_, rest)| rest.split_once("</tableId>"))
        .map(|(id, _)| xml_unescape(id.trim()))
        .ok_or_else(not_found)?;
    if !table.starts_with(&format!("{}/", tables_dir.trim_end_matches('/'))) {
        return Err(not_found());
    }
    let mut end = close + "</translator>".len();
    if config[end..].starts_with('\n') {
        end += 1;
    }
    let start = line_start(config, tag.start).unwrap_or(tag.start);
    Ok(format!("{}{}", &config[..start], &config[end..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::Grade;

    const TABLES: &str = "/opt/var/lib/braille-table-manager/tables";

    const CONFIG: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<translators>
    <translator name="Alpha Liblouis computer"
                type="liblouis"
                Locale="xa"
                computer="true"
                Grade="0">
        <tableId>alpha.utb</tableId>
    </translator>
    <!-- <translator name="Hidden Liblouis" type="liblouis" Locale="zz" Grade="1"><tableId>h.utb</tableId></translator> -->
    <translator name="Beta Duxbury grade 2"
                type="duxbury"
                Locale="xb"
                Grade="2">
	    <files>
	      <file type="forward1">b.btb</file>
	    </files>
	  </translator>
    <translator name="Alpha Liblouis grade 1"
                type="liblouis"
                Locale="xa"
                Grade="1">
        <tableId>alpha-g1.utb</tableId>
    </translator>
</translators>
"#;

    fn entry(name: &str, grade: Grade) -> Entry {
        Entry {
            name: name.to_string(),
            locale: "xa".to_string(),
            grade,
            table: format!("{TABLES}/1/main.utb"),
        }
    }

    #[test]
    fn lists_names_outside_comments() {
        assert_eq!(
            names(CONFIG),
            vec!["Alpha Liblouis computer", "Beta Duxbury grade 2", "Alpha Liblouis grade 1"]
        );
    }

    #[test]
    fn lists_each_locale_with_its_first_name() {
        assert_eq!(
            locales(CONFIG),
            vec![
                ("xa".to_string(), "Alpha Liblouis computer".to_string()),
                ("xb".to_string(), "Beta Duxbury grade 2".to_string()),
            ]
        );
    }

    #[test]
    fn adds_an_entry_before_the_closing_tag() {
        let added = add(CONFIG, &entry("Gamma & Co Liblouis", Grade::Grade1)).unwrap();
        let expected = format!(
            r#"    <translator name="Gamma &amp; Co Liblouis"
                type="liblouis"
                Locale="xa"
                computer="false"
                Grade="1">
        <tableId>{TABLES}/1/main.utb</tableId>
    </translator>
</translators>
"#
        );
        assert!(added.ends_with(&expected), "{added}");
        assert!(add(CONFIG, &entry("X", Grade::Computer)).unwrap().contains("computer=\"true\"\n                Grade=\"0\""));
        assert!(add(CONFIG, &entry("X", Grade::Grade2)).unwrap().contains("computer=\"false\"\n                Grade=\"2\""));
        assert_eq!(names(&added).last().map(String::as_str), Some("Gamma & Co Liblouis"));
    }

    #[test]
    fn refuses_a_name_in_use() {
        assert_eq!(
            add(CONFIG, &entry("Alpha Liblouis grade 1", Grade::Grade1)),
            Err(ConfigError::Taken("Alpha Liblouis grade 1".to_string()))
        );
    }

    #[test]
    fn remove_restores_the_file_byte_for_byte() {
        let added = add(CONFIG, &entry("Gamma & Co Liblouis", Grade::Grade2)).unwrap();
        assert_eq!(remove(&added, "Gamma & Co Liblouis", TABLES).unwrap(), CONFIG);
    }

    #[test]
    fn removes_only_entries_in_the_tables_folder() {
        assert_eq!(remove(CONFIG, "Delta Liblouis", TABLES), Err(ConfigError::NotFound("Delta Liblouis".to_string())));
        assert_eq!(
            remove(CONFIG, "Alpha Liblouis computer", TABLES),
            Err(ConfigError::NotFound("Alpha Liblouis computer".to_string()))
        );
    }
}
