#[derive(Debug, PartialEq, Eq)]
pub enum NameError {
    Empty,
    /// The final name is already a translator name.
    Taken(String),
}

/// The translator name for a typed name: trimmed, with " Liblouis" appended unless it holds
/// "Liblouis" or "LibLouis", and not in `existing`.
pub fn final_name(typed: &str, existing: &[String]) -> Result<String, NameError> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Err(NameError::Empty);
    }
    let name = if typed.contains("Liblouis") || typed.contains("LibLouis") {
        typed.to_string()
    } else {
        format!("{typed} Liblouis")
    };
    if existing.contains(&name) { Err(NameError::Taken(name)) } else { Ok(name) }
}

/// Text with XML's five special characters escaped.
pub fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// Text with XML's five predefined entities replaced by their characters.
pub fn xml_unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn existing() -> Vec<String> {
        vec!["Nederlands Liblouis computer".to_string(), "Mijn tabel Liblouis".to_string()]
    }

    #[test]
    fn appends_liblouis_when_missing() {
        assert_eq!(final_name(" Voorbeeld ", &existing()), Ok("Voorbeeld Liblouis".to_string()));
    }

    #[test]
    fn keeps_a_name_that_has_it() {
        assert_eq!(final_name("X LibLouis", &existing()), Ok("X LibLouis".to_string()));
        assert_eq!(final_name("Liblouis Y", &existing()), Ok("Liblouis Y".to_string()));
    }

    #[test]
    fn refuses_a_name_in_use_or_empty() {
        assert_eq!(final_name("Mijn tabel", &existing()), Err(NameError::Taken("Mijn tabel Liblouis".to_string())));
        assert_eq!(final_name("  ", &existing()), Err(NameError::Empty));
    }

    #[test]
    fn escapes_xml() {
        assert_eq!(xml_escape(r#"A & B <"c"> 'd'"#), "A &amp; B &lt;&quot;c&quot;&gt; &apos;d&apos;");
    }
}
