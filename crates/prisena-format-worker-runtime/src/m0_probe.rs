use std::sync::OnceLock;

type Record = fn(&'static str, bool);

static RECORD: OnceLock<Record> = OnceLock::new();

pub fn install(record: Record) {
    assert!(
        RECORD.set(record).is_ok(),
        "one Worker measurement recorder"
    );
}

/// An adapter execution boundary in the disposable M0 Worker.
pub(crate) struct Measurement(Option<(Record, &'static str)>);

impl Measurement {
    pub(crate) fn enter(operation: &str) -> Self {
        let label = match operation {
            "parquet.open.v1" => "parquet-open",
            "parquet.preview.v1" => "parquet-preview",
            "parquet.query.v1" => "parquet-query",
            "delta.open.v1" => "delta-open",
            "delta.preview.v1" => "delta-preview",
            "delta.query.v1" => "delta-query",
            _ => return Self(None),
        };
        let recording = RECORD.get().copied().map(|record| (record, label));
        if let Some((record, label)) = recording {
            record(label, true);
        }
        Self(recording)
    }
}

impl Drop for Measurement {
    fn drop(&mut self) {
        if let Some((record, label)) = self.0 {
            record(label, false);
        }
    }
}
