//! Compiled inside the unchanged leaf source by leaf_fixture.rs, not a mock
//! replacement for its parser, materializer, pages or server cursor.
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::leaf_pages::{LeafListing, Listing};
use crate::listing::{DirectoryState, PaidArc, TraversalCounts, listing_preflight, materialize};
use crate::proto::Builder;
use crate::{
    Claim, ConnectionAllowance, Failure, Funding, ResourceKind, ScopeId, Spending,
    TraversalEntryCeilings,
};
use prisena_hdfs_contract::HdfsMountedRootV1;

#[derive(Default)]
struct Live {
    directories: usize,
    listings: usize,
    cursors: usize,
}
struct Payment {
    live: Arc<Mutex<Live>>,
    kind: ResourceKind,
}
impl Drop for Payment {
    fn drop(&mut self) {
        let mut live = self.live.lock().unwrap();
        match self.kind {
            ResourceKind::Directory => live.directories -= 1,
            ResourceKind::Listing => live.listings -= 1,
            ResourceKind::Cursor => live.cursors -= 1,
            _ => unreachable!(),
        }
    }
}
#[derive(Default)]
struct Account {
    live: Arc<Mutex<Live>>,
    refuse_cursor: bool,
}
impl Funding for Account {
    type Permit = Payment;
    fn reserve_connection(&self, _: Claim, _: ConnectionAllowance) -> crate::Result<Payment> {
        panic!("synthetic listing must not construct a transport");
    }
    fn reserve(&self, claim: Claim) -> crate::Result<Payment> {
        if self.refuse_cursor && claim.kind == ResourceKind::Cursor {
            return Err(Failure::Funding);
        }
        let mut live = self.live.lock().unwrap();
        match claim.kind {
            ResourceKind::Directory => live.directories += 1,
            ResourceKind::Listing => live.listings += 1,
            ResourceKind::Cursor => live.cursors += 1,
            _ => unreachable!(),
        }
        Ok(Payment {
            live: Arc::clone(&self.live),
            kind: claim.kind,
        })
    }
    fn record(&self, _: Spending) {}
}

fn status(name: &str, locations: bool) -> Vec<u8> {
    let mut permission = Builder::new();
    permission.uint(1, 0o644).unwrap();
    let mut status = Builder::new();
    status.uint(1, 2).unwrap();
    status.text(2, name).unwrap();
    status.uint(3, 0).unwrap();
    status.bytes(4, &permission.finish()).unwrap();
    status.text(5, "h").unwrap();
    status.text(6, "g").unwrap();
    status.uint(7, 0).unwrap();
    status.uint(8, 0).unwrap();
    if locations {
        status.bytes(12, &[]).unwrap();
    }
    status.finish()
}

fn response(names: &[String], remaining: u64, locations: bool) -> Vec<u8> {
    let mut listing = Builder::new();
    for name in names {
        listing.bytes(1, &status(name, locations)).unwrap();
    }
    listing.uint(2, remaining).unwrap();
    let mut response = Builder::new();
    response.bytes(1, &listing.finish()).unwrap();
    response.finish()
}

fn batch(names: &[String], remaining: u64, account: &Account) -> crate::ListingBatch<Payment> {
    let root = HdfsMountedRootV1::new("/warehouse").unwrap();
    let path = root.absolute_path().clone();
    let raw = response(names, remaining, false);
    let proof = listing_preflight(&raw, &path, b"", || Ok(())).unwrap();
    let counts = TraversalCounts {
        inspected: proof.count as u32,
        visible: proof.count as u32,
        batches: 1,
    };
    let listing_payment = account
        .reserve(Claim::bytes(ResourceKind::Listing, proof.retained_quote))
        .unwrap();
    let directory = PaidArc::new(DirectoryState {
        scope: ScopeId {
            root_generation: 1,
            authorization_nonce: [7; 16],
        },
        root,
        path,
        file_id: Some(10),
        modified: 0,
        origin_client: [9; 16],
        original_deadline: Instant::now() + Duration::from_secs(15),
        entry_ceilings: TraversalEntryCeilings {
            max_inspected_entries: 10_000,
            max_directory_entries: 5_000,
        },
        _payment: account
            .reserve(Claim::bytes(ResourceKind::Directory, 16 * 1024))
            .unwrap(),
    });
    materialize(&raw, directory, proof, counts, listing_payment, || Ok(())).unwrap()
}

#[test]
fn paid_pages_and_one_use_cursor() {
    let names: Vec<_> = (0..2000)
        .map(|i| format!("中{i:04}"))
        .chain((0..2096).map(|i| format!("a{i:04}")))
        .collect();
    let account = Account::default();
    let mut pages = LeafListing::from_batch(batch(&names, 1, &account), &account).unwrap();
    assert_eq!(pages.total_entries(), 4096);
    let mut actual = Vec::new();
    let mut sizes = Vec::new();
    loop {
        sizes.push(pages.entries().len());
        actual.extend(pages.entries().iter().map(|entry| entry.name.clone()));
        assert_eq!(account.live.lock().unwrap().listings, 1);
        if !pages.next_page() {
            break;
        }
    }
    assert_eq!(actual, names);
    assert_eq!(sizes, [500, 500, 500, 500, 500, 500, 500, 500, 96]);
    let cursor = pages.take_server_cursor().unwrap();
    assert!(pages.take_server_cursor().is_none());
    assert_eq!(&cursor.marker[..cursor.marker_len], b"a2095");
    drop(pages);
    assert_eq!(account.live.lock().unwrap().listings, 0);
    assert_eq!(account.live.lock().unwrap().directories, 1);
    assert_eq!(account.live.lock().unwrap().cursors, 1);
    drop(cursor);
    assert_eq!(account.live.lock().unwrap().directories, 0);
    assert_eq!(account.live.lock().unwrap().cursors, 0);
}

#[test]
fn cursor_funding_failure_releases_the_entire_leaf_batch() {
    let account = Account {
        refuse_cursor: true,
        ..Account::default()
    };
    let names: Vec<_> = (0..501).map(|i| format!("a{i:04}")).collect();
    assert_eq!(
        LeafListing::from_batch(batch(&names, 0, &account), &account).err(),
        Some(Failure::Funding)
    );
    let live = account.live.lock().unwrap();
    assert_eq!((live.directories, live.listings, live.cursors), (0, 0, 0));
}

#[test]
fn actual_leaf_refuses_location_fields_and_distinguishes_existing_kind_check() {
    let root = HdfsMountedRootV1::new("/warehouse").unwrap();
    assert_eq!(
        listing_preflight(
            &response(&["a".into()], 0, true),
            root.absolute_path(),
            b"",
            || Ok(())
        )
        .err(),
        Some(Failure::Protocol)
    );
    assert_eq!(
        listing_preflight(
            &response(&[String::new()], 0, false),
            root.absolute_path(),
            b"",
            || Ok(())
        )
        .err(),
        Some(Failure::UnsupportedPath)
    );
    let mut direct = Builder::new();
    direct.bytes(1, &status("", false)).unwrap();
    assert_eq!(
        crate::listing::directory_status(&direct.finish()),
        Err(Failure::NotDirectory)
    );
}
