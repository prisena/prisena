//! Closed, zero-source-I/O routing for the two retained Document request forms.
//! Decode fields directly: a nullable legacy selector still has key presence,
//! so it cannot conceal duplicate keys or a mixed Complete selector.
use std::fmt;

use prisena_format_worker_runtime::AdapterFailure;
use serde::de::{self, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};

use crate::{document, document_complete};

/// The original JSON-only window shape, shared by every legacy projection.
#[derive(Debug, Default)]
pub(super) struct LegacyWindowRequest {
    pub(super) offset: u32,
    pub(super) section: Option<document::Section>,
}

#[derive(Debug)]
pub(super) enum Request {
    Legacy(LegacyWindowRequest),
    Complete(document_complete::Request),
}
impl Request {
    /// A JSON-only Session cannot serve Complete evidence. The normal adapter
    /// routes an actual Complete Session before calling this compatibility gate;
    /// recognizing a request never changes an existing Session's ownership.
    pub(super) fn json_only(self) -> Result<LegacyWindowRequest, AdapterFailure> {
        match self {
            Self::Legacy(request) => Ok(request),
            Self::Complete(_) => Err(crate::failure(
                "icebergUnsupported",
                "Complete retained projections require a Complete captured Session",
            )),
        }
    }
}

#[derive(Deserialize)]
#[serde(field_identifier, rename_all = "camelCase")]
enum Field {
    Offset,
    Section,
    CompleteSection,
}

impl<'de> Deserialize<'de> for Request {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct RequestVisitor;
        impl<'de> Visitor<'de> for RequestVisitor {
            type Value = Request;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("one legacy or Complete retained projection object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Request, A::Error> {
                let mut offset = None;
                let mut section = None;
                let mut section_seen = false;
                let mut complete_section = None;
                while let Some(field) = map.next_key::<Field>()? {
                    match field {
                        Field::Offset => {
                            if offset.is_some() {
                                return Err(de::Error::duplicate_field("offset"));
                            }
                            // Null is invalid, so Some also records key presence.
                            offset = Some(map.next_value::<u32>()?);
                        }
                        Field::Section => {
                            if section_seen {
                                return Err(de::Error::duplicate_field("section"));
                            }
                            if complete_section.is_some() {
                                return Err(de::Error::custom(
                                    "mixed retained projection selectors",
                                ));
                            }
                            section_seen = true;
                            section = map.next_value::<Option<document::Section>>()?;
                        }
                        Field::CompleteSection => {
                            if complete_section.is_some() {
                                return Err(de::Error::duplicate_field("completeSection"));
                            }
                            if section_seen {
                                return Err(de::Error::custom(
                                    "mixed retained projection selectors",
                                ));
                            }
                            // Complete Section is non-nullable. Its closed enum
                            // decodes its own fields without a Value/content tree.
                            complete_section =
                                Some(map.next_value::<document_complete::Section>()?);
                        }
                    }
                }
                Ok(match complete_section {
                    Some(complete_section) => Request::Complete(document_complete::Request {
                        complete_section,
                        offset: offset.ok_or_else(|| de::Error::missing_field("offset"))?,
                    }),
                    None => Request::Legacy(LegacyWindowRequest {
                        offset: offset.unwrap_or_default(),
                        section,
                    }),
                })
            }
        }
        deserializer.deserialize_map(RequestVisitor)
    }
}

/// Function identity is checked alongside the shape; a Complete Snapshot page
/// still names iceberg.metadata, never the legacy iceberg.snapshots callback.
pub(super) fn route(
    bytes: &[u8],
    function: &str,
    subject: &str,
) -> Result<Request, AdapterFailure> {
    let request = crate::request::<Request>(bytes, subject)?;
    let selector = match function.strip_prefix("iceberg.") {
        Some(selector @ ("metadata" | "schema" | "snapshots" | "history" | "raw")) => selector,
        _ => return Err(AdapterFailure::new("invalidRequest", "iceberg-function")),
    };
    let invalid_section = || {
        AdapterFailure::new(
            "invalidRequest",
            if selector == "raw" {
                "iceberg-raw"
            } else {
                "iceberg-section"
            },
        )
    };
    match &request {
        Request::Legacy(legacy) => {
            if let Some(section) = legacy.section
                && section.function() != selector
            {
                return Err(invalid_section());
            }
        }
        Request::Complete(complete) if complete.function_id() != function => {
            return Err(invalid_section());
        }
        Request::Complete(_) => (),
    }
    Ok(request)
}

#[cfg(test)]
mod tests;
