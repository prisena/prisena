use crate::{LimitAxis, MAX_RANGE_BYTES, StorageFailure};

/// The inclusive HTTP range derived from the admitted object witness.
pub(super) struct ObjectRange {
    first: u64,
    last: u64,
    length: u32,
    total: u64,
}

impl ObjectRange {
    pub(super) fn new(first: u64, length: u32, total: u64) -> Result<Self, StorageFailure> {
        if !(1..=MAX_RANGE_BYTES).contains(&length) {
            return Err(StorageFailure::Limit(LimitAxis::RangeLength));
        }
        let last = first
            .checked_add(u64::from(length) - 1)
            .filter(|last| *last < total)
            .ok_or(StorageFailure::Protocol)?;
        Ok(Self {
            first,
            last,
            length,
            total,
        })
    }

    pub(super) fn request_header(&self) -> String {
        format!("bytes={}-{}", self.first, self.last)
    }

    pub(super) fn validate_headers(
        &self,
        content_range: &str,
        content_length: &str,
    ) -> Result<(), StorageFailure> {
        let (unit, range_and_total) = content_range
            .split_once(' ')
            .ok_or(StorageFailure::Protocol)?;
        if !unit.eq_ignore_ascii_case("bytes") {
            return Err(StorageFailure::Protocol);
        }
        let (range, total) = range_and_total
            .split_once('/')
            .ok_or(StorageFailure::Protocol)?;
        let (first, last) = range.split_once('-').ok_or(StorageFailure::Protocol)?;
        let (first, last, total) = (decimal(first)?, decimal(last)?, decimal(total)?);
        if first != self.first
            || last != self.last
            || last >= total
            || decimal(content_length)? != u64::from(self.length)
        {
            return Err(StorageFailure::Protocol);
        }
        if total != self.total {
            return Err(StorageFailure::SourceChanged);
        }
        Ok(())
    }
}

pub(super) fn decimal(value: &str) -> Result<u64, StorageFailure> {
    if !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(StorageFailure::Protocol);
    }
    value.parse().map_err(|_| StorageFailure::Protocol)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_must_match_both_requested_inclusive_ends_and_object_size() {
        let range = ObjectRange::new(4, 4, 10).unwrap();
        assert_eq!(range.request_header(), "bytes=4-7");
        assert_eq!(range.validate_headers("bytes 4-7/10", "4"), Ok(()));
        assert_eq!(range.validate_headers("Bytes 4-7/10", "4"), Ok(()));
        assert_eq!(
            range.validate_headers("bytes 4-7/12", "4"),
            Err(StorageFailure::SourceChanged)
        );
        for (header, length) in [
            ("bytes 4-7/*", "4"),
            ("bytes 04-07/10", "+4"),
            ("bytes 4-7/10", "8"),
            ("bytes 4-7/7", "4"),
            ("bytes 4-8/10", "4"),
            ("bytes 3-6/10", "4"),
            ("bytes 4-7/10, bytes 0-3/10", "4"),
            ("items 4-7/10", "4"),
            ("bytes +4-7/10", "4"),
            ("bytes 4-7/18446744073709551616", "4"),
        ] {
            assert_eq!(
                range.validate_headers(header, length),
                Err(StorageFailure::Protocol)
            );
        }
        assert!(ObjectRange::new(u64::MAX, 2, u64::MAX).is_err());
        assert!(ObjectRange::new(0, 1, 0).is_err());
        assert!(ObjectRange::new(0, 0, 1).is_err());
    }
}
