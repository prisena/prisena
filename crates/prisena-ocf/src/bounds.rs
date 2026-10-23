/// Frozen Open limits. `max_source_bytes` counts delivered metadata/framing
/// bytes; skipped stored payload bytes are not claimed as reads.
#[derive(Clone, Debug)]
pub struct AvroOpenBudget {
    pub max_source_bytes: u64,
    pub max_header_bytes: usize,
    pub max_retained_bytes: u64,
    pub max_metadata_entries: usize,
    pub max_schema_nodes: usize,
    pub max_schema_depth: usize,
    pub max_string_bytes: usize,
    pub max_blocks: usize,
    pub max_stored_block_bytes: u64,
    pub max_records_per_block: u64,
    pub max_total_records: u64,
}

impl Default for AvroOpenBudget {
    fn default() -> Self {
        Self {
            max_source_bytes: 64 * 1024 * 1024,
            max_header_bytes: 4 * 1024 * 1024,
            max_retained_bytes: 64 * 1024 * 1024,
            max_metadata_entries: 1024,
            max_schema_nodes: 4096,
            max_schema_depth: 32,
            max_string_bytes: 65_536,
            max_blocks: 16_384,
            max_stored_block_bytes: 64 * 1024 * 1024,
            max_records_per_block: 1_000_000,
            max_total_records: 100_000_000,
        }
    }
}

impl AvroOpenBudget {
    pub(crate) fn validate(&self) -> Result<(), String> {
        let defaults = Self::default();
        let valid = self.max_source_bytes > 0
            && self.max_source_bytes <= defaults.max_source_bytes
            && self.max_header_bytes > 0
            && self.max_header_bytes <= defaults.max_header_bytes
            && self.max_retained_bytes > 0
            && self.max_retained_bytes <= defaults.max_retained_bytes
            && self.max_metadata_entries > 0
            && self.max_metadata_entries <= defaults.max_metadata_entries
            && self.max_schema_nodes > 0
            && self.max_schema_nodes <= defaults.max_schema_nodes
            && self.max_schema_depth > 0
            && self.max_schema_depth <= defaults.max_schema_depth
            && self.max_string_bytes > 0
            && self.max_string_bytes <= defaults.max_string_bytes
            && self.max_blocks > 0
            && self.max_blocks <= defaults.max_blocks
            && self.max_stored_block_bytes <= defaults.max_stored_block_bytes
            && self.max_records_per_block <= defaults.max_records_per_block
            && self.max_total_records <= defaults.max_total_records;
        if !valid {
            return Err("Avro Open limits must be positive (record/payload limits may be zero) and must not exceed the shipped ceilings".into());
        }
        Ok(())
    }
}
