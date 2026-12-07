/// A file name that cannot be used in a table folder.
#[derive(Debug, PartialEq, Eq)]
pub struct BadName(pub String);

/// The file names named by `include` rules, in order.
pub fn includes(table: &str) -> Result<Vec<String>, BadName> {
    let mut names = Vec::new();
    for line in table.trim_start_matches('\u{feff}').lines() {
        let mut tokens = line.split_whitespace();
        if tokens.next() != Some("include") {
            continue;
        }
        let Some(name) = tokens.next() else { continue };
        if !valid_name(name) {
            return Err(BadName(name.to_string()));
        }
        names.push(name.to_string());
    }
    Ok(names)
}

/// Whether a file name has no path, comma or whitespace.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.chars().any(|c| c == '/' || c == '\\' || c == ',' || c.is_whitespace())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_includes_and_skips_comments() {
        let table = "# a comment\n\ninclude a.uti\n  include b.uti # note\nsign a 1\n#include c.uti\n";
        assert_eq!(includes(table), Ok(vec!["a.uti".to_string(), "b.uti".to_string()]));
    }

    #[test]
    fn skips_a_byte_order_mark() {
        assert_eq!(includes("\u{feff}include a.uti\n"), Ok(vec!["a.uti".to_string()]));
    }

    #[test]
    fn refuses_an_include_with_a_path_or_comma() {
        assert_eq!(includes("include sub/a.uti\n"), Err(BadName("sub/a.uti".to_string())));
        assert_eq!(includes("include sub\\a.uti\n"), Err(BadName("sub\\a.uti".to_string())));
        assert_eq!(includes("include a.uti,b.uti\n"), Err(BadName("a.uti,b.uti".to_string())));
    }

    #[test]
    fn checks_file_names() {
        assert!(valid_name("x-table.utb"));
        assert!(!valid_name("my table.utb"));
        assert!(!valid_name("a,b.utb"));
        assert!(!valid_name("sub/a.utb"));
        assert!(!valid_name(".."));
        assert!(!valid_name(""));
    }
}
