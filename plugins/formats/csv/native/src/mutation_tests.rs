//! Seeded mutation tests of the CSV Open: a typed corpus, mutated
//! deterministically, must validate and infer into a document that passes
//! its own checks, or fail with a contract violation. No panic, no hang. A
//! failing seed reproduces exactly.
//!
//! `PRISENA_MUTATION_CASES` sets how many seeds run (default 512).
//! `PRISENA_MUTATION_TRACE` prints each seed before it runs.

use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use prisena_model::{FileStamp, source_revision};

use super::*;

const CASE_BOUND: Duration = Duration::from_secs(20);
const DEFAULT_CASES: u64 = 512;

/// SplitMix64, as the Parquet crate's mutation tests use it.
struct Mutator {
    state: u64,
}

impl Mutator {
    fn new(seed: u64) -> Self {
        Self {
            state: seed ^ 0x3c6e_f372_fe94_f82b,
        }
    }

    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.state;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ (value >> 31)
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound.max(1) as u64) as usize
    }

    fn within(&mut self, range: &Range<usize>) -> usize {
        range.start + self.below(range.end.saturating_sub(range.start))
    }

    /// Text-shaped mutations: the bytes the contract is about (quotes,
    /// delimiters, record endings, a BOM, invalid UTF-8) dropped into a
    /// record, besides bit flips, runs and removed spans.
    fn mutate(&mut self, bytes: &mut Vec<u8>) -> &'static str {
        if bytes.is_empty() {
            bytes.push(b'"');
            return "seeded quote";
        }
        let whole = 0..bytes.len();
        match self.below(7) {
            0 => {
                for _ in 0..=self.below(8) {
                    let at = self.within(&whole);
                    bytes[at] ^= 1 << self.below(8);
                }
                "bit flips"
            }
            1 => {
                const SIGNIFICANT: [&[u8]; 10] = [
                    b"\"",
                    b",",
                    b";",
                    b"\t",
                    b"|",
                    b"\r",
                    b"\n",
                    b"\r\n",
                    b"\xef\xbb\xbf",
                    b"\xff\xfe",
                ];
                for _ in 0..=self.below(4) {
                    let at = self.within(&(0..bytes.len() + 1)).min(bytes.len());
                    let inserted = SIGNIFICANT[self.below(SIGNIFICANT.len())];
                    bytes.splice(at..at, inserted.iter().copied());
                }
                "significant bytes"
            }
            2 => {
                let at = self.within(&whole);
                let end = (at + 1 + self.below(16)).min(bytes.len());
                for byte in &mut bytes[at..end] {
                    *byte = self.next() as u8;
                }
                "random run"
            }
            3 => {
                // A long field: the field-byte bound must hold.
                let at = self.within(&whole);
                let run = vec![b'x'; 1 + self.below(70_000)];
                bytes.splice(at..at, run);
                "long field"
            }
            4 => {
                // Many columns: the header-field bound must hold.
                let at = self.within(&whole);
                let run = b",c".repeat(1 + self.below(5_000));
                bytes.splice(at..at, run);
                "wide record"
            }
            5 => {
                let from = self.within(&whole);
                let length = (1 + self.below(256)).min(bytes.len() - from);
                let span = bytes[from..from + length].to_vec();
                let to = self.within(&(0..bytes.len() + 1)).min(bytes.len());
                bytes.splice(to..to, span);
                "duplicated span"
            }
            _ => {
                let at = self.within(&whole);
                let length = (1 + self.below(64)).min(bytes.len() - at);
                bytes.drain(at..at + length);
                "removed span"
            }
        }
    }
}

/// A corpus of every inferred type, quoting and a multi-line field.
fn corpus() -> Vec<u8> {
    let mut text = String::from("id,name,amount,ratio,flag,day,stamp,note\n");
    for row in 0..400_u32 {
        text.push_str(&format!(
            "{row},name-{row},{},{}.5,{},2026-10-{:02},2026-10-03T12:{:02}:00Z,\"say \"\"hi\"\", {row}\"\n",
            i64::from(row) * 1_000 - 7,
            row % 17,
            if row % 2 == 0 { "true" } else { "false" },
            row % 28 + 1,
            row % 60,
        ));
    }
    text.push_str("400,,,,,,,\"two\nlines\"\n");
    text.into_bytes()
}

/// Validate, infer and assemble the Open's document and Schema page.
fn open_mutant(bytes: Vec<u8>) -> Result<(), AdapterFailure> {
    let budget = CsvOpenBudget::default();
    let ParsedCsv {
        dialect,
        overview,
        columns,
    } = parse_csv(&bytes, None, &budget, &mut || Ok(()))?;
    let schema = inferred_schema(&columns);
    let stamp = FileStamp {
        bytes: bytes.len() as u64,
        modified_nanos: 0,
    };
    let path = PathBuf::from("/mutants/mutant.csv");
    let revision = source_revision(&path, stamp);
    let warnings = open_warnings(&overview, dialect, &columns);
    let document_overview = DocumentOverviewV1 {
        session_id: "session-mutant".into(),
        source_name: "mutant.csv".into(),
        source_path: path.display().to_string(),
        source_revision: revision.clone(),
        file_size: Some(stamp.bytes),
        modified_at: Some("2026-10-03T00:00:00.000Z".into()),
        warnings: warnings.clone(),
        query_columns: query_columns(&schema),
        query_tables: Vec::new(),
        query_catalog: None,
    };
    // The document never reads the source; any open regular file serves.
    let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    let session = CsvSession {
        source_reference: "source-mutant".into(),
        query_revision: query_revision(&revision),
        source_revision: revision,
        source: LocalSource::for_tests(std::fs::File::open(manifest).unwrap(), path),
        dialect,
        rows: overview.row_count,
        columns,
        schema,
    };
    encode_open_document(
        document_overview.clone(),
        open_document(OpenFacts {
            overview: &document_overview,
            session: &session,
            bom: overview.bom,
            record_ending: overview.record_ending,
            warnings: &warnings,
        }),
    )?;
    encode_document_page(schema_page(&session))?;
    Ok(())
}

#[test]
fn open_of_a_mutant_is_a_document_or_a_contract_violation() {
    let cases = std::env::var("PRISENA_MUTATION_CASES")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(DEFAULT_CASES);
    let original = corpus();
    open_mutant(original.clone()).expect("the unmutated corpus opens");
    let (mut opened, mut refused) = (0_u64, 0_u64);
    for seed in 0..cases {
        let mut rng = Mutator::new(seed);
        let mut bytes = original.clone();
        for _ in 0..=rng.below(3) {
            let mutation = rng.mutate(&mut bytes);
            if std::env::var_os("PRISENA_MUTATION_TRACE").is_some() {
                eprintln!("CSV Open: seed {seed} ({mutation})");
            }
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(catch_unwind(AssertUnwindSafe(|| open_mutant(bytes))));
        });
        match receiver.recv_timeout(CASE_BOUND) {
            Ok(Ok(Ok(()))) => opened += 1,
            Ok(Ok(Err(_))) => refused += 1,
            Ok(Err(_)) => panic!("CSV Open panicked on mutant seed {seed}"),
            Err(_) => panic!("CSV Open did not finish within {CASE_BOUND:?} on mutant seed {seed}"),
        }
    }
    assert!(
        opened > 0 && refused > 0,
        "{opened} mutants opened and {refused} were refused"
    );
}
