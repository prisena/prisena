//! Named current-callback invoices for retained Parquet presentation.
//! No Source/Job/Task/Reader account is made or historical Open is charged.
use prisena_format_worker_runtime::{
    AdapterPayload, PayloadMemoryError, RetainedProjectionContext, RetainedProjectionPermit,
};
use prisena_model::document::{
    Breadcrumb, DOCUMENT_OUTLINE_SCHEMA_V1, DocumentOutlineResultV1, MAX_TEXT_BYTES, OutlineNode,
};
use prisena_parquet::{RowGroup, capture_funding::FundedParquetSubject};
use serde_json::Value as Json;
use std::alloc::Layout;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Failure {
    Memory(PayloadMemoryError),
    Arithmetic,
    Allocation,
    Capacity,
    Invariant,
    MissingEvidence,
    Model,
    Encoding,
}
type Result<T> = std::result::Result<T, Failure>;
fn add(a: usize, b: usize) -> Result<usize> {
    a.checked_add(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(Failure::Arithmetic)
}
fn mul(a: usize, b: usize) -> Result<usize> {
    a.checked_mul(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(Failure::Arithmetic)
}
fn align(n: usize, a: usize) -> Result<usize> {
    Ok(add(n, a - 1)? & !(a - 1))
}
fn digits(mut n: usize) -> usize {
    let mut count = 1;
    while n >= 10 {
        n /= 10;
        count += 1;
    }
    count
}
fn array<T>(n: usize) -> Result<Layout> {
    Layout::array::<T>(n).map_err(|_| Failure::Arithmetic)
}
fn tree<K, V>() -> Result<Layout> {
    let a = std::mem::align_of::<K>()
        .max(std::mem::align_of::<V>())
        .max(8);
    // Selected Rust1.98.1 internal BTree node: parent/index/len,11 key/value
    // slots,12 edges and four repr(Rust) alignment gaps, dominating leaves.
    let bytes = align(
        add(
            add(
                12,
                mul(11, add(std::mem::size_of::<K>(), std::mem::size_of::<V>())?)?,
            )?,
            add(mul(12, std::mem::size_of::<usize>())?, mul(4, a - 1)?)?,
        )?,
        a,
    )?;
    Layout::from_size_align(bytes, a).map_err(|_| Failure::Arithmetic)
}
fn json_map(fields: usize) -> Result<Layout> {
    if fields > 5 {
        return Err(Failure::Invariant);
    }
    let tree = tree::<String, Json>()?;
    // json! starts an empty map. preserve_order may grow3->7 on field4;
    // retain BOTH old/new entry and index/control allocations before insertion.
    let (entries, buckets, tables) = if fields > 3 {
        (10, 12, 2)
    } else if fields > 0 {
        (3, 4, 1)
    } else {
        (0, 0, 0)
    };
    let index = add(
        mul(entries, add(std::mem::size_of::<Json>(), 32)?)?,
        add(
            mul(buckets, std::mem::size_of::<usize>())?,
            mul(tables, 32)?,
        )?,
    )?;
    Layout::from_size_align(tree.size().max(index), tree.align()).map_err(|_| Failure::Arithmetic)
}
struct Invoice<'a> {
    memory: &'a RetainedProjectionContext,
    leases: Vec<RetainedProjectionPermit>,
    backing: Option<RetainedProjectionPermit>,
}
impl<'a> Invoice<'a> {
    fn new(memory: &'a RetainedProjectionContext) -> Result<Self> {
        memory.checkpoint().map_err(Failure::Memory)?;
        Ok(Self {
            memory,
            leases: Vec::new(),
            backing: None,
        })
    }
    fn pay(&mut self, layout: Layout) -> Result<()> {
        self.pay_request(layout, 0)
    }
    // This actual final native encoded backing is NEW IPC on this CURRENT,
    // independent from its earlier capture/model/data and from transport copies.
    fn pay_encoded(&mut self, layout: Layout) -> Result<()> {
        self.pay_request(layout, layout.size())
    }
    fn pay_request(&mut self, layout: Layout, ipc: usize) -> Result<()> {
        if layout.size() == 0 {
            return Ok(());
        }
        if self.leases.len() == self.leases.capacity() {
            let capacity = mul(self.leases.capacity().max(4), 2)?;
            let backing = self
                .memory
                .reserve(array::<RetainedProjectionPermit>(capacity)?.size() as u64)
                .map_err(Failure::Memory)?;
            self.leases
                .try_reserve_exact(capacity - self.leases.len())
                .map_err(|_| Failure::Allocation)?;
            // Old Vec backing has physically retired after its reallocation;
            // keep its actual old bill until that constructor returns.
            drop(self.backing.replace(backing));
        }
        self.memory.checkpoint().map_err(Failure::Memory)?;
        let permit = if ipc == 0 {
            self.memory.reserve(layout.size() as u64)
        } else {
            self.memory.reserve_native_layout(layout, ipc as u64)
        }
        .map_err(Failure::Memory)?;
        self.leases.push(permit);
        Ok(())
    }
}
trait NamedOutlineInvoice {
    fn pay(&mut self, layout: Layout) -> Result<()>;
    fn checkpoint(&self) -> Result<()> {
        Ok(())
    }
    fn text(&mut self, n: usize) -> Result<()> {
        self.pay(array::<u8>(n)?)
    }
    fn request(&mut self, keys: &[&str], numbers: &[usize]) -> Result<()> {
        self.pay(json_map(keys.len())?)?;
        // Each key is one `to_owned`, and each selected arbitrary-precision
        // Number owns exactly its itoa decimal byte slice. No text-format API.
        for key in keys {
            self.text(key.len())?;
        }
        for number in numbers {
            self.text(digits(*number))?;
        }
        Ok(())
    }
    fn row_integer_format(&mut self, literal: &str, number: usize) -> Result<()> {
        // Rust1.98.1 alloc::fmt::format_inner + Arguments::estimated_capacity:
        // these two named nonempty-prefix/single-usize formats initially ask
        // exactly twice the literal length. Display usize emits one decimal
        // slice. RawVec's only possible growth is max(2*old, total, 8).
        let initial = mul(literal.len(), 2)?;
        self.text(initial)?;
        let total = add(literal.len(), digits(number))?;
        if total > initial {
            self.text(mul(initial, 2)?.max(total).max(8))?;
        }
        Ok(())
    }
}
// These helpers enumerate only String constructors used by the three named
// retained Outline builders. No allocator observation or request-provided
// callback participates in admission.
struct StringRequests {
    len: usize,
    capacity: usize,
}
impl StringRequests {
    fn new(invoice: &mut impl NamedOutlineInvoice, initial: usize) -> Result<Self> {
        invoice.text(initial)?;
        Ok(Self {
            len: 0,
            capacity: initial,
        })
    }
    fn push(&mut self, invoice: &mut impl NamedOutlineInvoice, bytes: usize) -> Result<()> {
        let required = add(self.len, bytes)?;
        if required > self.capacity {
            self.capacity = mul(self.capacity, 2)?.max(required).max(8);
            invoice.text(self.capacity)?;
        }
        self.len = required;
        Ok(())
    }
}
fn named_format(
    invoice: &mut impl NamedOutlineInvoice,
    literals: usize,
    starts_with_argument: bool,
    fragments: &[usize],
) -> Result<()> {
    let initial = if starts_with_argument && literals < 16 {
        0
    } else {
        mul(literals, 2)?
    };
    let mut output = StringRequests::new(invoice, initial)?;
    for bytes in fragments {
        output.push(invoice, *bytes)?;
    }
    Ok(())
}
fn label_constructor(
    invoice: &mut impl NamedOutlineInvoice,
    chars: impl Iterator<Item = char>,
    lower_bound: usize,
) -> Result<()> {
    // String::from_iter<char> -> Extend<char> first reserves this exact source
    // iterator lower bound with RawVec::grow_amortized, then pushes each char.
    let mut clean = StringRequests::new(
        invoice,
        if lower_bound > 0 {
            lower_bound.max(8)
        } else {
            0
        },
    )?;
    let mut prefix = 0usize;
    for (index, c) in chars.enumerate() {
        if index.is_multiple_of(1024) {
            invoice.checkpoint()?;
        }
        let converted = if c.is_control() { '\u{FFFD}' } else { c };
        let width = converted.len_utf8();
        clean.push(invoice, width)?;
        if add(prefix, width)? <= prisena_model::document::MAX_LABEL_BYTES - '…'.len_utf8()
            && prefix + width == clean.len
        {
            prefix += width;
        }
    }
    if clean.len == 0 {
        invoice.text("—".len())?;
    } else if clean.len <= prisena_model::document::MAX_LABEL_BYTES {
        invoice.text(clean.len)?; // bounded_utf8's actual to_owned
    } else {
        // bounded_utf8: format!("{}…", prefix), starts with placeholder.
        named_format(invoice, '…'.len_utf8(), true, &[prefix, '…'.len_utf8()])?;
    }
    Ok(())
}
fn path_label(invoice: &mut impl NamedOutlineInvoice, path: &str) -> Result<()> {
    label_constructor(invoice, path.chars(), path.chars().size_hint().0)
}
fn decimal(value: usize, out: &mut [u8; 20]) -> &str {
    let mut n = value;
    let mut start = out.len();
    loop {
        start -= 1;
        out[start] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    // Every byte above is an ASCII decimal digit.
    std::str::from_utf8(&out[start..]).expect("decimal digits are UTF-8")
}
fn chunk_outline_label(
    invoice: &mut impl NamedOutlineInvoice,
    ordinal: usize,
    path: &str,
) -> Result<()> {
    let width = digits(ordinal);
    named_format(invoice, 2, false, &[1, width, 1, path.len()])?;
    let mut bytes = [0; 20];
    let number = decimal(ordinal, &mut bytes);
    let chars = "#"
        .chars()
        .chain(number.chars())
        .chain(" ".chars())
        .chain(path.chars());
    // The REAL intermediate formatted String is iterated as str::Chars by
    // label_of, so its lower hint is ceil(total original UTF-8 byte length/4).
    let original = add(add(width, 2)?, path.len())?;
    label_constructor(invoice, chars, add(original, 3)? / 4)
}
fn chunk_id(invoice: &mut impl NamedOutlineInvoice, row: usize, column: usize) -> Result<()> {
    named_format(
        invoice,
        "column-chunk:".len() + 1,
        false,
        &["column-chunk:".len(), digits(row), 1, digits(column)],
    )
}
fn page_id(
    invoice: &mut impl NamedOutlineInvoice,
    row: usize,
    column: usize,
    page: usize,
) -> Result<()> {
    named_format(
        invoice,
        "page:".len() + 2,
        false,
        &[
            "page:".len(),
            digits(row),
            1,
            digits(column),
            1,
            digits(page),
        ],
    )
}
fn row_crumbs(invoice: &mut impl NamedOutlineInvoice, row: usize) -> Result<()> {
    invoice.pay(array::<Breadcrumb>(2)?)?;
    invoice.text("Row Groups".len())?;
    invoice.row_integer_format("Row Group #", row)?;
    invoice.text("rowGroup".len())?;
    invoice.text("rowGroup".len())
}
fn chunk_crumbs(invoice: &mut impl NamedOutlineInvoice, row: usize, path: &str) -> Result<()> {
    row_crumbs(invoice, row)?;
    path_label(invoice, path)?;
    invoice.text("columnChunk".len())?;
    invoice.pay(array::<Breadcrumb>(4)?) // Vec push grows old2 -> new4
}
fn column_outline_constructors(
    invoice: &mut impl NamedOutlineInvoice,
    row: usize,
    chunks: &[prisena_parquet::ColumnChunk],
    next: Option<(usize, usize)>,
) -> Result<()> {
    invoice.pay(array::<OutlineNode>(chunks.len())?)?;
    for chunk in chunks {
        chunk_id(invoice, row, chunk.ordinal)?;
        chunk_outline_label(invoice, chunk.ordinal, &chunk.path)?;
        invoice.text("columnChunk".len())?;
        // Named column_chunk_descriptor, including full breadcrumb growth.
        chunk_id(invoice, row, chunk.ordinal)?;
        path_label(invoice, &chunk.path)?;
        invoice.text("columnChunk".len())?;
        chunk_crumbs(invoice, row, &chunk.path)?;
        invoice.text("Column chunk".len())?;
        invoice.text("parquet.pages".len())?;
        invoice.request(
            &["rowGroup", "column", "offset", "limit"],
            &[row, chunk.ordinal, 0, super::WINDOW_ROWS],
        )?;
        invoice.text("parquet.pages".len())?;
        invoice.request(
            &["rowGroup", "column", "offset", "limit", "outline"],
            &[row, chunk.ordinal, 0, super::WINDOW_ROWS],
        )?;
    }
    if let Some((offset, limit)) = next {
        invoice.text("parquet.column-chunks".len())?;
        invoice.request(
            &["rowGroup", "offset", "limit", "outline"],
            &[row, offset, limit.max(1)],
        )?;
    }
    invoice.text(DOCUMENT_OUTLINE_SCHEMA_V1.len())
}
fn page_title(invoice: &mut impl NamedOutlineInvoice, ordinal: usize) -> Result<()> {
    invoice.row_integer_format("Page #", ordinal)
}
fn page_label(
    invoice: &mut impl NamedOutlineInvoice,
    ordinal: usize,
    kind: prisena_parquet::ParquetPageKind,
) -> Result<()> {
    page_title(invoice, ordinal)?; // actual ephemeral title String
    named_format(
        invoice,
        " · ".len(),
        true,
        &[
            add("Page #".len(), digits(ordinal))?,
            " · ".len(),
            super::page_kind(kind).len(),
        ],
    )
}
fn page_outline_constructors(
    invoice: &mut impl NamedOutlineInvoice,
    chunk: &prisena_parquet::ColumnChunk,
    pages: &[prisena_parquet::ParquetPage],
    next: Option<(usize, usize)>,
) -> Result<()> {
    invoice.pay(array::<OutlineNode>(pages.len())?)?;
    for page in pages {
        page_id(invoice, chunk.row_group, chunk.ordinal, page.ordinal)?;
        page_label(invoice, page.ordinal, page.kind)?;
        invoice.text("page".len())?;
        // Named physical_page_descriptor, including its breadcrumb Page label.
        chunk_crumbs(invoice, chunk.row_group, &chunk.path)?;
        page_label(invoice, page.ordinal, page.kind)?;
        invoice.text("page".len())?;
        // Fourth crumb fits the existing capacity4; no phantom Vec growth.
        page_id(invoice, chunk.row_group, chunk.ordinal, page.ordinal)?;
        page_title(invoice, page.ordinal)?;
        invoice.text("page".len())?;
        invoice.text("Physical Page".len())?;
        invoice.text("parquet.pages".len())?;
        invoice.request(
            &["rowGroup", "column", "page"],
            &[chunk.row_group, chunk.ordinal, page.ordinal],
        )?;
    }
    if let Some((offset, limit)) = next {
        invoice.text("parquet.pages".len())?;
        invoice.request(
            &["rowGroup", "column", "offset", "limit", "outline"],
            &[chunk.row_group, chunk.ordinal, offset, limit.max(1)],
        )?;
    }
    invoice.text(DOCUMENT_OUTLINE_SCHEMA_V1.len())
}

impl NamedOutlineInvoice for Invoice<'_> {
    fn checkpoint(&self) -> Result<()> {
        self.memory.checkpoint().map_err(Failure::Memory)
    }
    fn pay(&mut self, layout: Layout) -> Result<()> {
        Invoice::pay(self, layout)
    }
}
struct Loans {
    _leases: Vec<RetainedProjectionPermit>,
    _backing: Option<RetainedProjectionPermit>,
}
/// Actual immutable response data first, its original current-callback fees
/// last. The Runtime canonical private carrier prices Box/Arc before handoff.
pub(crate) struct EncodedProjection {
    bytes: Vec<u8>,
    _loans: Loans,
}
impl AsRef<[u8]> for EncodedProjection {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}
impl EncodedProjection {
    /// Actual source-bound provenance: EVERY retained journal/backing permit
    /// must belong to this genuine CURRENT callback before its owner moves.
    /// No permit, Vec, Arc, historical Open or source capability is exposed.
    fn validate_current_memory(&self, memory: &RetainedProjectionContext) -> Result<()> {
        memory.checkpoint().map_err(Failure::Memory)?;
        for permit in &self._loans._leases {
            memory.validate_permit(permit).map_err(Failure::Memory)?;
        }
        if let Some(backing) = &self._loans._backing {
            memory.validate_permit(backing).map_err(Failure::Memory)?;
        }
        Ok(())
    }
    pub(crate) fn owned_heap_capacity_bytes(&self) -> Result<usize> {
        add(
            self.bytes.capacity(),
            mul(
                self._loans._leases.capacity(),
                std::mem::size_of::<RetainedProjectionPermit>(),
            )?,
        )
    }
}

/// The real callback's final typed handoff. Existing data/journal heaps KEEP
/// their original current permits; Runtime pays only its NEW actual Box/Arc/
/// control shells from the same current context. The heap invoice is an audit,
/// never a second data debit or a new credit. Copied IPC remains independent.
pub(crate) fn mint_current_payload(
    memory: &RetainedProjectionContext,
    owner: EncodedProjection,
) -> Result<AdapterPayload> {
    owner.validate_current_memory(memory)?;
    let heaps = owner.owned_heap_capacity_bytes()?;
    match memory.retain_owned_payload(owner, heaps) {
        Ok(payload) => Ok(payload),
        Err(refused) => {
            let error = refused.error;
            // Known failure returns this exact owned value inline. Physically
            // destroy bytes and journal before emitting the bare failure code.
            drop(refused.owner);
            Err(Failure::Memory(error))
        }
    }
}

struct Projection<'a, T> {
    value: T,
    invoice: Invoice<'a>,
}

fn row_outline_constructors(
    invoice: &mut impl NamedOutlineInvoice,
    groups: &[RowGroup],
    next: Option<(usize, usize)>,
) -> Result<()> {
    invoice.pay(array::<OutlineNode>(groups.len())?)?;
    for group in groups {
        // TWO IDs, THREE titles: outer node, descriptor and second breadcrumb.
        for _ in 0..2 {
            invoice.row_integer_format("row-group:", group.ordinal)?;
        }
        for _ in 0..3 {
            invoice.row_integer_format("Row Group #", group.ordinal)?;
        }
        // Four icons: node, descriptor, two crumbs. Each is a String copy.
        for _ in 0..4 {
            invoice.text("rowGroup".len())?;
        }
        invoice.text("Row Groups".len())?;
        invoice.text("Row group".len())?;
        invoice.text("parquet.column-chunks".len())?;
        invoice.pay(array::<Breadcrumb>(2)?)?;
        // PageDescriptor is INLINE in OutlineNode (no fabricated Box fee).
        invoice.request(
            &["rowGroup", "offset", "limit"],
            &[group.ordinal, 0, super::WINDOW_ROWS],
        )?;
        if group.columns > 0 {
            invoice.text("parquet.column-chunks".len())?;
            invoice.request(
                &["rowGroup", "offset", "limit", "outline"],
                &[group.ordinal, 0, super::WINDOW_ROWS],
            )?;
        }
    }
    if let Some((offset, limit)) = next {
        invoice.text("parquet.row-groups".len())?;
        invoice.request(&["offset", "limit", "outline"], &[offset, limit.max(1)])?;
    }
    // Real DocumentOutlineResult envelope constructor's schema String.
    invoice.text(DOCUMENT_OUTLINE_SCHEMA_V1.len())?;
    Ok(())
}

struct Count {
    bytes: usize,
}
impl std::io::Write for Count {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.bytes = self
            .bytes
            .checked_add(b.len())
            .ok_or(std::io::ErrorKind::WriteZero)?;
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn request_bytes(value: &Json) -> Result<usize> {
    let mut out = Count { bytes: 0 };
    serde_json::to_writer(&mut out, value).map_err(|e| {
        drop(e);
        Failure::Encoding
    })?;
    Ok(out.bytes)
}
fn integer_request_validation(
    invoice: &mut impl NamedOutlineInvoice,
    request: &Json,
) -> Result<()> {
    let bytes = request_bytes(request)?;
    // All requests of these THREE named Outline builders contain only closed
    // ASCII keys <=8 bytes, bool and usize numbers <=20 decimal bytes. The
    // selected serializer's individual writes are therefore <=20 bytes.
    // to_vec starts capacity128 and every growth is exactly twice its old
    // capacity (required <= old+20 <=2*old). Enumerate each actual request.
    let mut capacity = 128;
    invoice.text(capacity)?;
    while capacity < bytes {
        capacity = mul(capacity, 2)?;
        invoice.text(capacity)?;
    }
    Ok(())
}
fn outline_validation(
    invoice: &mut impl NamedOutlineInvoice,
    value: &DocumentOutlineResultV1,
) -> Result<()> {
    invoice.pay(
        Layout::from_size_align(
            mul(value.nodes.len(), tree::<String, ()>()?.size())?,
            tree::<String, ()>()?.align(),
        )
        .map_err(|_| Failure::Arithmetic)?,
    )?;
    for node in &value.nodes {
        invoice.text(node.id.len())?; // validator-owned outline ID clone
        let descriptor = node.deferred_page.as_ref().ok_or(Failure::Invariant)?;
        for operation in std::iter::once(&descriptor.load).chain(node.more.iter()) {
            integer_request_validation(invoice, &operation.request)?;
        }
    }
    if let Some(more) = &value.more {
        integer_request_validation(invoice, &more.request)?;
    }
    Ok(())
}

struct Fixed {
    bytes: Vec<u8>,
    capacity: usize,
}
impl std::io::Write for Fixed {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        if b.len() > self.capacity - self.bytes.len() {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        self.bytes.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
pub(crate) fn row_group_outline<L>(
    capture: &FundedParquetSubject<L>,
    offset: usize,
    requested_limit: usize,
    memory: &RetainedProjectionContext,
    payload_limit: u64,
) -> Result<EncodedProjection> {
    let total = capture.row_groups().len();
    let (start, end, limit) = prisena_model::page_bounds(total, offset, requested_limit);
    let groups = &capture.row_groups()[start..end];
    let mut invoice = projection_invoice(memory)?;
    row_outline_constructors(&mut invoice, groups, (end < total).then_some((end, limit)))?;
    let (nodes, more) = super::row_group_outline_view(start, limit, total, groups);
    encode_outline(nodes, more, invoice, payload_limit)
}
pub(crate) fn column_chunk_outline<L>(
    capture: &FundedParquetSubject<L>,
    row: usize,
    offset: usize,
    requested_limit: usize,
    memory: &RetainedProjectionContext,
    payload_limit: u64,
) -> Result<EncodedProjection> {
    let chunks = capture.column_chunks(row).ok_or(Failure::MissingEvidence)?;
    let total = chunks.len();
    let (start, end, limit) = prisena_model::page_bounds(total, offset, requested_limit);
    let chunks = &chunks[start..end];
    let mut invoice = projection_invoice(memory)?;
    column_outline_constructors(
        &mut invoice,
        row,
        chunks,
        (end < total).then_some((end, limit)),
    )?;
    let (nodes, more) = super::column_chunk_outline_view(row, start, limit, total, chunks);
    encode_outline(nodes, more, invoice, payload_limit)
}
pub(crate) fn page_outline<L>(
    capture: &FundedParquetSubject<L>,
    row: usize,
    column: usize,
    offset: usize,
    requested_limit: usize,
    memory: &RetainedProjectionContext,
    payload_limit: u64,
) -> Result<EncodedProjection> {
    let chunk = capture
        .column_chunks(row)
        .and_then(|chunks| chunks.get(column))
        .ok_or(Failure::MissingEvidence)?;
    let pages = capture.pages(row, column).ok_or(Failure::MissingEvidence)?;
    let total = pages.len();
    let (start, end, limit) = prisena_model::page_bounds(total, offset, requested_limit);
    let pages = &pages[start..end];
    let mut invoice = projection_invoice(memory)?;
    page_outline_constructors(
        &mut invoice,
        chunk,
        pages,
        (end < total).then_some((end, limit)),
    )?;
    let (nodes, more) = super::page_outline_view(chunk, start, limit, total, pages);
    encode_outline(nodes, more, invoice, payload_limit)
}
fn projection_invoice(memory: &RetainedProjectionContext) -> Result<Invoice<'_>> {
    let mut invoice = Invoice::new(memory)?;
    // Selected validation owns one <=MAX_TEXT_BYTES error subject, and Serde
    // ErrorImpl's boxed-string/IO union plus line/column/alignment upper.
    let error = add(
        MAX_TEXT_BYTES,
        align(
            add(
                add(
                    std::mem::size_of::<Box<str>>(),
                    std::mem::size_of::<std::io::Error>(),
                )?,
                3 * std::mem::size_of::<usize>() + 4 * 15,
            )?,
            16,
        )?,
    )?;
    invoice.text(error)?;
    Ok(invoice)
}
fn encode_outline(
    nodes: Vec<OutlineNode>,
    more: Option<prisena_model::document::OperationRef>,
    invoice: Invoice<'_>,
    payload_limit: u64,
) -> Result<EncodedProjection> {
    encode_outline_with_validation(
        nodes,
        more,
        invoice,
        payload_limit,
        OutlineValidation::Integer,
    )
}
enum OutlineValidation {
    Integer,
    Schema,
}
fn encode_outline_with_validation(
    nodes: Vec<OutlineNode>,
    more: Option<prisena_model::document::OperationRef>,
    invoice: Invoice<'_>,
    payload_limit: u64,
    profile: OutlineValidation,
) -> Result<EncodedProjection> {
    let value = DocumentOutlineResultV1::new(nodes, more);
    let mut projection = Projection { value, invoice };
    match profile {
        OutlineValidation::Integer => {
            outline_validation(&mut projection.invoice, &projection.value)?
        }
        OutlineValidation::Schema => {
            schema_outline::validation(&mut projection.invoice, &projection.value)?
        }
    }
    projection.value.validate().map_err(|error| {
        drop(error);
        Failure::Model
    })?;
    let mut count = Count { bytes: 0 };
    serde_json::to_writer(&mut count, &projection.value).map_err(|error| {
        drop(error);
        Failure::Encoding
    })?;
    if u64::try_from(count.bytes).map_err(|_| Failure::Arithmetic)? > payload_limit {
        return Err(Failure::Capacity);
    }
    projection.invoice.pay_encoded(array::<u8>(count.bytes)?)?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(count.bytes)
        .map_err(|_| Failure::Allocation)?;
    let mut writer = Fixed {
        bytes,
        capacity: count.bytes,
    };
    serde_json::to_writer(&mut writer, &projection.value).map_err(|error| {
        drop(error);
        Failure::Encoding
    })?;
    if writer.bytes.len() != count.bytes {
        return Err(Failure::Encoding);
    }
    projection
        .invoice
        .memory
        .checkpoint()
        .map_err(Failure::Memory)?;
    drop(projection.value);
    let Invoice {
        memory: _,
        leases,
        backing,
    } = projection.invoice;
    Ok(EncodedProjection {
        bytes: writer.bytes,
        _loans: Loans {
            _leases: leases,
            _backing: backing,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_parquet::RowGroupPage;

    #[derive(Default)]
    struct SourceDemand {
        bytes: usize,
        calls: usize,
    }
    impl NamedOutlineInvoice for SourceDemand {
        fn pay(&mut self, layout: Layout) -> Result<()> {
            if layout.size() > 0 {
                self.bytes = add(self.bytes, layout.size())?;
                self.calls = add(self.calls, 1)?;
            }
            Ok(())
        }
    }
    fn group(ordinal: usize, columns: usize) -> RowGroup {
        RowGroup {
            ordinal,
            columns,
            rows: 7,
            compressed_bytes: 12,
            uncompressed_bytes: 24,
            offset: 4,
            total_byte_size: 24,
            index_coverage: 0.0,
            bloom_coverage: 0.0,
            sorting: None,
        }
    }
    fn page(items: Vec<RowGroup>, total: usize) -> RowGroupPage {
        RowGroupPage {
            status: "ready",
            offset: 0,
            limit: 100,
            total,
            items,
        }
    }
    fn facade(value: &RowGroupPage) -> DocumentOutlineResultV1 {
        let (nodes, more) = super::super::row_group_outline_view(
            value.offset,
            value.limit,
            value.total,
            &value.items,
        );
        DocumentOutlineResultV1::new(nodes, more)
    }
    #[test]
    fn named_constructor_census_covers_real_format_json_and_vec_requests() {
        // Boundary ordinals force both selected String formatting branches;
        // zero/nonzero members force the optional child request branch. The
        // source invoice is calculated BEFORE the independent allocator runs.
        let pages = [
            page(Vec::new(), 0),
            page(vec![group(0, 0)], 1),
            page(vec![group(9, 1), group(10, 2)], 3),
            page(vec![group(9_999_999_999, 1), group(usize::MAX, 1)], 3),
            page(
                (0..100)
                    .map(|i| group(i, usize::from(i % 2 == 0)))
                    .collect(),
                101,
            ),
        ];
        for input in pages {
            let mut invoice = SourceDemand::default();
            row_outline_constructors(
                &mut invoice,
                &input.items,
                (input.items.len() < input.total).then_some((input.items.len(), input.limit)),
            )
            .unwrap();
            let (value, actual_calls, requested) =
                crate::retained_allocation_probe::measure_requested(|| facade(&input));
            assert!(
                requested <= invoice.bytes,
                "constructor requested {requested}, source invoice {}",
                invoice.bytes
            );
            // Some source terms dominate both BTree and IndexMap feature
            // modes. A positive measurement proves the actual builder ran.
            assert!(actual_calls > 0);
            let mut validation = SourceDemand::default();
            outline_validation(&mut validation, &value).unwrap();
            let (checked, _, requested) =
                crate::retained_allocation_probe::measure_requested(|| value.validate());
            checked.unwrap();
            assert!(
                requested <= validation.bytes,
                "validator requested {requested}, source invoice {}",
                validation.bytes
            );
        }
    }
    #[test]
    fn borrowed_row_outline_facade_preserves_the_complete_ordinary_model() {
        let input = page(vec![group(0, 2), group(1, 0)], 3);
        let actual = facade(&input);
        let (nodes, more) = super::super::row_group_outline(&input);
        let ordinary = DocumentOutlineResultV1::new(nodes, more);
        assert_eq!(actual, ordinary);
        actual.validate().unwrap();
        let json = serde_json::to_value(actual).unwrap();
        assert_eq!(
            json["nodes"][0]["deferredPage"]["load"]["request"],
            serde_json::json!({"rowGroup":0,"offset":0,"limit":100})
        );
        assert_eq!(
            json["nodes"][0]["more"]["request"],
            serde_json::json!({"rowGroup":0,"offset":0,"limit":100,"outline":true})
        );
        assert!(json["nodes"][1].get("more").is_none());
        assert_eq!(
            json["more"]["request"],
            serde_json::json!({"offset":2,"limit":100,"outline":true})
        );
    }
    fn ordinary_fixture() -> prisena_parquet::ParquetSubject {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../test-data/prisena-demo.parquet");
        prisena_parquet::inspect_parquet_file_with_policy(
            &path,
            0,
            &prisena_parquet::ParquetOpenBudget::default(),
        )
        .unwrap()
        .0
    }
    fn check_validation(value: &DocumentOutlineResultV1) {
        let mut quote = SourceDemand::default();
        outline_validation(&mut quote, value).unwrap();
        let (checked, _, requested) =
            crate::retained_allocation_probe::measure_requested(|| value.validate());
        checked.unwrap();
        assert!(
            requested <= quote.bytes,
            "validator {requested} > quote {}",
            quote.bytes
        );
    }
    #[test]
    fn column_outline_census_covers_labels_growth_maps_and_complete_ordinary_oracle() {
        let subject = ordinary_fixture();
        let base = prisena_parquet::get_column_chunks(&subject, 0, 0, 1)
            .unwrap()
            .items
            .remove(0);
        for path in [String::new(), "a\u{7}b.é".into(), "é\u{7}".repeat(1000)] {
            let mut chunk = base.clone();
            chunk.path = path;
            chunk.ordinal = usize::MAX;
            let input = prisena_parquet::ColumnChunkPage {
                status: "ready",
                row_group: usize::MAX,
                offset: 0,
                limit: 100,
                total: 2,
                items: vec![chunk],
            };
            let mut quote = SourceDemand::default();
            column_outline_constructors(&mut quote, input.row_group, &input.items, Some((1, 100)))
                .unwrap();
            let (actual, _, requested) =
                crate::retained_allocation_probe::measure_requested(|| {
                    let (nodes, more) = super::super::column_chunk_outline_view(
                        input.row_group,
                        input.offset,
                        input.limit,
                        input.total,
                        &input.items,
                    );
                    DocumentOutlineResultV1::new(nodes, more)
                });
            assert!(
                requested <= quote.bytes,
                "column constructor {requested} > quote {}",
                quote.bytes
            );
            let (nodes, more) = super::super::column_chunk_outline(&input);
            assert_eq!(actual, DocumentOutlineResultV1::new(nodes, more));
            check_validation(&actual);
        }
    }
    #[test]
    fn physical_outline_census_covers_breadcrumb_overlap_all_kinds_and_ordinary_oracle() {
        let subject = ordinary_fixture();
        let mut chunk = prisena_parquet::get_column_chunks(&subject, 0, 0, 1)
            .unwrap()
            .items
            .remove(0);
        let base = prisena_parquet::get_parquet_pages(&subject, 0, 0, 0, 1)
            .unwrap()
            .items
            .remove(0);
        chunk.path = "é\u{7}".repeat(1000);
        chunk.row_group = usize::MAX;
        chunk.ordinal = usize::MAX;
        for kind in [
            prisena_parquet::ParquetPageKind::Dictionary,
            prisena_parquet::ParquetPageKind::DataPageV1,
            prisena_parquet::ParquetPageKind::DataPageV2,
            prisena_parquet::ParquetPageKind::Index,
            prisena_parquet::ParquetPageKind::Unknown,
        ] {
            let mut page = base.clone();
            page.ordinal = usize::MAX;
            page.kind = kind;
            let input = prisena_parquet::ParquetPagePage {
                status: "ready",
                row_group: chunk.row_group,
                column: chunk.ordinal,
                offset: 0,
                limit: 100,
                total: 2,
                items: vec![page],
                warnings: Vec::new(),
            };
            let mut quote = SourceDemand::default();
            page_outline_constructors(&mut quote, &chunk, &input.items, Some((1, 100))).unwrap();
            let (actual, _, requested) =
                crate::retained_allocation_probe::measure_requested(|| {
                    let (nodes, more) = super::super::page_outline_view(
                        &chunk,
                        input.offset,
                        input.limit,
                        input.total,
                        &input.items,
                    );
                    DocumentOutlineResultV1::new(nodes, more)
                });
            assert!(
                requested <= quote.bytes,
                "physical constructor {requested} > quote {}",
                quote.bytes
            );
            let (nodes, more) = super::super::page_outline(&chunk, &input);
            assert_eq!(actual, DocumentOutlineResultV1::new(nodes, more));
            check_validation(&actual);
        }
    }
}

#[path = "hdfs_retained/schema_outline.rs"]
pub(crate) mod schema_outline;

#[path = "hdfs_retained/physical_page.rs"]
pub(crate) mod physical_page;

#[path = "hdfs_retained/row_groups_page.rs"]
pub(crate) mod row_groups_page;

#[path = "hdfs_retained/row_group_page.rs"]
pub(crate) mod row_group_page;

#[path = "hdfs_retained/column_chunk_page.rs"]
pub(crate) mod column_chunk_page;

#[path = "hdfs_retained/schema_page.rs"]
pub(crate) mod schema_page;

#[path = "hdfs_retained/schema_field.rs"]
pub(crate) mod schema_field;

#[path = "hdfs_retained/quick_look.rs"]
pub(crate) mod quick_look;
