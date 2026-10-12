//! Seeded mutation tests of Open, the retained projections, Page detail, a
//! Page's decoded byte windows and Preview. The tracked fixture is mutated deterministically, one mutant per
//! seed. Each mutant must yield a value or a failure: no panic, no hang. A
//! failing seed reproduces exactly.
//!
//! `PRISENA_MUTATION_CASES` sets how many seeds each test runs (default 256).
//! `PRISENA_MUTATION_TRACE` prints each seed before it runs, which names the
//! mutant when one aborts the process instead of failing a test.

use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use super::*;

/// One mutant must finish well within this on a debug build.
const CASE_BOUND: Duration = Duration::from_secs(20);
const DEFAULT_CASES: u64 = 256;

/// The seeds a test runs: `0..PRISENA_MUTATION_CASES`, then `known`, the
/// seeds that once broke a decoder, so they stay covered at any case count.
fn seeds(known: &'static [u64]) -> impl Iterator<Item = u64> {
    let cases = std::env::var("PRISENA_MUTATION_CASES")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(DEFAULT_CASES);
    (0..cases).chain(known.iter().copied())
}

fn trace(test: &str, seed: u64, mutation: &str) {
    if std::env::var_os("PRISENA_MUTATION_TRACE").is_some() {
        eprintln!("{test}: seed {seed} ({mutation})");
    }
}

/// SplitMix64: small and deterministic, so a seed names one mutant.
struct Mutator {
    state: u64,
}

impl Mutator {
    fn new(test: u64, seed: u64) -> Self {
        Self {
            state: seed ^ test.rotate_left(32) ^ 0x6a09_e667_f3bc_c908,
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

    /// Mutate `region` of `bytes` and name the mutation. Lengths and counts
    /// in Thrift and Parquet are varints and little-endian words, so besides
    /// bit flips and random runs the mutator writes boundary words and
    /// zeroes, duplicates and truncates spans.
    fn mutate(&mut self, bytes: &mut Vec<u8>, region: Range<usize>) -> &'static str {
        let region = region.start.min(bytes.len())..region.end.min(bytes.len());
        if region.is_empty() {
            return "empty region";
        }
        match self.below(7) {
            0 => {
                for _ in 0..=self.below(8) {
                    let at = self.within(&region);
                    bytes[at] ^= 1 << self.below(8);
                }
                "bit flips"
            }
            1 => {
                let at = self.within(&region);
                let end = (at + 1 + self.below(16)).min(region.end);
                for byte in &mut bytes[at..end] {
                    *byte = self.next() as u8;
                }
                "random run"
            }
            2 => {
                const WORDS: [u32; 8] = [
                    0,
                    1,
                    0x7f,
                    0xff,
                    0x7fff_ffff,
                    0x8000_0000,
                    0xffff_fff0,
                    u32::MAX,
                ];
                let at = self.within(&region);
                let word = WORDS[self.below(WORDS.len())].to_le_bytes();
                for (offset, byte) in word.into_iter().enumerate() {
                    if let Some(slot) = bytes
                        .get_mut(at + offset)
                        .filter(|_| at + offset < region.end)
                    {
                        *slot = byte;
                    }
                }
                "boundary word"
            }
            3 => {
                // A maximal varint continuation run claims a huge length.
                let at = self.within(&region);
                let end = (at + 1 + self.below(10)).min(region.end);
                bytes[at..end].fill(0xff);
                "varint run"
            }
            4 => {
                let at = self.within(&region);
                let end = (at + 1 + self.below(64)).min(region.end);
                bytes[at..end].fill(0);
                "zeroed run"
            }
            5 => {
                let from = self.within(&region);
                let to = self.within(&region);
                let length = (1 + self.below(32))
                    .min(region.end - from)
                    .min(region.end - to);
                bytes.copy_within(from..from + length, to);
                "duplicated span"
            }
            _ => {
                let at = self.within(&region);
                let length = (1 + self.below(32)).min(region.end - at);
                bytes.drain(at..at + length);
                "removed span"
            }
        }
    }
}

/// Run `work` on its own thread within [`CASE_BOUND`], failing with the seed
/// when it panics or does not finish.
fn bounded<T: Send + 'static>(
    test: &str,
    seed: u64,
    work: impl FnOnce() -> T + Send + 'static,
) -> T {
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new()
        .name(format!("{test}-{seed}"))
        .spawn(move || {
            let _ = sender.send(catch_unwind(AssertUnwindSafe(work)));
        })
        .expect("a mutant runs on its own thread");
    match receiver.recv_timeout(CASE_BOUND) {
        Ok(Ok(value)) => value,
        Ok(Err(_)) => panic!("{test} panicked on mutant seed {seed}"),
        Err(_) => panic!("{test} did not finish within {CASE_BOUND:?} on mutant seed {seed}"),
    }
}

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet")
}

fn fixture() -> (Vec<u8>, ParquetSubject) {
    let bytes = std::fs::read(fixture_path()).expect("the tracked fixture reads");
    let (subject, _) =
        inspect_parquet_file_with_policy(&fixture_path(), 0, &ParquetOpenBudget::default())
            .expect("the tracked fixture opens");
    (bytes, subject)
}

/// Every retained physical Page of a subject.
fn pages(subject: &ParquetSubject) -> Vec<ParquetPage> {
    let counts = subject.structure.column_chunks.iter().map(Vec::len);
    counts
        .enumerate()
        .flat_map(|(row_group, columns)| (0..columns).map(move |column| (row_group, column)))
        .flat_map(|(row_group, column)| {
            get_parquet_pages(subject, row_group, column, 0, usize::MAX)
                .map(|page| page.items)
                .unwrap_or_default()
        })
        .collect()
}

/// The byte span of a page, its header included.
fn page_span(page: &ParquetPage) -> Range<usize> {
    let start = page.offset as usize;
    start..start + (page.header_bytes + page.compressed_bytes) as usize
}

/// The footer, its length word and magic included.
fn footer_span(bytes: &[u8]) -> Range<usize> {
    let length = bytes
        .len()
        .checked_sub(8)
        .map(|at| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize)
        .unwrap_or(0);
    bytes.len().saturating_sub(length + 8)..bytes.len()
}

/// Where a mutant of the whole file changes it: mostly the footer, which
/// Open decodes first, then a Page header, which it decodes for the Page
/// inventory, and now and then anywhere.
fn open_region(rng: &mut Mutator, bytes: &[u8], pages: &[ParquetPage]) -> Range<usize> {
    match rng.below(10) {
        0..=4 => footer_span(bytes),
        5..=7 => {
            let page = &pages[rng.below(pages.len())];
            let start = page.offset as usize;
            start..start + page.header_bytes as usize
        }
        _ => 0..bytes.len(),
    }
}

/// An in-memory source of one mutant.
struct MemoryReader(Bytes);

impl ParquetRandomAccess for MemoryReader {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }

    fn read_range(&self, range: Range<u64>) -> ParquetRangeFuture<'_> {
        Box::pin(async move {
            let start = usize::try_from(range.start).map_err(|_| "unaddressable".to_owned())?;
            let end = usize::try_from(range.end).map_err(|_| "unaddressable".to_owned())?;
            self.0
                .get(start..end)
                .map(Bytes::copy_from_slice)
                .ok_or_else(|| "range is outside the mutant".to_owned())
        })
    }
}

/// Everything a Session serves from retained memory, on a mutant's subject.
fn project_retained(subject: &ParquetSubject) {
    let _ = get_row_groups(subject, 0, usize::MAX);
    for row_group in 0..subject.structure.row_groups.len() {
        let _ = get_column_chunks(subject, row_group, 0, usize::MAX);
    }
    let _ = pages(subject);
    let _ = leaf_column_storage(subject);
    for table in &metadata_tables::METADATA_TABLES {
        let _ = (table.batch)(subject);
    }
    let request = serde_json::from_value(serde_json::json!({"subject": {"kind": "target"}}))
        .expect("a target Quick Look request decodes");
    let _ = quick_look::quick_look_account(subject, &request);
}

#[derive(Default)]
struct Outcomes {
    opened: u64,
    refused: u64,
}

impl Outcomes {
    fn record<T, E>(&mut self, outcome: &Result<T, E>) {
        if outcome.is_ok() {
            self.opened += 1;
        } else {
            self.refused += 1;
        }
    }

    /// The mutations reached both outcomes: some mutants were refused and
    /// some still opened, so the run exercised the decoders past their first
    /// check.
    fn assert_mixed(&self, test: &str) {
        assert!(
            self.refused > 0 && self.opened > 0,
            "{test}: {} mutants opened and {} were refused",
            self.opened,
            self.refused
        );
    }
}

#[test]
fn local_open_of_a_mutant_is_a_subject_or_a_failure() {
    let (original, subject) = fixture();
    let pages = pages(&subject);
    let scratch = std::env::temp_dir().join(format!(
        "prisena-parquet-mutant-{}.parquet",
        std::process::id()
    ));
    let mut outcomes = Outcomes::default();
    // 2001: an embedded Arrow schema naming an unknown type (arrow-ipc).
    for seed in seeds(&[2001]) {
        let mut rng = Mutator::new(1, seed);
        let mut bytes = original.clone();
        let region = open_region(&mut rng, &bytes, &pages);
        let mutation = rng.mutate(&mut bytes, region);
        trace("local Open", seed, mutation);
        std::fs::write(&scratch, &bytes).expect("the mutant writes");
        let path = scratch.clone();
        let opened = bounded("local Open", seed, move || {
            let opened = inspect_parquet_file_with_policy(&path, 0, &ParquetOpenBudget::default());
            if let Ok((subject, _)) = &opened {
                project_retained(subject);
            }
            opened.map(|_| ())
        });
        outcomes.record(&opened);
    }
    let _ = std::fs::remove_file(&scratch);
    outcomes.assert_mixed("local Open");
}

#[test]
fn random_access_open_of_a_mutant_is_a_subject_or_a_failure() {
    let (original, subject) = fixture();
    let pages = pages(&subject);
    let mut outcomes = Outcomes::default();
    for seed in seeds(&[]) {
        let mut rng = Mutator::new(2, seed);
        let mut bytes = original.clone();
        let region = open_region(&mut rng, &bytes, &pages);
        let mutation = rng.mutate(&mut bytes, region);
        trace("random-access Open", seed, mutation);
        let reader = MemoryReader(bytes.into());
        let opened = bounded("random-access Open", seed, move || {
            let opened = futures::executor::block_on(inspect_parquet_file_from_random_access(
                &reader,
                RemoteParquetOverviewProvenance {
                    source_name: "mutant.parquet".to_owned(),
                    source_path: "s3://mutants/mutant.parquet".to_owned(),
                    source_revision: "mutant".to_owned(),
                    modified_at: "2026-10-03T00:00:00.000Z".to_owned(),
                },
                0,
                &ParquetOpenBudget::default(),
            ));
            if let Ok((subject, _)) = &opened {
                project_retained(subject);
            }
            opened.map(|_| ())
        });
        outcomes.record(&opened);
    }
    outcomes.assert_mixed("random-access Open");
}

#[test]
fn page_detail_of_a_mutated_page_is_a_detail_or_a_failure() {
    let (original, subject) = fixture();
    let pages = pages(&subject);
    let mut outcomes = Outcomes::default();
    // 704: an RLE run wider than its value type (parquet).
    for seed in seeds(&[704]) {
        let mut rng = Mutator::new(3, seed);
        let page = pages[rng.below(pages.len())].clone();
        let span = page_span(&page);
        // The header half the time, otherwise anywhere in the stored page.
        let region = if rng.below(2) == 0 {
            span.start..span.start + page.header_bytes as usize
        } else {
            span
        };
        let mut bytes = original.clone();
        let mutation = rng.mutate(&mut bytes, region);
        trace("Page detail", seed, mutation);
        let reader: Arc<dyn ParquetRandomAccess> = Arc::new(MemoryReader(bytes.into()));
        let subject = subject.clone();
        let detail = bounded("Page detail", seed, move || {
            futures::executor::block_on(inspect_parquet_page_detail_from_random_access(
                &subject,
                reader,
                page.row_group,
                page.column,
                page.ordinal,
            ))
            .map(|_| ())
        });
        outcomes.record(&detail);
    }
    outcomes.assert_mixed("Page detail");
}

#[test]
fn a_decoded_window_of_a_mutated_page_is_bytes_or_a_failure() {
    let (original, subject) = fixture();
    let pages = pages(&subject);
    let mut outcomes = Outcomes::default();
    for seed in seeds(&[]) {
        let mut rng = Mutator::new(5, seed);
        let page = pages[rng.below(pages.len())].clone();
        let mut bytes = original.clone();
        let mutation = rng.mutate(&mut bytes, page_span(&page));
        trace("Page bytes", seed, mutation);
        let reader: Arc<dyn ParquetRandomAccess> = Arc::new(MemoryReader(bytes.into()));
        let subject = subject.clone();
        let window = bounded("Page bytes", seed, move || {
            futures::executor::block_on(read_parquet_page_window_from_random_access(
                &subject,
                reader,
                page.row_group,
                page.column,
                page.ordinal,
                ParquetPageByteView::Decoded,
                0,
            ))
            .map(|_| ())
        });
        outcomes.record(&window);
    }
    outcomes.assert_mixed("Page bytes");
}

#[test]
fn preview_of_a_mutated_page_is_rows_or_a_failure() {
    let (original, subject) = fixture();
    let pages = pages(&subject);
    let mut outcomes = Outcomes::default();
    // 238: a dictionary index bit width wider than its type (parquet).
    for seed in seeds(&[238]) {
        let mut rng = Mutator::new(4, seed);
        let page = pages[rng.below(pages.len())].clone();
        let mut bytes = original.clone();
        let mutation = rng.mutate(&mut bytes, page_span(&page));
        trace("Preview", seed, mutation);
        let scope = if rng.below(2) == 0 {
            ParquetPreviewScope::Page {
                row_group: page.row_group,
                column: page.column,
                page: page.ordinal,
            }
        } else {
            ParquetPreviewScope::RowGroup {
                row_group: page.row_group,
            }
        };
        let reader: Arc<dyn ParquetRandomAccess> = Arc::new(MemoryReader(bytes.into()));
        let subject = subject.clone();
        let preview = bounded("Preview", seed, move || {
            futures::executor::block_on(preview_parquet_data_from_random_access(
                &subject, reader, scope, 0, 50,
            ))
            .map(|_| ())
        });
        outcomes.record(&preview);
    }
    outcomes.assert_mixed("Preview");
}

/// The same seed always names the same mutant.
#[test]
fn a_seed_names_one_mutant() {
    let (original, subject) = fixture();
    let pages = pages(&subject);
    let mutant = |seed| {
        let mut rng = Mutator::new(1, seed);
        let mut bytes = original.clone();
        let region = open_region(&mut rng, &bytes, &pages);
        rng.mutate(&mut bytes, region);
        bytes
    };
    assert_eq!(mutant(7), mutant(7));
    assert_ne!(mutant(7), mutant(8));
    assert_ne!(mutant(7), original);
}
