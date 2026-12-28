//! Find inputs whose outputs would overwrite each other.

use std::collections::HashMap;

use super::Input;
use crate::text::{os_text, path_text};

const HINT: &str = "run them separately with different --output directories";

/// An output key that the run itself uses, and the message tail explaining why.
#[derive(Clone, Copy, Debug)]
pub struct Reserved {
    pub key: &'static str,
    pub reason: &'static str,
}

/// The error for two inputs whose outputs would overlap, or `None`: a `reserved` key, the same
/// key, or one key whose segments are a proper prefix of another's (`OUTDIR/K/` is shared).
/// Keys are compared as a case-insensitive file system would (`A` and `a` collide).
pub fn collision_error(inputs: &[Input], reserved: &[Reserved]) -> Option<String> {
    let problem = reserved_collision(inputs, reserved)
        .or_else(|| same_key_collision(inputs).map(|text| format!("{text}; {HINT}")))
        .or_else(|| prefix_collision(inputs).map(|text| format!("{text}; {HINT}")))?;
    Some(format!("error: output name collision: {problem}"))
}

/// `name` as a case-insensitive file system compares it: each character upper-cased on its own
/// (`σ` and `ς` both become `Σ`), and kept when that would give several (`ß` stays `ß`, so it
/// does not match `ss`).
pub fn case_key(name: &str) -> String {
    name.chars()
        .map(|c| {
            let mut upper = c.to_uppercase();
            match (upper.next(), upper.next()) {
                (Some(only), None) => only,
                _ => c,
            }
        })
        .collect()
}

fn parts(input: &Input) -> Vec<String> {
    input.key.iter().map(os_text).collect()
}

fn folded(parts: &[String]) -> Vec<String> {
    parts.iter().map(|part| case_key(part)).collect()
}

fn key_text(input: &Input) -> String {
    parts(input).join("/")
}

fn reserved_collision(inputs: &[Input], reserved: &[Reserved]) -> Option<String> {
    inputs.iter().find_map(|input| {
        let key = key_text(input);
        let hit = reserved
            .iter()
            .find(|r| case_key(r.key) == case_key(&key))?;
        let how = if key == hit.key {
            String::new()
        } else {
            format!(", which differs only in case from '{}'", hit.key)
        };
        let path = path_text(&input.path);
        Some(format!("{path} maps to '{key}'{how}; {}", hit.reason))
    })
}

fn same_key_collision(inputs: &[Input]) -> Option<String> {
    let mut by_key: HashMap<Vec<String>, &Input> = HashMap::new();
    inputs.iter().find_map(|input| {
        let first = by_key.insert(folded(&parts(input)), input)?;
        let (one, two) = (key_text(first), key_text(input));
        let maps = if first.key == input.key {
            format!("both map to '{two}'")
        } else {
            format!("map to '{one}' and '{two}', which differ only in case")
        };
        let (first, second) = (path_text(&first.path), path_text(&input.path));
        Some(format!("{first} and {second} {maps}"))
    })
}

/// Called only when no two keys are equal, so each folded key belongs to one input.
fn prefix_collision(inputs: &[Input]) -> Option<String> {
    let by_key: HashMap<_, _> = inputs
        .iter()
        .map(|input| (folded(&parts(input)), input))
        .collect();
    inputs.iter().find_map(|input| {
        let long = parts(input);
        let folded = folded(&long);
        let short = (1..folded.len()).find_map(|n| by_key.get(&folded[..n]))?;
        let short_parts = parts(short);
        let case = if long.starts_with(&short_parts) {
            ""
        } else {
            " (the names differ only in case)"
        };
        let shared = key_text(short);
        Some(format!(
            "{} maps to '{shared}' and {} to '{}', which would share the directory \
             '{shared}'{case}",
            path_text(&short.path),
            path_text(&input.path),
            key_text(input),
        ))
    })
}
