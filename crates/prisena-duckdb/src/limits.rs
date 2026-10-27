use crate::{Error, ErrorCode, Result};

pub const MIB: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OpenLimits {
    pub source_bytes: u64,
    pub schemas: usize,
    pub tables: usize,
    pub columns: usize,
    pub columns_per_table: usize,
    pub constraints: usize,
    pub constraints_per_table: usize,
    pub identifier_bytes: usize,
    pub field_bytes: usize,
    pub copied_metadata_bytes: usize,
    pub managed_bytes: usize,
}

impl Default for OpenLimits {
    fn default() -> Self {
        Self {
            source_bytes: 16 * 1024 * 1024 * 1024,
            schemas: 64,
            tables: 256,
            columns: 4096,
            columns_per_table: 64,
            constraints: 4096,
            constraints_per_table: 64,
            identifier_bytes: 1024,
            field_bytes: 4096,
            copied_metadata_bytes: 8 * MIB,
            managed_bytes: 64 * MIB,
        }
    }
}
impl OpenLimits {
    pub fn validate(self) -> Result<Self> {
        let max = Self::default();
        if self.source_bytes > max.source_bytes
            || self.schemas == 0
            || self.schemas > max.schemas
            || self.tables == 0
            || self.tables > max.tables
            || self.columns == 0
            || self.columns > max.columns
            || self.columns_per_table == 0
            || self.columns_per_table > max.columns_per_table
            || self.constraints == 0
            || self.constraints > max.constraints
            || self.constraints_per_table == 0
            || self.constraints_per_table > max.constraints_per_table
            || self.identifier_bytes == 0
            || self.identifier_bytes > max.identifier_bytes
            || self.field_bytes == 0
            || self.field_bytes > max.field_bytes
            || self.copied_metadata_bytes == 0
            || self.copied_metadata_bytes > max.copied_metadata_bytes
            || self.managed_bytes == 0
            || self.managed_bytes > max.managed_bytes
        {
            return Err(Error::new(ErrorCode::InvalidLimits, "open"));
        }
        Ok(self)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScanLimits {
    pub batch_rows: usize,
    pub batch_buffer_bytes: usize,
    pub cell_bytes: usize,
    pub managed_bytes: usize,
    /// Live original Arrow nodes, including aliases retained downstream.
    pub buffer_slots: usize,
    pub array_slots: usize,
}
impl Default for ScanLimits {
    fn default() -> Self {
        Self {
            batch_rows: 8192,
            batch_buffer_bytes: MIB,
            cell_bytes: 4096,
            managed_bytes: 16 * MIB,
            buffer_slots: 4096,
            array_slots: 4096,
        }
    }
}
impl ScanLimits {
    pub fn validate(self) -> Result<Self> {
        let max = Self::default();
        if self.batch_rows == 0
            || self.batch_rows > max.batch_rows
            || self.batch_buffer_bytes == 0
            || self.batch_buffer_bytes > max.batch_buffer_bytes
            || self.cell_bytes == 0
            || self.cell_bytes > max.cell_bytes
            || self.managed_bytes == 0
            || self.managed_bytes > max.managed_bytes
            || self.buffer_slots == 0
            || self.buffer_slots > max.buffer_slots
            || self.array_slots == 0
            || self.array_slots > max.array_slots
        {
            return Err(Error::new(ErrorCode::InvalidLimits, "scan"));
        }
        Ok(self)
    }

    /// One enforced cumulative leaf working capacity, not a native C++/RSS
    /// allowance. Callers separately prepay their schema/factory/driver layouts.
    pub fn working_bytes(self) -> Result<usize> {
        Ok(self.validate()?.managed_bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn caller_limits_can_narrow_but_cannot_expand_the_closed_development_policy() {
        OpenLimits::default().validate().unwrap();
        ScanLimits::default().validate().unwrap();
        assert!(
            OpenLimits {
                columns_per_table: 65,
                ..OpenLimits::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            OpenLimits {
                constraints_per_table: 65,
                ..OpenLimits::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            OpenLimits {
                constraints: 4097,
                ..OpenLimits::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            ScanLimits {
                cell_bytes: 4097,
                ..ScanLimits::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            ScanLimits {
                batch_rows: 0,
                ..ScanLimits::default()
            }
            .validate()
            .is_err()
        );
        ScanLimits {
            batch_rows: 1,
            cell_bytes: 1,
            ..ScanLimits::default()
        }
        .validate()
        .unwrap();
    }
}
