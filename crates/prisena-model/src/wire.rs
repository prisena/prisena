//! Schema vocabulary of the types that cross the WebView boundary (ADR-0155
//! decision 6).
//!
//! `prisena-schemas` exports the JSON Schema of every wire type from its
//! `schemars` derivation; the TypeScript types and validators are generated
//! from those schemas. The patterns and helpers here state, next to the Rust
//! types, the rules a schema can express: string shapes and constant
//! `schemaVersion` values. A byte bound is stated as the schema's
//! `maxLength` (which a byte bound always implies) and enforced exactly by the
//! frontend beside the generated validator.

use schemars::r#gen::SchemaGenerator;
use schemars::schema::{InstanceType, Schema, SchemaObject};

/// One line: no control character (Rust's `char::is_control`: C0, DEL, C1).
pub const LINE_PATTERN: &str = "^[^\\u0000-\\u001F\\u007F-\\u009F]*$";
/// A non-empty line.
pub const LABEL_PATTERN: &str = "^[^\\u0000-\\u001F\\u007F-\\u009F]+$";
/// Text that may span lines and tabs but holds no other control character.
pub const TEXT_PATTERN: &str = "^[^\\u0000-\\u0008\\u000B\\u000C\\u000E-\\u001F\\u007F-\\u009F]*$";
/// Non-empty text, such as a warning or a note.
pub const STATEMENT_PATTERN: &str =
    "^[^\\u0000-\\u0008\\u000B\\u000C\\u000E-\\u001F\\u007F-\\u009F]+$";
/// Text with no NUL character.
pub const NO_NUL_PATTERN: &str = "^[^\\u0000]*$";
/// A non-empty string.
pub const NON_EMPTY_PATTERN: &str = "^[\\s\\S]+$";
/// A canonical unsigned decimal of at most twenty digits.
pub const DECIMAL_PATTERN: &str = "^(0|[1-9][0-9]{0,19})$";
/// A lowercase SHA-256 value.
pub const SHA256_PATTERN: &str = "^[0-9a-f]{64}$";

/// A string schema whose only value is `value`, such as a payload's
/// `schemaVersion`.
pub fn constant_string(value: &str) -> Schema {
    SchemaObject {
        instance_type: Some(InstanceType::String.into()),
        const_value: Some(value.into()),
        ..Default::default()
    }
    .into()
}

/// Define `schema_with` functions that state constant strings.
#[macro_export]
macro_rules! constant_schemas {
    ($($(#[$meta:meta])* $name:ident = $value:expr;)+) => {
        $(
            $(#[$meta])*
            pub fn $name(_: &mut ::schemars::r#gen::SchemaGenerator) -> ::schemars::schema::Schema {
                $crate::wire::constant_string($value)
            }
        )+
    };
}

/// The schema of a JSON object with arbitrary members: a plugin-private
/// request.
pub fn json_object(generator: &mut SchemaGenerator) -> Schema {
    generator.subschema_for::<serde_json::Map<String, serde_json::Value>>()
}
