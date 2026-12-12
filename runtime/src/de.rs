// SPDX-License-Identifier: BSD-2-Clause
//! Deserializers for YANG types that RFC 7951 encodes as JSON strings.
//!
//! `int64`, `uint64` and `decimal64` are strings in RFC 7951, but hand-written
//! configuration files often use plain numbers. These functions accept both.
//! Use them with `#[serde(default, deserialize_with = "...")]`.

use serde::de::{Deserializer, Error};
use serde::Deserialize;
use std::fmt::Display;
use std::str::FromStr;

#[derive(Deserialize)]
#[serde(untagged)]
enum NumberOrString<T> {
    Number(T),
    Text(String),
}

impl<T> NumberOrString<T>
where
    T: FromStr,
    T::Err: Display,
{
    fn into_value<E: Error>(self) -> Result<T, E> {
        match self {
            NumberOrString::Number(v) => Ok(v),
            NumberOrString::Text(s) => s
                .parse::<T>()
                .map_err(|e| E::custom(format!("invalid number {s:?}: {e}"))),
        }
    }
}

/// For an optional leaf (`Option<T>`).
pub fn opt<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + FromStr,
    T::Err: Display,
{
    Option::<NumberOrString<T>>::deserialize(deserializer)?
        .map(NumberOrString::into_value)
        .transpose()
}

/// For a leaf-list (`Vec<T>`).
pub fn vec<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + FromStr,
    T::Err: Display,
{
    Vec::<NumberOrString<T>>::deserialize(deserializer)?
        .into_iter()
        .map(NumberOrString::into_value)
        .collect()
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    #[derive(Debug, Deserialize)]
    struct Holder {
        #[serde(default, deserialize_with = "crate::de::opt")]
        big: Option<u64>,
        #[serde(default, deserialize_with = "crate::de::opt")]
        dec: Option<f64>,
        #[serde(default, deserialize_with = "crate::de::vec")]
        list: Vec<i64>,
    }

    #[test]
    fn accepts_numbers_and_strings() {
        let h: Holder =
            serde_json::from_str(r#"{"big":"18446744073709551615","dec":"1.50","list":[1,"-2"]}"#)
                .unwrap();
        assert_eq!(h.big, Some(u64::MAX));
        assert_eq!(h.dec, Some(1.5));
        assert_eq!(h.list, vec![1, -2]);

        let h: Holder = serde_json::from_str(r#"{"big":7,"dec":2}"#).unwrap();
        assert_eq!(h.big, Some(7));
        assert_eq!(h.dec, Some(2.0));
    }

    #[test]
    fn absent_and_null_are_none() {
        let h: Holder = serde_json::from_str("{}").unwrap();
        assert_eq!(h.big, None);
        let h: Holder = serde_json::from_str(r#"{"big":null}"#).unwrap();
        assert_eq!(h.big, None);
    }

    #[test]
    fn rejects_bad_text() {
        assert!(serde_json::from_str::<Holder>(r#"{"big":"abc"}"#).is_err());
        assert!(serde_json::from_str::<Holder>(r#"{"big":"-1"}"#).is_err());
    }
}
