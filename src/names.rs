//! Scheme name validation and the folder name derived from it.

pub const MAX_NAME_CHARS: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameError {
    Empty,
    TooLong,
    ControlCharacter,
}

impl std::fmt::Display for NameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            NameError::Empty => "Enter a scheme name.",
            NameError::TooLong => "The scheme name is too long (64 characters max).",
            NameError::ControlCharacter => "The scheme name contains invalid characters.",
        })
    }
}

/// The scheme name as Windows will show it: trimmed, otherwise unchanged.
pub fn validate(name: &str) -> Result<String, NameError> {
    let name = name.trim();
    if name.is_empty() {
        Err(NameError::Empty)
    } else if name.chars().count() > MAX_NAME_CHARS {
        Err(NameError::TooLong)
    } else if name.chars().any(char::is_control) {
        Err(NameError::ControlCharacter)
    } else {
        Ok(name.to_string())
    }
}

/// A folder name for the scheme. Removes characters that are invalid in
/// Windows paths, plus commas, because Windows stores a scheme as a
/// comma-separated list of file paths.
pub fn folder_name(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | ',' | '%' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = out.trim_matches(|c: char| c == ' ' || c == '.').to_string();
    out = if trimmed.is_empty() {
        "Scheme".to_string()
    } else {
        trimmed
    };

    let stem = out.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        out.insert(0, '_');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_trims_and_rejects_bad_names() {
        assert_eq!(validate("  UwU  "), Ok("UwU".into()));
        assert_eq!(validate("   "), Err(NameError::Empty));
        assert_eq!(validate("a\tb"), Err(NameError::ControlCharacter));
        assert_eq!(validate(&"x".repeat(65)), Err(NameError::TooLong));
        assert_eq!(validate(&"ż".repeat(64)), Ok("ż".repeat(64)));
    }

    #[test]
    fn folder_name_is_safe_for_paths_and_scheme_lists() {
        assert_eq!(folder_name("My: cursors, v2?"), "My_ cursors_ v2_");
        assert_eq!(folder_name("..dots.."), "dots");
        assert_eq!(folder_name(" . "), "Scheme");
        assert_eq!(folder_name("%TEMP%"), "_TEMP_");
        assert_eq!(folder_name("Kursory żółte"), "Kursory żółte");
    }

    #[test]
    fn folder_name_avoids_device_names() {
        assert_eq!(folder_name("CON"), "_CON");
        assert_eq!(folder_name("com1.cursors"), "_com1.cursors");
        assert_eq!(folder_name("Console"), "Console");
        assert_eq!(folder_name("LPT"), "LPT");
    }
}
