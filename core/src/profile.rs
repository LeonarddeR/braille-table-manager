use crate::name::xml_unescape;

fn element(text: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&close)? + start;
    Some(xml_unescape(text[start..end].trim()))
}

/// The nickname of the first profile whose grade 0, 1 or 2 table is `name`.
pub fn used_in_profile(profiles: &str, name: &str) -> Option<String> {
    profiles.split("<Profile>").skip(1).find_map(|block| {
        let block = block.split("</Profile>").next().unwrap_or_default();
        ["Grade0BrailleTable", "Grade1BrailleTable", "Grade2BrailleTable"]
            .iter()
            .any(|tag| element(block, tag).as_deref() == Some(name))
            .then(|| element(block, "Nickname").unwrap_or_default())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROFILES: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<LanguageProfile version="0.3">
    <CurrentProfile>1</CurrentProfile>
    <Profile>
        <Nickname>First</Nickname>
        <Braille>
            <Grade0BrailleTable>Alpha Liblouis computer</Grade0BrailleTable>
            <Grade1BrailleTable>Alpha Liblouis grade 1</Grade1BrailleTable>
            <Grade2BrailleTable>none</Grade2BrailleTable>
        </Braille>
    </Profile>
    <Profile>
        <Nickname>Second &amp; last</Nickname>
        <Braille>
            <Grade0BrailleTable>Alpha Liblouis computer</Grade0BrailleTable>
            <Grade1BrailleTable>Gamma &amp; Co Liblouis</Grade1BrailleTable>
            <Grade2BrailleTable>none</Grade2BrailleTable>
        </Braille>
    </Profile>
</LanguageProfile>
"#;

    #[test]
    fn names_the_profile_that_uses_a_table() {
        assert_eq!(used_in_profile(PROFILES, "Gamma & Co Liblouis"), Some("Second & last".to_string()));
        assert_eq!(used_in_profile(PROFILES, "Alpha Liblouis computer"), Some("First".to_string()));
    }

    #[test]
    fn finds_no_profile_for_a_free_table() {
        assert_eq!(used_in_profile(PROFILES, "Delta Liblouis"), None);
        assert_eq!(used_in_profile(PROFILES, "Alpha Liblouis"), None);
    }
}
