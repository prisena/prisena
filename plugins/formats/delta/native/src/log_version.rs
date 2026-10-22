//! Lossless log identities inside Worker-minted opaque JSON requests.
use std::fmt;

use prisena_model::document::MAX_EXACT_INTEGER;
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct LogVersion(u64);

impl LogVersion {
    pub(crate) fn get(self) -> u64 {
        self.0
    }
}
impl From<u64> for LogVersion {
    fn from(version: u64) -> Self {
        Self(version)
    }
}
impl Serialize for LogVersion {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0.to_string())
    }
}
impl<'de> Deserialize<'de> for LogVersion {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct VersionVisitor;
        impl<'de> Visitor<'de> for VersionVisitor {
            type Value = LogVersion;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a canonical Delta Version string or an exact JSON integer")
            }
            fn visit_str<E: de::Error>(self, text: &str) -> Result<Self::Value, E> {
                let canonical = text == "0"
                    || (text
                        .as_bytes()
                        .first()
                        .is_some_and(|b| matches!(b, b'1'..=b'9'))
                        && text.bytes().all(|b| b.is_ascii_digit()));
                if !canonical || text.len() > 19 {
                    return Err(E::custom("Delta Version is not canonical unsigned decimal"));
                }
                text.parse::<u64>()
                    .ok()
                    .filter(|version| *version <= i64::MAX as u64)
                    .map(LogVersion)
                    .ok_or_else(|| E::custom("Delta Version is outside its supported range"))
            }
            fn visit_u64<E: de::Error>(self, version: u64) -> Result<Self::Value, E> {
                // Safe old requests remain readable; an unsafe number may
                // already have rounded in the WebView and cannot identify a log.
                if version > MAX_EXACT_INTEGER {
                    return Err(E::custom(
                        "Delta Version must use decimal text above the JSON exact-integer bound",
                    ));
                }
                Ok(LogVersion(version))
            }
            fn visit_i64<E: de::Error>(self, version: i64) -> Result<Self::Value, E> {
                let version = u64::try_from(version)
                    .map_err(|_| E::custom("Delta Version cannot be negative"))?;
                self.visit_u64(version)
            }
        }
        deserializer.deserialize_any(VersionVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn worker_log_identities_are_decimal_text_even_above_javascript_precision() {
        for version in [
            0,
            9,
            MAX_EXACT_INTEGER,
            MAX_EXACT_INTEGER + 1,
            MAX_EXACT_INTEGER + 2,
            i64::MAX as u64,
        ] {
            let encoded = serde_json::to_value(LogVersion::from(version)).unwrap();
            assert_eq!(encoded, json!(version.to_string()));
            assert_eq!(
                serde_json::from_value::<LogVersion>(encoded).unwrap().get(),
                version
            );
        }
    }

    #[test]
    fn old_exact_numbers_work_but_rounded_or_noncanonical_identities_refuse() {
        for version in [0, 9, MAX_EXACT_INTEGER] {
            assert_eq!(
                serde_json::from_value::<LogVersion>(json!(version))
                    .unwrap()
                    .get(),
                version
            );
        }
        for invalid in [
            json!(MAX_EXACT_INTEGER + 1),
            json!(MAX_EXACT_INTEGER + 2),
            json!(-1),
            json!(1.5),
            json!(""),
            json!("01"),
            json!("+1"),
            json!("-1"),
            json!(" 1"),
            json!("1.0"),
            json!((i64::MAX as u64 + 1).to_string()),
            json!("99999999999999999999999999"),
            json!(null),
            json!(true),
        ] {
            assert!(
                serde_json::from_value::<LogVersion>(invalid.clone()).is_err(),
                "{invalid}"
            );
        }
    }
}
