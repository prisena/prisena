//! One held active Add's physical footer page, built by the shared footer
//! leaf (ADR-0233). Every request is paid from this read's original planning
//! P before it is made; final bytes belong to the distinct LiveRead receiver.
use super::Request;
use prisena_format_worker_runtime::AdapterFailure;
use prisena_model::document::{
    DocumentPageResultV1, LinkTarget, OperationRef, PageDescriptor, Value,
};
use prisena_parquet_admission::physical::FooterEvidence;
use prisena_parquet_footer_document::{
    self as footer, FooterPage, Model, Navigator, Payer, RequestKind, Section, Subject,
};
use prisena_plugin_sdk::query_funding::{PlanningLease, QueryPlanningOwner};
use serde::Serialize;
use std::{alloc::Layout, io, mem::size_of};

/// The requests one link makes: its request map, that map's validation
/// scratch, id, title, kind, icon, function and the descriptor's Box, and a
/// member link's own label and icon.
const LINK_REQUESTS: usize = 10;
/// A page's requests: the builder's own, its links', its id and its envelope.
pub(super) const REQUESTS: usize = footer::MAX_REQUESTS + footer::MAX_LINKS * LINK_REQUESTS + 2;
/// The longest private request, every selector at u32 max and a 128-byte
/// revision; a test holds it.
const MAX_OPERATION_JSON: usize = 256;
const FUNCTION: &str = "delta.physical";
const KEYS: [&str; 6] = [
    "activeFile",
    "section",
    "offset",
    "rowGroup",
    "column",
    "revision",
];
const KIND: &str = "Data file";
const ICON: &str = "tableDataFile";
const NAVIGATION: &str = "Parquet footer";
/// The data file page's way back: the table's page for the Add that declares
/// the file, which the Files listing opens (`delta.files`).
const DECLARATION: &str = "Declared Add";
const FILES_FUNCTION: &str = "delta.files";

pub(super) fn refused(subject: &'static str) -> AdapterFailure {
    AdapterFailure::new("deltaPhysicalFooterRefused", subject)
}

/// One request map: serde's SerializeStruct of at most six fields, either one
/// BTree leaf (the full internal-node upper also covers it) or an IndexMap
/// of six entries and eight raw buckets. Its six key Strings, the section
/// and revision Strings, and the four decimal Strings an arbitrary-precision
/// Number would make are separate.
fn map_bytes(revision: usize) -> usize {
    let a = Layout::new::<serde_json::Value>()
        .align()
        .max(Layout::new::<String>().align())
        .max(8);
    let entry = size_of::<String>() + size_of::<serde_json::Value>() + 8 + 4 * (a - 1);
    let tree = 12 + 12 * size_of::<usize>() + 4 * (a - 1) + 11 * entry;
    let ordered = 6 * entry + 8 * (size_of::<usize>() + 1) + 16 + 2 * (a - 1);
    let keys = KEYS.iter().map(|key| key.len()).sum::<usize>();
    tree.max(ordered) + keys + "columnChunk".len() + revision + 4 * 10
}

/// The first error's storage: one model, JSON or IO classification, its
/// native copy and its message Box. No source text or error chain is kept.
pub(super) fn error_bytes() -> usize {
    size_of::<prisena_model::document::DocumentError>()
        + 4 * (96 + 128 + 32)
        + size_of::<io::Error>()
        + size_of::<Box<str>>()
        + size_of::<[usize; 8]>()
}

/// The largest one request: the builder's, a request map at the longest
/// revision, the validator's scratch or a descriptor.
pub(super) fn largest() -> usize {
    footer::MAX_REQUEST_BYTES
        .max(map_bytes(128))
        .max(4 * MAX_OPERATION_JSON)
        .max(size_of::<PageDescriptor>())
}

/// The page's prior P admission: a ceiling to admit, never credit to spend.
pub(super) fn upper() -> Result<usize, AdapterFailure> {
    footer::upper_bytes::<PlanningLease>(REQUESTS, largest(), error_bytes())
        .ok_or_else(|| refused("arithmetic"))
}

/// This read's original planning P, one request at a time.
pub(super) struct Funding<'a>(pub(super) &'a QueryPlanningOwner);

impl Payer for Funding<'_> {
    type Lease = PlanningLease;
    type Error = AdapterFailure;

    fn reserve(&self, _: RequestKind, bytes: usize) -> Result<PlanningLease, AdapterFailure> {
        self.0
            .reserve(bytes)
            .map_err(|error| super::source_failure(&error))
    }

    fn refused(&self, subject: &'static str) -> AdapterFailure {
        refused(subject)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Load<'a> {
    active_file: u32,
    section: Section,
    offset: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    row_group: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    column: Option<u32>,
    revision: &'a str,
}

/// The page id names the held Add, the section, the Row Group, the Column
/// Chunk and the window, so one window never replaces another.
fn id<P: Payer>(
    model: &mut Model<'_, P>,
    active: u32,
    page: FooterPage,
) -> Result<String, P::Error> {
    model.format(format_args!(
        "delta-held-data-{active}-{}-rg-{}-col-{}-window-{}",
        page.section().name(),
        page.row_group().unwrap_or(u32::MAX),
        page.column().unwrap_or(u32::MAX),
        page.offset()
    ))
}

/// Page ids and `delta.physical` links of one held Add, and the data file
/// page's links to the held Adds before and after it.
pub(super) struct Links<'r> {
    pub(super) request: &'r Request,
    pub(super) members: [Option<u32>; 2],
    /// The held Add's relative path, which titles its File page.
    pub(super) name: &'r str,
}

impl Links<'_> {
    fn member<P: Payer<Error = AdapterFailure>>(
        &self,
        model: &mut Model<'_, P>,
        active: u32,
        page: FooterPage,
        title: &str,
        kind: &str,
        icon: &str,
    ) -> Result<LinkTarget, AdapterFailure> {
        let map = map_bytes(self.request.revision.len());
        model.pay(RequestKind::Map, map)?;
        // The validator serializes this request once.
        model.validation(4 * MAX_OPERATION_JSON)?;
        let load = Load {
            active_file: active,
            section: page.section(),
            offset: page.offset(),
            row_group: page.row_group(),
            column: page.column(),
            revision: &self.request.revision,
        };
        let request = model.construct(RequestKind::Map, map, || {
            serde_json::to_value(load).map_err(|_| refused("request"))
        })?;
        let descriptor = PageDescriptor {
            id: id(model, active, page)?,
            title: model.text(title)?,
            kind: Some(model.text(kind)?),
            icon: Some(model.text(icon)?),
            breadcrumbs: Vec::new(),
            load: OperationRef::with_request(model.text(FUNCTION)?, request),
        };
        Ok(LinkTarget::DeferredPage {
            page: model.boxed(descriptor)?,
        })
    }

    /// The table's page for this file's Add, as the Files listing opens it:
    /// the same id, title and request, so the Workbench keeps one page.
    fn declaration<P: Payer<Error = AdapterFailure>>(
        &self,
        model: &mut Model<'_, P>,
    ) -> Result<LinkTarget, AdapterFailure> {
        let file = self.request.active_file;
        // One field of the six a request map is priced for.
        let map = map_bytes(0);
        model.pay(RequestKind::Map, map)?;
        model.validation(4 * MAX_OPERATION_JSON)?;
        let request = model.construct(RequestKind::Map, map, || {
            Ok(serde_json::json!({ "file": file }))
        })?;
        // Titled as the Files listing titles it (`document::file_title`).
        let title = match crate::document::named(crate::document::file_name(self.name)) {
            Some(name) => model.text(name)?,
            None => model.format(format_args!("File #{file}"))?,
        };
        let descriptor = PageDescriptor {
            id: model.format(format_args!("file-{file}"))?,
            title,
            kind: Some(model.text(KIND)?),
            icon: Some(model.text(ICON)?),
            breadcrumbs: Vec::new(),
            load: OperationRef::with_request(model.text(FILES_FUNCTION)?, request),
        };
        Ok(LinkTarget::DeferredPage {
            page: model.boxed(descriptor)?,
        })
    }
}

impl<P: Payer<Error = AdapterFailure>> Navigator<P> for Links<'_> {
    fn page_id(
        &self,
        model: &mut Model<'_, P>,
        page: FooterPage,
    ) -> Result<String, AdapterFailure> {
        id(model, self.request.active_file, page)
    }

    fn target(
        &self,
        model: &mut Model<'_, P>,
        page: FooterPage,
        title: &str,
        kind: &str,
        icon: &str,
    ) -> Result<LinkTarget, AdapterFailure> {
        self.member(model, self.request.active_file, page, title, kind, icon)
    }

    fn member_links(
        &self,
        model: &mut Model<'_, P>,
        room: usize,
        actions: &mut Vec<Value>,
    ) -> Result<(), AdapterFailure> {
        // Back to the table's own page for this file first (D21).
        if actions.len() < room.min(actions.capacity()) {
            let target = self.declaration(model)?;
            actions.push(Value::icon_link(
                model.text(DECLARATION)?,
                target,
                model.text(ICON)?,
            ));
        }
        for (member, label) in self
            .members
            .into_iter()
            .zip(["Previous held Add", "Next held Add"])
        {
            let Some(active) = member else { continue };
            if actions.len() == room.min(actions.capacity()) {
                break;
            }
            let target = self.member(model, active, FooterPage::File, label, KIND, ICON)?;
            actions.push(Value::icon_link(
                model.text(label)?,
                target,
                model.text(ICON)?,
            ));
        }
        Ok(())
    }
}

/// `page` of the held Add `name`, every request paid from `model`.
#[allow(clippy::too_many_arguments)]
pub(super) fn page<P: Payer<Error = AdapterFailure>>(
    model: &mut Model<'_, P>,
    footer: FooterEvidence<'_>,
    request: &Request,
    page: FooterPage,
    name: &str,
    members: [Option<u32>; 2],
    read: [u64; 2],
) -> Result<DocumentPageResultV1, AdapterFailure> {
    let links = Links {
        request,
        members,
        name,
    };
    let subject = Subject {
        name,
        kind: KIND,
        read,
    };
    let built = footer::build(model, &links, footer, &subject, page)?;
    model.envelope(built)
}

pub(super) struct EncodedLength(pub(super) usize);
impl io::Write for EncodedLength {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .checked_add(bytes.len())
            .ok_or_else(|| io::Error::from(io::ErrorKind::Other))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The page result's encoded length, counted on serde's direct write path
/// without allocating, for the receiver's exact output quote.
pub(super) fn encoded_len(value: &DocumentPageResultV1) -> Result<usize, AdapterFailure> {
    let mut count = EncodedLength(0);
    serde_json::to_writer(&mut count, value).map_err(|_| refused("encode"))?;
    Ok(count.0)
}

/// What [`navigation`] allocates, for the Open model that pays for it: its
/// request map and descriptor, each String at four times its length to cover
/// formatter growth, its validation scratch and the actions Vec's growth.
pub(super) fn navigation_bytes(
    revision: &str,
    actions: &[Value],
    capacity: usize,
) -> Result<usize, AdapterFailure> {
    if revision.len() > 128 {
        return Err(refused("revision"));
    }
    let strings = [
        96,
        NAVIGATION.len(),
        KIND.len(),
        ICON.len(),
        FUNCTION.len(),
        NAVIGATION.len(),
        ICON.len(),
    ];
    let mut bytes =
        map_bytes(revision.len()) + size_of::<PageDescriptor>() + 4 * MAX_OPERATION_JSON;
    for length in strings {
        bytes += 4 * length.max(8);
    }
    if actions.len() == capacity {
        bytes += Layout::array::<Value>(actions.len() + 1)
            .map_err(|_| refused("arithmetic"))?
            .size();
    }
    Ok(bytes)
}

/// The Open landing page's link to a held Add's data file page.
pub(super) fn navigation(active: u32, revision: &str) -> Result<Value, AdapterFailure> {
    let request = serde_json::to_value(Load {
        active_file: active,
        section: Section::File,
        offset: 0,
        row_group: None,
        column: None,
        revision,
    })
    .map_err(|_| refused("request"))?;
    let descriptor = PageDescriptor {
        id: format!(
            "delta-held-data-{active}-file-rg-{}-col-{}-window-0",
            u32::MAX,
            u32::MAX
        ),
        title: NAVIGATION.to_owned(),
        kind: Some(KIND.to_owned()),
        icon: Some(ICON.to_owned()),
        breadcrumbs: Vec::new(),
        load: OperationRef::with_request(FUNCTION, request),
    };
    Ok(Value::icon_link(
        NAVIGATION,
        LinkTarget::DeferredPage {
            page: Box::new(descriptor),
        },
        ICON,
    ))
}

#[cfg(test)]
#[path = "footer_document_tests.rs"]
mod tests;
