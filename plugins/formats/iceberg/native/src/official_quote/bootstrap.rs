//! Name only the existing fixed trait-default caches. This constructs no
//! Schema, Name, Snapshot, Value, input source or custom registered validator.
//! Source/artifact/concurrency qualification and process lifetime payment stay
//! separate; returned facts are not a constructor/admission capability.
use apache_avro::validator::{RecordFieldNameValidator, SchemaNameValidator};
const NAME_PATTERN: &str = r"^((?P<namespace>([A-Za-z_][A-Za-z0-9_]*(\.[A-Za-z_][A-Za-z0-9_]*)*)?)\.)?(?P<name>[A-Za-z_][A-Za-z0-9_]*)$";
const FIELD_PATTERN: &str = r"^[A-Za-z_][A-Za-z0-9_]*$";
struct ExistingDefaults;
impl SchemaNameValidator for ExistingDefaults {}
impl RecordFieldNameValidator for ExistingDefaults {}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FixedValidatorFacts {
    pub name_pattern_bytes: usize,
    pub name_capture_groups: usize,
    pub field_pattern_bytes: usize,
    pub field_capture_groups: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProfileMismatch;
/// The statics in trait default method bodies are the existing named global
/// statics shared across monomorphizations. This does NOT call a setter. Empty
/// haystacks force one fixed-source cache but do not certify maximum epsilon
/// stack capacity or maximum concurrent pool count: BOOTSTRAP.md states those
/// remaining source-only process gates explicitly.
pub fn force_existing_fixed_validators() -> Result<FixedValidatorFacts, ProfileMismatch> {
    let name = SchemaNameValidator::regex(&ExistingDefaults);
    let field = RecordFieldNameValidator::regex(&ExistingDefaults);
    if name.as_str() != NAME_PATTERN
        || field.as_str() != FIELD_PATTERN
        || name.captures_len() != 6
        || field.captures_len() != 1
    {
        return Err(ProfileMismatch);
    }
    let _ = name.is_match("");
    let _ = field.is_match("");
    Ok(FixedValidatorFacts {
        name_pattern_bytes: name.as_str().len(),
        name_capture_groups: name.captures_len(),
        field_pattern_bytes: field.as_str().len(),
        field_capture_groups: field.captures_len(),
    })
}
