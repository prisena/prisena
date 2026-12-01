//! Immutable path/compact-ID association from the actual official replay.
//! This borrows held source identity; it constructs no path, ID String, account,
//! source or authority. Its inline storage is in the prepaid CheckedFileSource Arc.
use super::*;
const MAX_FILES: usize = super::super::original_input::MAX_ACTIVE_ADDS;
#[derive(Clone, Copy)]
pub(super) struct FileBindings {
    active: [Option<usize>; MAX_FILES],
    count: usize,
}
fn compact_id(file: &PartitionedFile) -> Option<usize> {
    if file.partition_values.len() != 1 {
        return None;
    }
    let ScalarValue::Dictionary(key, value) = &file.partition_values[0] else {
        return None;
    };
    if **key != deltalake_core::arrow::datatypes::DataType::UInt16 {
        return None;
    }
    let ScalarValue::Utf8(Some(text)) = value.as_ref() else {
        return None;
    };
    // Official compact_internal_file_id is ordinal.to_string(). Enforce that
    // exact spelling and finite domain without allocating a new String.
    if text.is_empty() || (text.len() > 1 && text.starts_with('0')) {
        return None;
    }
    let index = text.bytes().try_fold(0usize, |n, digit| {
        digit
            .is_ascii_digit()
            .then(|| usize::from(digit - b'0'))
            .and_then(|digit| n.checked_mul(10)?.checked_add(digit))
    })?;
    (index < MAX_FILES).then_some(index)
}
fn held_index(scope: &Scope, file: &PartitionedFile) -> Option<usize> {
    if file.range.is_some() || file.arrow_schema.is_some() || !file.extensions.is_empty() {
        return None;
    }
    let held = &scope.input.fixture._payment.held;
    let root = held.root_label()?;
    held.session.inspection.active_files.iter().position(|add| {
        add.size == file.object_meta.size
            && raw_member_matches(root, &add.relative_path, &file.object_meta.location)
    })
}
impl FileBindings {
    pub(super) fn new(scope: &Scope, files: &[PartitionedFile]) -> Result<Self> {
        if files.is_empty() || files.len() > MAX_FILES {
            return Err(scope.error("official Delta file list exceeds held profile"));
        }
        let mut result = Self {
            active: [None; MAX_FILES],
            count: files.len(),
        };
        let mut seen = 0u16;
        for file in files {
            let id =
                compact_id(file).ok_or_else(|| scope.error("unexpected compact file identity"))?;
            if id >= files.len() {
                return Err(scope.error("compact file identity exceeds original replay list"));
            }
            let index = held_index(scope, file)
                .ok_or_else(|| scope.error("official file differs from held Add"))?;
            if index >= MAX_FILES {
                return Err(scope.error("held file index exceeds profile"));
            }
            let bit = 1u16 << index;
            if seen & bit != 0 || result.active[id].replace(index).is_some() {
                return Err(scope.error("official file binding repeated"));
            }
            seen |= bit;
        }
        Ok(result)
    }
    pub(super) fn original(&self, scope: &Scope, file: &PartitionedFile) -> Result<usize> {
        let id = compact_id(file).ok_or_else(|| scope.error("unexpected compact file identity"))?;
        let index =
            self.active[id].ok_or_else(|| scope.error("compact file identity was not replayed"))?;
        if held_index(scope, file) != Some(index) {
            return Err(scope.error("file opener differs from original replay binding"));
        }
        Ok(index)
    }
    pub(super) fn validate(&self, scope: &Scope, config: &FileScanConfig) -> Result<()> {
        if config.file_groups.len() != 1 || config.file_groups[0].len() != self.count {
            return Err(scope.error("physical file group differs from original replay"));
        }
        let mut seen = 0u16;
        for file in config.file_groups[0].files() {
            let index = self.original(scope, file)?;
            let bit = 1u16 << index;
            if seen & bit != 0 {
                return Err(scope.error("physical file group repeated held Add"));
            }
            seen |= bit;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_ids_are_the_exact_official_finite_decimal_spelling() {
        fn file(id: &str) -> PartitionedFile {
            let mut file = PartitionedFile::new("/unused.parquet", 1);
            file.partition_values = vec![ScalarValue::Dictionary(
                Box::new(deltalake_core::arrow::datatypes::DataType::UInt16),
                Box::new(ScalarValue::Utf8(Some(id.to_owned()))),
            )];
            file
        }
        for id in 0..MAX_FILES {
            assert_eq!(compact_id(&file(&id.to_string())), Some(id));
        }
        for id in [
            "",
            "00",
            "01",
            "16",
            "-1",
            "+1",
            "a",
            " ",
            "184467440737095516160",
        ] {
            assert_eq!(compact_id(&file(id)), None, "{id:?}");
        }
    }
}
