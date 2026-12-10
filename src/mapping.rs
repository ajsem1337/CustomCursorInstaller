//! Assigns cursor files to roles from their file names.
//!
//! The matching is deliberately conservative: a role is filled only when exactly
//! one file points to it and that file points to no other role equally well.
//! Everything else is left for the user to decide.

use crate::roles::{ROLE_COUNT, ROLES};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Slot {
    /// No file matches the role.
    Empty,
    /// Index of the single file that matches the role.
    Assigned(usize),
    /// Several files match, or a file matches several roles equally well.
    Ambiguous(Vec<usize>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoAssign {
    pub slots: Vec<Slot>,
    /// Indices of files that match no role.
    pub unmatched: Vec<usize>,
}

/// Splits a file stem into lower-case words: at separators, between letters
/// and digits, and at lower-to-upper case changes ("UpArrow" -> "up arrow").
pub fn tokenize(stem: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut prev: Option<char> = None;
    for c in stem.chars() {
        if !c.is_alphanumeric() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            prev = None;
            continue;
        }
        if let Some(p) = prev {
            let boundary = (p.is_alphabetic() && c.is_numeric())
                || (p.is_numeric() && c.is_alphabetic())
                || (p.is_lowercase() && c.is_uppercase());
            if boundary && !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
        }
        current.extend(c.to_lowercase());
        prev = Some(c);
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn contains_phrase(tokens: &[String], phrase: &str) -> bool {
    let words: Vec<&str> = phrase.split_whitespace().collect();
    !words.is_empty()
        && tokens.len() >= words.len()
        && tokens
            .windows(words.len())
            .any(|w| w.iter().zip(&words).all(|(t, p)| t == p))
}

/// Score of each role for one file: the word count of its longest matching phrase.
fn role_scores(tokens: &[String]) -> [usize; ROLE_COUNT] {
    let mut scores = [0; ROLE_COUNT];
    for (i, role) in ROLES.iter().enumerate() {
        scores[i] = role
            .phrases
            .iter()
            .filter(|p| contains_phrase(tokens, p))
            .map(|p| p.split_whitespace().count())
            .max()
            .unwrap_or(0);
    }
    scores
}

/// `stems` are file names without extension.
pub fn assign_by_name(stems: &[&str]) -> AutoAssign {
    let mut candidates: Vec<Vec<usize>> = vec![Vec::new(); ROLE_COUNT];
    let mut file_is_tied = vec![false; stems.len()];
    let mut unmatched = Vec::new();

    for (file, stem) in stems.iter().enumerate() {
        let scores = role_scores(&tokenize(stem));
        let best = scores.iter().copied().max().unwrap_or(0);
        if best == 0 {
            unmatched.push(file);
            continue;
        }
        let best_roles: Vec<usize> = (0..ROLE_COUNT).filter(|&r| scores[r] == best).collect();
        file_is_tied[file] = best_roles.len() > 1;
        for r in best_roles {
            candidates[r].push(file);
        }
    }

    let slots = candidates
        .into_iter()
        .map(|files| match files.as_slice() {
            [] => Slot::Empty,
            [only] if !file_is_tied[*only] => Slot::Assigned(*only),
            _ => Slot::Ambiguous(files),
        })
        .collect();

    AutoAssign { slots, unmatched }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assigned(result: &AutoAssign) -> Vec<Option<usize>> {
        result
            .slots
            .iter()
            .map(|s| match s {
                Slot::Assigned(f) => Some(*f),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn tokenize_splits_case_digits_and_separators() {
        assert_eq!(tokenize("UpArrow"), ["up", "arrow"]);
        assert_eq!(tokenize("11 Diagonal Resize 1"), ["11", "diagonal", "resize", "1"]);
        assert_eq!(tokenize("dgn1"), ["dgn", "1"]);
        assert_eq!(tokenize("I-Beam_v2"), ["i", "beam", "v", "2"]);
        assert_eq!(tokenize("IBeam"), ["ibeam"]);
        assert_eq!(tokenize("  "), Vec::<String>::new());
    }

    #[test]
    fn windows_settings_names_map_every_role() {
        // Same naming as the Windows mouse settings, numbered like many packs.
        let stems: Vec<String> = ROLES
            .iter()
            .enumerate()
            .map(|(i, r)| format!("{} {}", i + 1, r.label))
            .collect();
        let refs: Vec<&str> = stems.iter().map(String::as_str).collect();
        let result = assign_by_name(&refs);
        assert_eq!(assigned(&result), (0..ROLE_COUNT).map(Some).collect::<Vec<_>>());
        assert!(result.unmatched.is_empty());
    }

    #[test]
    fn registry_names_map_every_role() {
        let refs: Vec<&str> = ROLES.iter().map(|r| r.reg_name).collect();
        let result = assign_by_name(&refs);
        assert_eq!(assigned(&result), (0..ROLE_COUNT).map(Some).collect::<Vec<_>>());
    }

    #[test]
    fn short_pack_names_map() {
        let stems = [
            "pointer",
            "help",
            "working",
            "busy",
            "precision",
            "text",
            "handwriting",
            "unavailable",
            "vert",
            "horz",
            "dgn1",
            "dgn2",
            "move",
            "alternate",
            "link",
            "location",
            "person",
        ];
        let result = assign_by_name(&stems);
        assert_eq!(assigned(&result), (0..ROLE_COUNT).map(Some).collect::<Vec<_>>());
    }

    #[test]
    fn longer_phrase_wins_for_a_file() {
        // "Up Arrow" contains "arrow" (Normal Select) but "up arrow" is longer.
        let result = assign_by_name(&["Arrow", "Up Arrow"]);
        assert_eq!(result.slots[0], Slot::Assigned(0));
        assert_eq!(result.slots[13], Slot::Assigned(1));
        // "handwriting" is one word and must not count as "hand".
        let result = assign_by_name(&["Handwriting"]);
        assert_eq!(result.slots[6], Slot::Assigned(0));
        assert_eq!(result.slots[14], Slot::Empty);
    }

    #[test]
    fn two_files_for_one_role_stay_ambiguous() {
        let result = assign_by_name(&["normal.cur", "Normal Select"]);
        // Both files point to Normal Select; the user decides.
        assert_eq!(result.slots[0], Slot::Ambiguous(vec![0, 1]));
        let result = assign_by_name(&["busy", "busy_alt"]);
        assert_eq!(result.slots[3], Slot::Ambiguous(vec![0, 1]));
    }

    #[test]
    fn file_matching_two_roles_equally_is_not_assigned() {
        // "link" (Link Select) and "move" (Move) score the same.
        let result = assign_by_name(&["link move"]);
        assert_eq!(result.slots[12], Slot::Ambiguous(vec![0]));
        assert_eq!(result.slots[14], Slot::Ambiguous(vec![0]));
    }

    #[test]
    fn unknown_names_are_reported() {
        let result = assign_by_name(&["cursor", "frame_03", "Busy"]);
        assert_eq!(result.unmatched, vec![0, 1]);
        assert_eq!(result.slots[3], Slot::Assigned(2));
    }

    #[test]
    fn bare_diagonal_is_not_guessed() {
        let result = assign_by_name(&["diagonal"]);
        assert_eq!(result.slots[10], Slot::Empty);
        assert_eq!(result.slots[11], Slot::Empty);
        assert_eq!(result.unmatched, vec![0]);
    }
}
