//! Finite borrowed-footer declarations -> the shared footer pages (ADR-0233),
//! every request paid from this source Scope's original P before it is made
//! -> pure sink.
use super::{Request, Role, source::Scope};
use prisena_format_worker_runtime::AdapterFailure;
use prisena_model::document::{
    DocumentPageResultV1, LinkTarget, OperationRef, PageDescriptor, Value,
};
use prisena_parquet_admission::physical::FooterEvidence;
use prisena_parquet_footer_document::{
    self as footer, FooterPage, Model, Navigator, Payer, RequestKind, Section, Subject,
};
use prisena_plugin_sdk::query_funding::PlanningLease;
use serde::Serialize;
use std::{alloc::Layout, io, mem::size_of};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Controls,
    TypedVec,
    Text,
    Format,
    Map,
    Validation,
    Box,
    Schema,
}
impl From<RequestKind> for Kind {
    fn from(kind: RequestKind) -> Self {
        match kind {
            RequestKind::Controls => Self::Controls,
            RequestKind::TypedVec => Self::TypedVec,
            RequestKind::Text => Self::Text,
            RequestKind::Format => Self::Format,
            RequestKind::Map => Self::Map,
            RequestKind::Validation => Self::Validation,
            RequestKind::Box => Self::Box,
            RequestKind::Schema => Self::Schema,
        }
    }
}
fn reserve(
    scope: &Scope,
    kind: Kind,
    bytes: usize,
) -> Result<PlanningLease, crate::row_runtime::ranges::RangeError> {
    #[cfg(feature = "test-support")]
    {
        super::observation::reserve(scope.job(), scope.probe(), kind, bytes, || {
            scope.reserve_model(bytes)
        })
    }
    #[cfg(not(feature = "test-support"))]
    {
        let _ = kind;
        scope.reserve_model(bytes)
    }
}
fn construct<T>(
    scope: &Scope,
    kind: Kind,
    bytes: usize,
    run: impl FnOnce() -> Result<T, AdapterFailure>,
) -> Result<T, AdapterFailure> {
    #[cfg(feature = "test-support")]
    {
        super::observation::constructor(scope.job(), scope.probe(), kind, bytes, run)
    }
    #[cfg(not(feature = "test-support"))]
    {
        let _ = (scope, kind, bytes);
        run()
    }
}
/// The requests one link makes: its request map, that map's validation
/// scratch, id, title, kind, icon, function and the descriptor's Box.
const LINK_REQUESTS: usize = 8;
/// Finite independently paid requests, never byte credit: the builder's own,
/// its links', the page's id and its envelope.
pub(super) const REQUESTS: usize = footer::MAX_REQUESTS + footer::MAX_LINKS * LINK_REQUESTS + 2;
const MAX_OPERATION_BYTES: usize = 256;
const FUNCTION: &str = "iceberg.physical";
const KEYS: [&str; 8] = [
    "occurrence",
    "entry",
    "role",
    "section",
    "offset",
    "rowGroup",
    "column",
    "revision",
];
fn refused() -> AdapterFailure {
    super::refused("footer-model")
}
fn add(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_add(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or_else(refused)
}
fn mul(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_mul(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or_else(refused)
}
// Eight-field serde SerializeStruct: either one BTree leaf (full internal-node
// upper also covers it) or IndexMap Vec capacity8 plus sixteen raw buckets.
fn map_bytes() -> Result<usize, AdapterFailure> {
    let a = Layout::new::<serde_json::Value>()
        .align()
        .max(Layout::new::<String>().align())
        .max(8);
    let entry = add(
        add(size_of::<String>(), size_of::<serde_json::Value>())?,
        add(8, 4 * (a - 1))?,
    )?;
    let tree = add(12 + 12 * size_of::<usize>() + 4 * (a - 1), mul(11, entry)?)?;
    let ordered = add(
        mul(8, entry)?,
        16 * (size_of::<usize>() + 1) + 16 + 2 * (a - 1),
    )?;
    Ok(tree.max(ordered))
}
/// One link's request map with all eight key Strings, its role, section and
/// revision Strings, and five possible arbitrary-precision u32 decimal Strings.
fn map_quote(revision: usize) -> Result<usize, AdapterFailure> {
    let strings = KEYS.iter().map(|key| key.len()).sum::<usize>()
        + "equalityDelete".len()
        + "columnChunk".len()
        + revision
        + 5 * 10;
    add(map_bytes()?, strings)
}
pub(super) fn error_bytes() -> usize {
    // One bounded model/serializer/IO cause. Code/subject remain fixed native
    // identifiers; no source String/Debug error chain is rendered into it.
    size_of::<prisena_model::document::DocumentError>()
        + size_of::<io::Error>()
        + size_of::<Box<str>>()
        + size_of::<[usize; 8]>()
        + 4 * (96 + 128 + 32)
}
/// The largest one request: the builder's, a request map at the 64-character
/// revision, the validator's scratch for one request, or a descriptor.
pub(super) fn largest() -> Result<usize, AdapterFailure> {
    [
        footer::MAX_REQUEST_BYTES,
        map_quote(64)?,
        4 * MAX_OPERATION_BYTES,
        size_of::<PageDescriptor>(),
    ]
    .into_iter()
    .max()
    .ok_or_else(refused)
}
pub(super) fn upper_bytes() -> Result<usize, AdapterFailure> {
    // A hard finite request count × the largest possible ONE request in this
    // closed model is only the P admission ceiling. Each request still
    // reserves its real Layout/length before constructing anything.
    footer::upper_bytes::<PlanningLease>(REQUESTS, largest()?, error_bytes()).ok_or_else(refused)
}
/// The source Scope's nominal token is the sole issuer of each payment; no
/// naked P is borrowed. Every request is bracketed for observation.
pub(super) struct Funding<'a>(pub(super) &'a Scope);
impl Payer for Funding<'_> {
    type Lease = PlanningLease;
    type Error = AdapterFailure;
    fn reserve(&self, kind: RequestKind, bytes: usize) -> Result<PlanningLease, AdapterFailure> {
        reserve(self.0, kind.into(), bytes).map_err(|e| super::failure(&e))
    }
    fn construct<T>(
        &self,
        kind: RequestKind,
        bytes: usize,
        make: impl FnOnce() -> Result<T, AdapterFailure>,
    ) -> Result<T, AdapterFailure> {
        construct(self.0, kind.into(), bytes, make)
    }
    fn checkpoint(&self) -> Result<(), AdapterFailure> {
        self.0
            .reserve_model(0)
            .map(drop)
            .map_err(|e| super::failure(&e))
    }
    fn refused(&self, subject: &'static str) -> AdapterFailure {
        super::refused(subject)
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Load<'a> {
    occurrence: u32,
    entry: u32,
    role: Role,
    section: Section,
    offset: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    row_group: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    column: Option<u32>,
    revision: &'a str,
}
/// The page id names the occurrence, entry, role, section, Row Group, Column
/// Chunk and window, so one window never replaces another.
fn id<P: Payer>(
    model: &mut Model<'_, P>,
    r: &Request,
    page: FooterPage,
) -> Result<String, P::Error> {
    model.format(format_args!(
        "iceberg-held-{}-{}-{}-{}-rg-{}-col-{}-window-{}",
        r.occurrence,
        r.entry,
        r.role.name(),
        page.section().name(),
        page.row_group().unwrap_or(u32::MAX),
        page.column().unwrap_or(u32::MAX),
        page.offset()
    ))
}
/// Page ids and `iceberg.physical` links of one held occurrence/entry/role.
struct Links<'r> {
    request: &'r Request,
}
impl<P: Payer<Error = AdapterFailure>> Navigator<P> for Links<'_> {
    fn page_id(
        &self,
        model: &mut Model<'_, P>,
        page: FooterPage,
    ) -> Result<String, AdapterFailure> {
        id(model, self.request, page)
    }
    fn target(
        &self,
        model: &mut Model<'_, P>,
        page: FooterPage,
        title: &str,
        kind: &str,
        icon: &str,
    ) -> Result<LinkTarget, AdapterFailure> {
        let r = self.request;
        let map = map_quote(r.revision.len())?;
        model.pay(RequestKind::Map, map)?;
        // Actual OperationRef validator serializes this exact private request
        // once. u32 max + 64B revision encode in<=256B (source test below).
        model.validation(4 * MAX_OPERATION_BYTES)?;
        let load = Load {
            occurrence: r.occurrence,
            entry: r.entry,
            role: r.role,
            section: page.section(),
            offset: page.offset(),
            row_group: page.row_group(),
            column: page.column(),
            revision: &r.revision,
        };
        let request = model.construct(RequestKind::Map, map, || {
            serde_json::to_value(load).map_err(|_| refused())
        })?;
        let descriptor = PageDescriptor {
            id: id(model, r, page)?,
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
}
/// `page` of the held member `r` names, every request paid from `model`.
pub(super) fn page<P: Payer<Error = AdapterFailure>>(
    model: &mut Model<'_, P>,
    footer: FooterEvidence<'_>,
    r: &Request,
    page: FooterPage,
    read: [u64; 2],
) -> Result<DocumentPageResultV1, AdapterFailure> {
    let kind = match r.role {
        Role::Data => "Data file",
        Role::PositionDelete => "Position delete file",
        Role::EqualityDelete => "Equality delete file",
    };
    // A held member has no captured path: its manifest occurrence and entry
    // name it.
    let name = model.format(format_args!("{kind} {}.{}", r.occurrence, r.entry))?;
    let subject = Subject {
        name: &name,
        kind,
        read,
    };
    let built = footer::build(model, &Links { request: r }, footer, &subject, page)?;
    model.envelope(built)
}
/// Original Complete Budget::descriptor prepays this one request map (now at
/// most six fields), four number strings, two64B revision strings and the
/// same descriptor shell. No read or P/Task is supplied by the resulting
/// deferred navigation.
pub(super) fn navigation(occurrence: u32, entry: u32, role: Role, revision: [u8; 32]) -> Value {
    let revision = prisena_model::document::hex_of(&revision);
    let load = serde_json::to_value(Load {
        occurrence,
        entry,
        role,
        section: Section::File,
        offset: 0,
        row_group: None,
        column: None,
        revision: &revision,
    })
    .expect("closed primitive footer navigation");
    Value::icon_link(
        "Held physical Parquet footer",
        LinkTarget::DeferredPage {
            page: Box::new(PageDescriptor {
                id: format!(
                    "iceberg-held-{occurrence}-{entry}-{}-file-rg-{}-col-{}-window-0",
                    role.name(),
                    u32::MAX,
                    u32::MAX
                ),
                title: "Held physical Parquet footer".into(),
                icon: Some("dataFile".into()),
                kind: None,
                breadcrumbs: Vec::new(),
                load: OperationRef::with_request(FUNCTION, load),
            }),
        },
        "dataFile",
    )
}
pub(super) fn encoded_size(value: &DocumentPageResultV1) -> Result<usize, AdapterFailure> {
    struct Counter(usize);
    impl io::Write for Counter {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.0 = self
                .0
                .checked_add(b.len())
                .ok_or(io::ErrorKind::FileTooLarge)?;
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut n = Counter(0);
    serde_json::to_writer(&mut n, value).map_err(|_| refused())?;
    Ok(n.0)
}
