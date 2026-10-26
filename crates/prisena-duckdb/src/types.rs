#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimestampUnit {
    Second,
    Millisecond,
    Microsecond,
    Nanosecond,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PrimitiveType {
    Null,
    Boolean,
    Int8,
    Int16,
    Int32,
    Int64,
    UInt8,
    UInt16,
    UInt32,
    UInt64,
    Float32,
    Float64,
    Utf8,
    Binary,
    Date32,
    Timestamp { unit: TimestampUnit, utc: bool },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TypeSupport {
    Primitive(PrimitiveType),
    Unsupported { native_type_id: u32 },
}

impl TypeSupport {
    /// Public C API v1 duckdb_type IDs, not internal LogicalTypeId values.
    /// Row admission still requires generated/external-dependency proof and
    /// an actual checked conversion. A type match alone grants no row path.
    pub fn from_capi_type(id: u32) -> Self {
        use PrimitiveType::*;
        let primitive = match id {
            1 => Boolean,
            2 => Int8,
            3 => Int16,
            4 => Int32,
            5 => Int64,
            6 => UInt8,
            7 => UInt16,
            8 => UInt32,
            9 => UInt64,
            10 => Float32,
            11 => Float64,
            12 => Timestamp {
                unit: TimestampUnit::Microsecond,
                utc: false,
            },
            13 => Date32,
            17 => Utf8,
            18 => Binary,
            20 => Timestamp {
                unit: TimestampUnit::Second,
                utc: false,
            },
            21 => Timestamp {
                unit: TimestampUnit::Millisecond,
                utc: false,
            },
            22 => Timestamp {
                unit: TimestampUnit::Nanosecond,
                utc: false,
            },
            31 => Timestamp {
                unit: TimestampUnit::Microsecond,
                utc: true,
            },
            36 => Null,
            _ => return Self::Unsupported { native_type_id: id },
        };
        Self::Primitive(primitive)
    }
}
