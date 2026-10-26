//! Per-scan scalar interpretation, separate from numerical/source limits.
use super::PhysicalError;
use parquet::basic::{ConvertedType, LogicalType, Type as PhysicalType};
use parquet::schema::types::Type;

#[derive(Clone, Copy, Debug)]
pub(super) enum ScalarPolicy {
    Original,
    // Private proof only until the shared range-profile decision is adopted.
    #[cfg(test)]
    CheckedFlatSignedInt8,
}
impl ScalarPolicy {
    fn signed_int8(self) -> bool {
        match self {
            Self::Original => false,
            #[cfg(test)]
            Self::CheckedFlatSignedInt8 => true,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ScalarLayout {
    Native,
    Utf8,
    SignedInt8,
}
impl From<bool> for ScalarLayout {
    fn from(text: bool) -> Self {
        if text { Self::Utf8 } else { Self::Native }
    }
}
pub(super) fn scalar<E>(
    node: &Type,
    policy: ScalarPolicy,
) -> std::result::Result<ScalarLayout, PhysicalError<E>> {
    let info = node.get_basic_info();
    let converted = info.converted_type();
    let logical = info.logical_type_ref();
    let plain = logical.is_none() && converted == ConvertedType::NONE;
    match node.get_physical_type() {
        PhysicalType::BOOLEAN if plain => Ok(ScalarLayout::Native),
        PhysicalType::INT32
            if plain
                || (logical.is_none() && converted == ConvertedType::INT_32)
                || matches!(logical, Some(LogicalType::Integer(v)) if v.bit_width == 32 && v.is_signed) =>
        {
            Ok(ScalarLayout::Native)
        }
        PhysicalType::INT32
            if policy.signed_int8()
                && matches!(logical, Some(LogicalType::Integer(v)) if v.bit_width == 8 && v.is_signed) =>
        {
            Ok(ScalarLayout::SignedInt8)
        }
        PhysicalType::INT64
            if plain
                || (logical.is_none() && converted == ConvertedType::INT_64)
                || matches!(logical, Some(LogicalType::Integer(v)) if v.bit_width == 64 && v.is_signed) =>
        {
            Ok(ScalarLayout::Native)
        }
        PhysicalType::BYTE_ARRAY if plain => Ok(ScalarLayout::Native),
        PhysicalType::BYTE_ARRAY
            if matches!(logical, Some(LogicalType::String))
                || (logical.is_none() && converted == ConvertedType::UTF8) =>
        {
            Ok(ScalarLayout::Utf8)
        }
        _ => Err(PhysicalError::Unsupported("selected-scalar-type")),
    }
}
