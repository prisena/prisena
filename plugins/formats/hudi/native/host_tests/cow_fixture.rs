//! Hash-checked composed COW source shared by the Host tests and fixture runner.
use std::fs::File;
use std::path::{Path, PathBuf};

use prisena_core::{FormatJobTarget, LocalSourceSelection, PrivateFormatPayload};
use prisena_model::document::{Block, OpenDocumentResultV1, Value};

use crate::host_query_tests::plugin_test_support::{HostedPlugin, claim};

pub(crate) const PHYSICAL: &str = "hudi.physical.v1";

/// Smaller trusted composition of authentic v6 fixture bytes. No external ZIP
/// or environment is needed, and no extra tracked binary copy is introduced.
/// The obsolete physical base is absent; both real completed commits preserve
/// predecessor closure. The actual generated adapter owns capture and rows.
pub(crate) struct HudiFixture {
    pub(crate) root: PathBuf,
    outer: PathBuf,
}
/// The composed table's one selected base file.
pub(super) const HUDI_SELECTED: &str =
    "a079bdb3-731c-4894-b855-abfcd6921007-0_0-203-274_20240418173551906.parquet";
impl HudiFixture {
    pub(crate) fn new() -> Self {
        use sha2::{Digest, Sha256};
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::time::{SystemTime, UNIX_EPOCH};

        static NEXT: AtomicU64 = AtomicU64::new(1);
        let outer = std::env::temp_dir().join(format!(
            "prisena-hudi-conformance-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        std::fs::create_dir(&outer).unwrap();
        let fixture = Self {
            root: outer.join("v6_nonpartitioned"),
            outer,
        };
        std::fs::create_dir_all(fixture.root.join(".hoodie/archived")).unwrap();
        for (relative, bytes, expected) in [
            (
                ".hoodie/hoodie.properties",
                include_bytes!("../../../../../crates/prisena-hudi/checks/cow_selection/testdata/v6_nonpartitioned/.hoodie/hoodie.properties").as_slice(),
                "cb5baae820f2764b914f57e6389004511ebf8c19c1df2a5a3767bec829175faf",
            ),
            (
                ".hoodie/20240418173550988.commit",
                include_bytes!("../../../../../crates/prisena-hudi/checks/commit/testdata/v6_nonpartitioned/.hoodie/20240418173550988.commit").as_slice(),
                "5fc7736b10dd227a2c04c9005f1727cd048c6afd5563a93ca9b8ff20410e206e",
            ),
            (
                ".hoodie/20240418173551906.commit",
                include_bytes!("../../../../../crates/prisena-hudi/checks/commit/testdata/v6_nonpartitioned/.hoodie/20240418173551906.commit").as_slice(),
                "ee5e811d6fb929c6555e36f75ebd69918d352b468a3b1ad83e3182f1bc11b2e5",
            ),
            (
                HUDI_SELECTED,
                include_bytes!("../../../../../crates/prisena-parquet-admission/checks/hudi_v6/testdata/v6_nonpartitioned-1-0.parquet").as_slice(),
                "cc18898bf01dcd707edb8552a7931ddd8809f3b5b99881628f351cb852b9c83e",
            ),
        ] {
            assert_eq!(format!("{:x}", Sha256::digest(bytes)), expected);
            std::fs::write(fixture.root.join(relative), bytes).unwrap();
        }
        fixture
    }
}
impl Drop for HudiFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.outer);
    }
}

/// Open one composed table and claim its Session.
pub(crate) fn hudi_open(
    hosted: &HostedPlugin,
    fixture: &HudiFixture,
    id: &str,
) -> (String, OpenDocumentResultV1) {
    hosted
        .workbench
        .accept_local_source(
            "hudi.open.v1",
            id,
            LocalSourceSelection::TableRoot(&fixture.root),
        )
        .unwrap();
    let job = hosted
        .workbench
        .submit_job(
            "hudi.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: id.into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    let (open, receipt) = claim(hosted, &job, |result| {
        let open: OpenDocumentResultV1 = serde_json::from_slice(&result.private_result).unwrap();
        open.validate().unwrap();
        open
    });
    (receipt.attachment.unwrap().session_handle, open)
}

/// The recipe's footer links, one per selected base file, in its order.
pub(crate) fn hudi_footers(
    open: &OpenDocumentResultV1,
) -> Vec<prisena_model::document::PageDescriptor> {
    let recipe = open
        .document
        .pages
        .iter()
        .find(|page| page.id == "cow-recipe")
        .expect("a frozen recipe lists its selected base files");
    recipe
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::Table { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .filter_map(|row| match row.last() {
            Some(Value::Link {
                target: prisena_model::document::LinkTarget::DeferredPage { page },
                ..
            }) if page.load.function_id == "hudi.physical" => Some((**page).clone()),
            _ => None,
        })
        .collect()
}

/// The rows the composed table's selected base file declares in its footer.
pub(crate) fn hudi_selected_rows(fixture: &HudiFixture) -> u64 {
    hudi_selected_rows_at(&fixture.root)
}

pub(super) fn hudi_selected_rows_at(root: &Path) -> u64 {
    use datafusion::parquet::file::reader::{FileReader, SerializedFileReader};
    let file = File::open(root.join(HUDI_SELECTED)).unwrap();
    u64::try_from(
        SerializedFileReader::new(file)
            .unwrap()
            .metadata()
            .file_metadata()
            .num_rows(),
    )
    .unwrap()
}

pub(crate) fn release(hosted: &HostedPlugin, session: &str) {
    assert!(
        hosted
            .workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
}
