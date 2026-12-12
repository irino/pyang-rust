// SPDX-License-Identifier: BSD-2-Clause
//! Serializers for YANG types that RFC 7951 encodes as JSON strings.
//!
//! These are the counterparts of [`crate::de`]: `int64`, `uint64` and
//! `decimal64` are written as strings. Use them with
//! `#[serde(serialize_with = "...")]`.

use serde::{Serialize, Serializer};

/// A number that RFC 7951 writes as a JSON string.
pub trait WireString {
    /// The JSON string form of the value.
    fn wire_string(&self) -> String;
}

impl WireString for i64 {
    fn wire_string(&self) -> String {
        self.to_string()
    }
}

impl WireString for u64 {
    fn wire_string(&self) -> String {
        self.to_string()
    }
}

/// `decimal64`: the canonical form has at least one digit after the decimal
/// point. `f64` has no fraction-digits, so the shortest text that reads back
/// as the same value is used.
impl WireString for f64 {
    fn wire_string(&self) -> String {
        let text = self.to_string();
        if text.contains('.') || !self.is_finite() {
            text
        } else {
            format!("{text}.0")
        }
    }
}

/// For an optional leaf (`Option<T>`).
pub fn opt<S, T>(value: &Option<T>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
    T: WireString,
{
    match value {
        Some(v) => serializer.serialize_str(&v.wire_string()),
        None => serializer.serialize_none(),
    }
}

/// For a leaf-list (`Vec<T>`).
pub fn vec<S, T>(values: &[T], serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
    T: WireString,
{
    values
        .iter()
        .map(WireString::wire_string)
        .collect::<Vec<String>>()
        .serialize(serializer)
}

#[cfg(test)]
mod tests {
    use serde::Serialize;

    #[derive(Serialize)]
    struct Holder {
        #[serde(serialize_with = "crate::ser::opt")]
        big: Option<u64>,
        #[serde(serialize_with = "crate::ser::opt")]
        dec: Option<f64>,
        #[serde(serialize_with = "crate::ser::vec")]
        list: Vec<i64>,
    }

    #[test]
    fn writes_strings() {
        let h = Holder {
            big: Some(u64::MAX),
            dec: Some(1.5),
            list: vec![1, -2],
        };
        assert_eq!(
            serde_json::to_string(&h).unwrap(),
            r#"{"big":"18446744073709551615","dec":"1.5","list":["1","-2"]}"#
        );
    }

    #[test]
    fn decimal_has_a_fraction_digit() {
        let h = Holder {
            big: None,
            dec: Some(2.0),
            list: vec![],
        };
        assert_eq!(
            serde_json::to_string(&h).unwrap(),
            r#"{"big":null,"dec":"2.0","list":[]}"#
        );
    }
}
