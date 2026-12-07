/// The braille grade of a translator entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Grade {
    Computer,
    Grade1,
    Grade2,
}

/// Form values read from a table's metadata.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Prefill {
    pub display_name: Option<String>,
    pub language: Option<String>,
    pub grade: Option<Grade>,
}

/// Reads `#-display-name`, `#+language`, `#+type` and `#+contraction`.
pub fn prefill(table: &str) -> Prefill {
    let mut display_name = None;
    let mut language = None;
    let mut kind = None;
    let mut contraction = None;
    for line in table.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if let Some((key, value)) = line.strip_prefix("#-").and_then(|m| m.split_once(':')) {
            if key.trim().eq_ignore_ascii_case("display-name") && !value.trim().is_empty() {
                display_name = Some(value.trim().to_string());
            }
            continue;
        }
        let Some((key, value)) = line.strip_prefix("#+").and_then(|m| m.split_once(':')) else {
            continue;
        };
        let value = value.trim().to_ascii_lowercase();
        match key.trim().to_ascii_lowercase().as_str() {
            "language" => language = Some(value),
            "type" => kind = Some(value),
            "contraction" => contraction = Some(value),
            _ => {}
        }
    }
    let grade = match (kind.as_deref(), contraction.as_deref()) {
        (Some("computer"), _) => Some(Grade::Computer),
        (_, Some("no")) => Some(Grade::Grade1),
        (_, Some("partial" | "full")) => Some(Grade::Grade2),
        _ => None,
    };
    Prefill { display_name, language, grade }
}

/// The index of the locale that matches a language tag: the same tag, else its first subtag.
pub fn pick_locale(language: &str, locales: &[String]) -> Option<usize> {
    let norm = |s: &str| s.to_ascii_lowercase().replace('_', "-");
    let language = norm(language);
    let primary = language.split('-').next().unwrap_or_default();
    locales
        .iter()
        .position(|l| norm(l) == language)
        .or_else(|| locales.iter().position(|l| norm(l) == primary))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_language_and_computer_type() {
        let p = prefill("#+language: nl\n#+type: computer\n#+dots: 8\ninclude a.uti\n");
        assert_eq!(
            p,
            Prefill { display_name: None, language: Some("nl".to_string()), grade: Some(Grade::Computer) }
        );
    }

    #[test]
    fn reads_the_display_name_as_written() {
        let p = prefill("#-display-name:  Example Braille Code \n#+language: nl\n");
        assert_eq!(p.display_name.as_deref(), Some("Example Braille Code"));
        assert_eq!(prefill("#-display-name:\n").display_name, None);
    }

    #[test]
    fn maps_contraction_to_grade() {
        let full = prefill("#+type: literary\n#+contraction: full\n");
        assert_eq!(full.grade, Some(Grade::Grade2));
        assert_eq!(prefill("#+contraction: partial\n").grade, Some(Grade::Grade2));
        assert_eq!(prefill("#+type: literary\n#+contraction: no\n").grade, Some(Grade::Grade1));
    }

    #[test]
    fn leaves_unknown_fields_empty() {
        assert_eq!(prefill("sign a 1\n"), Prefill::default());
    }

    #[test]
    fn picks_the_matching_locale() {
        let locales = ["en", "nl", "nl_BE"].map(String::from);
        assert_eq!(pick_locale("nl", &locales), Some(1));
        assert_eq!(pick_locale("nl-BE", &locales), Some(2));
        assert_eq!(pick_locale("NL-nl", &locales), Some(1));
        assert_eq!(pick_locale("fy", &locales), None);
    }
}
