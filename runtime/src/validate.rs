// SPDX-License-Identifier: BSD-2-Clause
//! YANG constraint checks used by the `Validate` implementations that
//! `pyang-rust` generates.
//!
//! Error paths are relative to the struct whose `validate` is called, for
//! example `/observationPoint[name="pcap"]/observationDomainId`.

use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fmt::{self, Debug};
use std::sync::{Arc, Mutex, OnceLock};

/// One constraint violation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError {
    /// Location of the offending node.
    pub path: String,
    /// What is wrong.
    pub message: String,
}

impl ValidationError {
    pub fn new(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            write!(f, "{}", self.message)
        } else {
            write!(f, "{}: {}", self.path, self.message)
        }
    }
}

impl std::error::Error for ValidationError {}

/// Implemented by every generated container and list struct.
pub trait Validate {
    /// Append all violations found in `self` (and below) to `errors`.
    fn validate_into(&self, path: &str, errors: &mut Vec<ValidationError>);

    /// Key of a list entry, e.g. `name="pcap"`; `None` for non-list structs
    /// and for entries whose key is missing.
    fn item_label(&self) -> Option<String> {
        None
    }

    /// Check all constraints; `Err` holds every violation found.
    fn validate(&self) -> Result<(), Vec<ValidationError>> {
        let mut errors = Vec::new();
        self.validate_into("", &mut errors);
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

/// `path/name`
pub fn join(path: &str, name: &str) -> String {
    format!("{path}/{name}")
}

/// `path/name[index]`
pub fn join_index(path: &str, name: &str, index: usize) -> String {
    format!("{path}/{name}[{index}]")
}

/// `path/name[label]`, or `path/name[index]` when the entry has no key.
pub fn item_path(path: &str, name: &str, label: Option<String>, index: usize) -> String {
    match label {
        Some(label) => format!("{path}/{name}[{label}]"),
        None => join_index(path, name, index),
    }
}

/// `name="value"` for a list key.
pub fn key_part<T: Debug>(name: &str, value: &T) -> String {
    format!("{name}={value:?}")
}

/// A mandatory node is absent.
pub fn missing(errors: &mut Vec<ValidationError>, path: &str) {
    errors.push(ValidationError::new(path, "missing mandatory node"));
}

/// `range` check; `ranges` are inclusive `(low, high)` pairs.
pub fn check_range<T: PartialOrd + Copy + Debug>(
    errors: &mut Vec<ValidationError>,
    path: &str,
    value: T,
    ranges: &[(T, T)],
    spec: &str,
) {
    if !ranges.iter().any(|&(lo, hi)| lo <= value && value <= hi) {
        errors.push(ValidationError::new(
            path,
            format!("value {value:?} is out of range {spec}"),
        ));
    }
}

/// `length` check (in characters); `ranges` are inclusive pairs.
pub fn check_length(
    errors: &mut Vec<ValidationError>,
    path: &str,
    length: usize,
    ranges: &[(u64, u64)],
    spec: &str,
) {
    let length = length as u64;
    if !ranges.iter().any(|&(lo, hi)| lo <= length && length <= hi) {
        errors.push(ValidationError::new(
            path,
            format!("length {length} is out of range {spec}"),
        ));
    }
}

/// `pattern` check; every `(pattern, invert-match)` must hold.
pub fn check_patterns(
    errors: &mut Vec<ValidationError>,
    path: &str,
    value: &str,
    patterns: &[(&str, bool)],
) {
    for &(pattern, invert) in patterns {
        match regex_for(pattern) {
            Some(re) => {
                if re.is_match(value) == invert {
                    let how = if invert { "matches" } else { "does not match" };
                    errors.push(ValidationError::new(
                        path,
                        format!("value {value:?} {how} the pattern {pattern}"),
                    ));
                }
            }
            None => errors.push(ValidationError::new(
                path,
                format!("the pattern {pattern} is not supported by the regex engine"),
            )),
        }
    }
}

/// `min-elements` / `max-elements` check.
pub fn check_count(
    errors: &mut Vec<ValidationError>,
    path: &str,
    count: usize,
    min: usize,
    max: Option<usize>,
) {
    if count < min {
        errors.push(ValidationError::new(
            path,
            format!("{count} entries, at least {min} required"),
        ));
    }
    if let Some(max) = max {
        if count > max {
            errors.push(ValidationError::new(
                path,
                format!("{count} entries, at most {max} allowed"),
            ));
        }
    }
}

/// List keys must be unique. Entries without a key are reported elsewhere.
pub fn check_unique<I>(errors: &mut Vec<ValidationError>, path: &str, labels: I)
where
    I: IntoIterator<Item = Option<String>>,
{
    let mut seen = HashSet::new();
    for label in labels.into_iter().flatten() {
        if !seen.insert(label.clone()) {
            errors.push(ValidationError::new(
                format!("{path}[{label}]"),
                "duplicate list key",
            ));
        }
    }
}

/// At most one case of a choice may be present; a mandatory choice needs one.
pub fn check_choice(
    errors: &mut Vec<ValidationError>,
    path: &str,
    choice: &str,
    present: &[&str],
    mandatory: bool,
) {
    if present.len() > 1 {
        errors.push(ValidationError::new(
            path,
            format!(
                "only one case of the choice {choice} may be present (found {})",
                present.join(", ")
            ),
        ));
    } else if present.is_empty() && mandatory {
        errors.push(ValidationError::new(
            path,
            format!("the choice {choice} requires one of its cases"),
        ));
    }
}

/// Compile a YANG (XSD) pattern. YANG patterns match the whole value.
///
/// XSD features that the `regex` crate lacks are rejected: character class
/// subtraction (`[a-z-[aeiou]]`, which `regex` would read as a union) and the
/// escapes `\i`, `\I`, `\c` and `\C`. Generated code lists its patterns in
/// `PATTERNS`, so a test can call this for each one.
pub fn compile_pattern(xsd: &str) -> Result<Regex, String> {
    if xsd.contains("-[") {
        return Err("XSD character class subtraction is not supported".to_string());
    }
    for escape in ["\\i", "\\I", "\\c", "\\C"] {
        if xsd.contains(escape) {
            return Err(format!("XSD escape {escape} is not supported"));
        }
    }
    Regex::new(&format!("^(?:{xsd})$")).map_err(|e| e.to_string())
}

fn regex_for(xsd: &str) -> Option<Arc<Regex>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<Arc<Regex>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
    cache
        .entry(xsd.to_string())
        .or_insert_with(|| compile_pattern(xsd).ok().map(Arc::new))
        .clone()
}

/// Checks an `identityref` value (RFC 7951, section 6.8).
///
/// `derived` lists the `(module, identity)` pairs derived from the base
/// identities, `home` is the module of the leaf. The value must be
/// `module:identity`, or a plain `identity` when it is defined in `home`.
/// A qualified value whose module defines none of `derived` is accepted: that
/// module may not have been given to the generator.
pub fn check_identity(
    errors: &mut Vec<ValidationError>,
    path: &str,
    value: &str,
    home: &str,
    derived: &[(&str, &str)],
) {
    let valid = match value.split_once(':') {
        Some((module, name)) => {
            derived.iter().any(|&(m, n)| m == module && n == name)
                || !derived.iter().any(|&(m, _)| m == module)
        }
        None => derived.iter().any(|&(m, n)| m == home && n == value),
    };
    if !valid {
        errors.push(ValidationError::new(
            path,
            format!(
                "value {value:?} is not an identity derived from the base \
                 (use module:identity for an identity of another module)"
            ),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_length_pattern() {
        let mut e = Vec::new();
        check_range(&mut e, "/x", 5u16, &[(1, 10)], "1..10");
        check_range(&mut e, "/x", 11u16, &[(1, 10)], "1..10");
        check_length(&mut e, "/y", 3, &[(1, 2)], "1..2");
        check_patterns(&mut e, "/z", "a b", &[(r"\S+", false)]);
        check_patterns(&mut e, "/z", "ab", &[(r"\S+", false)]);
        check_patterns(&mut e, "/z", "ab", &[(r"a.*", true)]);
        let paths: Vec<_> = e.iter().map(|x| x.path.as_str()).collect();
        assert_eq!(paths, ["/x", "/y", "/z", "/z"]);
    }

    #[test]
    fn identityref() {
        let derived = [("m", "a"), ("m", "b"), ("other", "c")];
        let mut e = Vec::new();
        check_identity(&mut e, "/ok", "a", "m", &derived);
        check_identity(&mut e, "/ok", "m:b", "m", &derived);
        check_identity(&mut e, "/ok", "other:c", "m", &derived);
        // A module that is not known to the generator cannot be judged.
        check_identity(&mut e, "/ok", "elsewhere:x", "m", &derived);
        assert!(e.is_empty());
        // Defined in another module: it must be qualified.
        check_identity(&mut e, "/bad1", "c", "m", &derived);
        // Not derived from the base.
        check_identity(&mut e, "/bad2", "x", "m", &derived);
        check_identity(&mut e, "/bad3", "m:x", "m", &derived);
        let paths: Vec<_> = e.iter().map(|x| x.path.as_str()).collect();
        assert_eq!(paths, ["/bad1", "/bad2", "/bad3"]);
    }

    #[test]
    fn count_unique_choice() {
        let mut e = Vec::new();
        check_count(&mut e, "/l", 0, 1, None);
        check_count(&mut e, "/l", 3, 0, Some(2));
        check_unique(
            &mut e,
            "/l",
            [Some("a".to_string()), None, Some("a".to_string())],
        );
        check_choice(&mut e, "/", "c", &["a", "b"], false);
        check_choice(&mut e, "/", "c", &[], true);
        check_choice(&mut e, "/", "c", &["a"], true);
        assert_eq!(e.len(), 5);
    }

    #[test]
    fn xsd_pattern_is_anchored() {
        let re = compile_pattern(r"[0-9]+").unwrap();
        assert!(re.is_match("123"));
        assert!(!re.is_match("123x"));
        assert!(compile_pattern(r"[a-z-[aeiou]]").is_err());
        assert!(compile_pattern(r"\i\c*").is_err());
    }
}
