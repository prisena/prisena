//! Resource-admitted metadata construction from one immutable captured member.
use super::{PhysicalControl, PhysicalError, PhysicalLimits};
use crate::footer::{
    self, ChunkRecord, FooterCapture, FooterError, FooterStats, FooterSyntax, RowRecord,
    SchemaRecord,
};
use parquet::file::metadata::{
    ColumnChunkMetaData, ParquetMetaData, ParquetMetaDataOptions, ParquetMetaDataReader,
    ParquetStatisticsPolicy, RowGroupMetaData,
};
use parquet::schema::types::{SchemaDescriptor, Type};
use std::mem::size_of;
use std::sync::Arc;

/// Opaque prepared metadata. Selected Pages still require the checked visitor;
/// source bytes and metadata are never exposed as an unchecked reader handle.
pub struct PreparedParquet<'a, P> {
    pub(super) source: &'a [u8],
    pub(super) options: super::PhysicalOptions,
    pub(super) metadata: Arc<ParquetMetaData>,
    pub(super) limits: PhysicalLimits,
    pub(super) metadata_allowance: u64,
    pub(super) _permit: P,
}
/// Decoder view of admitted metadata, without a source or a synthetic permit.
/// The caller keeps the real preparation owner alive while using this borrow.
pub(super) struct PreparedView<'a> {
    pub(super) options: super::PhysicalOptions,
    pub(super) metadata: &'a ParquetMetaData,
    pub(super) limits: PhysicalLimits,
    pub(super) metadata_allowance: u64,
}
impl PreparedView<'_> {
    pub(super) fn schema(&self) -> &SchemaDescriptor {
        self.metadata.file_metadata().schema_descr()
    }
}
pub(super) struct PreparedMetadata<P> {
    pub(super) metadata: Arc<ParquetMetaData>,
    pub(super) limits: PhysicalLimits,
    pub(super) metadata_allowance: u64,
    pub(super) permit: P,
}
/// Absolute geometry of the footer body in the same immutable member.
pub(super) struct FooterLocation {
    pub(super) source_length: u64,
    pub(super) footer_start: u64,
}
impl<P> PreparedParquet<'_, P> {
    pub fn schema(&self) -> &SchemaDescriptor {
        self.metadata.file_metadata().schema_descr()
    }
    /// A data-only original-P schema owner; no source/metadata reader escapes.
    pub fn owned_arrow_schema<C: PhysicalControl>(
        &self,
        control: &mut C,
    ) -> Result<Arc<super::schema::OwnedArrowSchema<C::Permit>>, PhysicalError<C::Error>> {
        super::schema::construct(self.view(), control)
    }
    pub(super) fn view(&self) -> PreparedView<'_> {
        PreparedView {
            options: self.options,
            metadata: &self.metadata,
            limits: self.limits,
            metadata_allowance: self.metadata_allowance,
        }
    }
}

fn footer_error<E>(error: FooterError<E>) -> PhysicalError<E> {
    match error {
        FooterError::Interrupted(error) => PhysicalError::Interrupted(error),
        FooterError::Syntax {
            kind: FooterSyntax::UnadmittedField,
            ..
        } => PhysicalError::Unsupported("footer extension, crypto, external path or geo metadata"),
        error => PhysicalError::Footer(error),
    }
}
fn add<E>(a: u64, b: u64) -> Result<u64, PhysicalError<E>> {
    a.checked_add(b)
        .ok_or(PhysicalError::Limit("metadata allowance arithmetic"))
}
fn mul<E>(a: usize, b: usize) -> Result<u64, PhysicalError<E>> {
    a.checked_mul(b)
        .and_then(|n| u64::try_from(n).ok())
        .ok_or(PhysicalError::Limit("metadata allowance arithmetic"))
}
fn vector<T, E>(capacity: usize) -> Result<Vec<T>, PhysicalError<E>> {
    let mut value = Vec::new();
    value
        .try_reserve_exact(capacity)
        .map_err(|_| PhysicalError::Allocation)?;
    if value.capacity() != capacity {
        return Err(PhysicalError::Allocation);
    }
    Ok(value)
}

/// A single preparation's charged logical work. Units cover wire bytes/items,
/// visited semantic nodes/edges/comparisons and declared constructor traversals;
/// they are a policy allowance, never a count of CPU instructions.
pub(super) struct PreparationWork {
    used: usize,
    limit: usize,
    since_check: usize,
}
impl PreparationWork {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            used: 0,
            limit,
            since_check: 0,
        }
    }
    fn remaining(&self) -> usize {
        self.limit - self.used
    }
    fn consume<E>(&mut self, n: usize) -> Result<(), PhysicalError<E>> {
        let next = self
            .used
            .checked_add(n)
            .ok_or(PhysicalError::Limit("preparation work"))?;
        if next > self.limit {
            return Err(PhysicalError::Limit("preparation work"));
        }
        self.used = next;
        Ok(())
    }
    pub(super) fn charge<C: PhysicalControl>(
        &mut self,
        n: usize,
        control: &mut C,
    ) -> Result<(), PhysicalError<C::Error>> {
        self.consume(n)?;
        self.since_check = self.since_check.saturating_add(n);
        if self.since_check >= 1024 {
            control.checkpoint().map_err(PhysicalError::Interrupted)?;
            self.since_check = 0;
        }
        Ok(())
    }
}
fn walk_footer<'a, C: PhysicalControl>(
    bytes: &'a [u8],
    limits: &crate::FooterLimits,
    capture: Option<&mut FooterCapture<'a>>,
    work: &mut PreparationWork,
    control: &mut C,
    options: super::PhysicalOptions,
) -> Result<FooterStats, PhysicalError<C::Error>> {
    let mut narrowed = *limits;
    narrowed.max_work_steps = narrowed.max_work_steps.min(work.remaining());
    // The existing walker checks this clamp before each charged byte/item. Its
    // own bounded checkpoints also cover a failed walk; no partial state escapes.
    let result = if options.admits_hudi_v6() {
        footer::physical_footer_profile(
            bytes,
            &narrowed,
            capture,
            || control.checkpoint(),
            footer::PhysicalFooterProfile::HudiV6,
        )
    } else {
        footer::physical_footer(bytes, &narrowed, capture, || control.checkpoint())
    };
    let stats = result.map_err(footer_error)?;
    work.consume(stats.work_steps)?;
    Ok(stats)
}

pub fn prepare<'a, C: PhysicalControl>(
    source: &'a [u8],
    limits: PhysicalLimits,
    control: &mut C,
) -> Result<PreparedParquet<'a, C::Permit>, PhysicalError<C::Error>> {
    prepare_source(source, limits, super::PhysicalOptions::default(), control)
}
fn prepare_source<'a, C: PhysicalControl>(
    source: &'a [u8],
    limits: PhysicalLimits,
    options: super::PhysicalOptions,
    control: &mut C,
) -> Result<PreparedParquet<'a, C::Permit>, PhysicalError<C::Error>> {
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    limits.validate()?;
    let mut work = PreparationWork::new(limits.max_work_steps);
    work.charge(1, control)?; // Fixed framing observation, before any footer work.
    if source.len() > limits.max_file_bytes {
        return Err(PhysicalError::Limit("captured member bytes"));
    }
    if source.len() < 12 || &source[..4] != b"PAR1" || &source[source.len() - 4..] != b"PAR1" {
        return Err(PhysicalError::Invalid("plain PAR1 framing required"));
    }
    let tail = source.len() - 8;
    let footer_length = u32::from_le_bytes(
        source[tail..tail + 4]
            .try_into()
            .map_err(|_| PhysicalError::Invalid("footer length"))?,
    ) as usize;
    let footer_start = tail
        .checked_sub(footer_length)
        .filter(|start| *start >= 4)
        .ok_or(PhysicalError::Invalid("footer interval"))?;
    if footer_length == 0 {
        return Err(PhysicalError::Invalid("empty footer"));
    }
    let prepared = prepare_metadata_with_options(
        &source[footer_start..tail],
        FooterLocation {
            source_length: source.len() as u64,
            footer_start: footer_start as u64,
        },
        limits,
        &mut work,
        0,
        control,
        options,
    )?;
    Ok(PreparedParquet {
        source,
        options,
        metadata: prepared.metadata,
        limits: prepared.limits,
        metadata_allowance: prepared.metadata_allowance,
        _permit: prepared.permit,
    })
}

/// Additive opt-in over the same complete metadata preparation and limits.
/// Default `prepare` preserves its original checked codec subset.
pub fn prepare_with_options<'a, C: PhysicalControl>(
    source: &'a [u8],
    limits: PhysicalLimits,
    options: super::PhysicalOptions,
    control: &mut C,
) -> Result<PreparedParquet<'a, C::Permit>, PhysicalError<C::Error>> {
    prepare_source(source, limits, options, control)
}

/// Construct only from the complete footer body and its absolute file interval.
/// Framing observation and the work account are supplied by the existing caller.
#[cfg(test)]
pub(super) fn prepare_metadata<C: PhysicalControl>(
    bytes: &[u8],
    location: FooterLocation,
    limits: PhysicalLimits,
    work: &mut PreparationWork,
    retained_input: u64,
    control: &mut C,
) -> Result<PreparedMetadata<C::Permit>, PhysicalError<C::Error>> {
    prepare_metadata_with_options(
        bytes,
        location,
        limits,
        work,
        retained_input,
        control,
        super::PhysicalOptions::default(),
    )
}
pub(super) fn prepare_metadata_with_options<C: PhysicalControl>(
    bytes: &[u8],
    location: FooterLocation,
    limits: PhysicalLimits,
    work: &mut PreparationWork,
    retained_input: u64,
    control: &mut C,
    options: super::PhysicalOptions,
) -> Result<PreparedMetadata<C::Permit>, PhysicalError<C::Error>> {
    let file_footer_end = location
        .source_length
        .checked_sub(8)
        .ok_or(PhysicalError::Invalid("footer interval"))?;
    let captured_footer_end = location
        .footer_start
        .checked_add(bytes.len() as u64)
        .ok_or(PhysicalError::Invalid("footer interval"))?;
    if location.footer_start < 4 || captured_footer_end != file_footer_end {
        return Err(PhysicalError::Invalid("footer interval"));
    }
    if bytes.is_empty() {
        return Err(PhysicalError::Invalid("empty footer"));
    }
    // First pass is the same zero-tree parser in its closed profile. It gives
    // exact capacities before the collecting sink or any upstream tree exists.
    let stats = walk_footer(bytes, &limits.footer, None, work, control, options)?;
    let mut capture_bytes = size_of::<FooterCapture<'_>>() as u64;
    capture_bytes = add(
        capture_bytes,
        mul(
            stats.schema_elements,
            size_of::<SchemaRecord<'_>>() + size_of::<usize>(),
        )?,
    )?;
    capture_bytes = add(
        capture_bytes,
        mul(stats.row_groups, size_of::<RowRecord>())?,
    )?;
    capture_bytes = add(
        capture_bytes,
        mul(
            stats.column_chunks,
            size_of::<ChunkRecord>() + size_of::<(u64, u64)>(),
        )?,
    )?;
    capture_bytes = add(capture_bytes, mul(stats.binary_values, size_of::<&str>())?)?;
    capture_bytes = add(
        capture_bytes,
        mul(stats.schema_elements, size_of::<usize>())?,
    )?;
    if add::<C::Error>(capture_bytes, retained_input)? > limits.max_working_bytes {
        return Err(PhysicalError::Limit("footer capture working bytes"));
    }
    let capture_permit = control
        .reserve(capture_bytes)
        .map_err(PhysicalError::Interrupted)?;
    work.charge(4, control)?; // The four pre-sized collecting vectors below.
    let mut capture = FooterCapture::new(
        vector(stats.schema_elements)?,
        vector(stats.row_groups)?,
        vector(stats.column_chunks)?,
        vector(stats.binary_values)?,
    );
    let second = walk_footer(
        bytes,
        &limits.footer,
        Some(&mut capture),
        work,
        control,
        options,
    )?;
    if second != stats {
        return Err(PhysicalError::Invalid("footer observation disagreement"));
    }
    let schema = validate_schema(&capture, limits, work, control, options)?;
    validate_chunks(
        &capture,
        &schema,
        location.footer_start,
        limits,
        work,
        control,
    )?;
    let metadata_allowance = construction_allowance(&stats, &schema)?;
    if add::<C::Error>(add(capture_bytes, metadata_allowance)?, retained_input)?
        > limits.max_working_bytes
    {
        return Err(PhysicalError::Limit(
            "metadata construction joint working bytes",
        ));
    }
    // Bound the public constructor's complete synchronous allocation before
    // calling it. The source body belongs to the caller and is not counted twice.
    // Pay the bounded, source-derived constructor/measurement traversal policy
    // before the opaque synchronous upstream unit and its resource reservation.
    work.charge(construction_work(&stats, &schema)?, control)?;
    let permit = control
        .reserve(metadata_allowance)
        .map_err(PhysicalError::Interrupted)?;
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    let metadata_options = ParquetMetaDataOptions::new()
        .with_encoding_stats_policy(ParquetStatisticsPolicy::SkipAll)
        .with_column_stats_policy(ParquetStatisticsPolicy::SkipAll)
        .with_size_stats_policy(ParquetStatisticsPolicy::SkipAll);
    let metadata =
        ParquetMetaDataReader::decode_metadata_with_options(bytes, Some(&metadata_options))
            .map_err(|_| {
                PhysicalError::Invalid("published metadata constructor rejected admitted footer")
            })?;
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    verify_constructed(&metadata, &capture, &schema, work, control)?;
    if options.admits_hudi_v6() {
        // Complete source schema, independent of a later physical projection.
        // This borrows the bounded metadata; no Arrow schema/reader exists yet.
        let remaining = limits.max_work_steps.saturating_sub(work.used);
        let mut shape_work = super::payload::Work::new(remaining);
        super::levels::estimate_all(
            metadata.file_metadata().schema_descr(),
            &limits,
            &mut shape_work,
            control,
            options,
        )?;
        work.charge(shape_work.steps(), control)?;
    }
    // The published measure overcounts shared Arcs. It is an independent
    // conservative rejection check, not a substitute for pre-reservation.
    if metadata.memory_size() as u64 > metadata_allowance {
        return Err(PhysicalError::Limit("constructed metadata allowance"));
    }
    let metadata = Arc::new(metadata);
    drop(schema);
    drop(capture);
    drop(capture_permit);
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    Ok(PreparedMetadata {
        metadata,
        limits,
        metadata_allowance,
        permit,
    })
}

struct SchemaProof {
    parents: Vec<usize>,
    leaves: Vec<usize>,
    path_bytes: usize,
    path_slots: usize,
}
#[derive(Clone, Copy, Default)]
struct Frame {
    index: usize,
    remaining: usize,
}

fn validate_schema<C: PhysicalControl>(
    capture: &FooterCapture<'_>,
    limits: PhysicalLimits,
    work: &mut PreparationWork,
    control: &mut C,
    options: super::PhysicalOptions,
) -> Result<SchemaProof, PhysicalError<C::Error>> {
    if !matches!(capture.version, 1 | 2) {
        return Err(PhysicalError::Unsupported("Parquet metadata version"));
    }
    let nodes = &capture.nodes;
    if nodes.is_empty() || nodes[0].physical.is_some() {
        return Err(PhysicalError::Invalid("one group schema root required"));
    }
    let mut parents = vector(nodes.len())?;
    let mut leaves = vector(nodes.len())?;
    let mut stack = [Frame::default(); 33];
    let mut stack_len = 0;
    for (index, node) in nodes.iter().enumerate() {
        work.charge(1, control)?;
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        while stack_len > 0 && stack[stack_len - 1].remaining == 0 {
            work.charge(1, control)?;
            stack_len -= 1;
        }
        if index > 0 && stack_len == 0 {
            return Err(PhysicalError::Invalid("orphan or trailing schema node"));
        }
        if stack_len > limits.max_schema_depth {
            return Err(PhysicalError::Limit("logical schema depth"));
        }
        let parent = if index == 0 {
            0
        } else {
            let parent = &mut stack[stack_len - 1];
            parent.remaining -= 1;
            parent.index
        };
        parents.push(parent);
        let name = node
            .name
            .ok_or(PhysicalError::Invalid("schema name missing"))?;
        work.charge(name.len(), control)?;
        if name.is_empty() || name.len() > limits.max_name_bytes || name.as_bytes().contains(&0) {
            return Err(PhysicalError::Limit("schema name bytes"));
        }
        if index == 0 {
            if !matches!(node.repetition, None | Some(0))
                || node.logical.is_some()
                || node.converted.is_some()
            {
                return Err(PhysicalError::Unsupported(
                    "annotated or repeated root schema",
                ));
            }
        } else if !matches!(node.repetition, Some(0..=2)) {
            return Err(PhysicalError::Invalid(
                "non-root repetition missing or invalid",
            ));
        }
        for previous in 0..index {
            work.charge(1, control)?;
            if parents[previous] == parent && previous != 0 {
                let previous_name = nodes[previous].name.unwrap();
                work.charge(name.len().min(previous_name.len()), control)?;
                if name == previous_name {
                    return Err(PhysicalError::Invalid("duplicate sibling schema name"));
                }
            }
            if node.field_id.is_some() && node.field_id == nodes[previous].field_id {
                return Err(PhysicalError::Invalid("duplicate schema field identity"));
            }
        }
        validate_annotation(node, index == 0, limits)?;
        let children = node.children.unwrap_or(0);
        if node.physical.is_some() {
            if children != 0 {
                return Err(PhysicalError::Invalid("primitive has children"));
            }
            if leaves.len() == limits.max_leaves {
                return Err(PhysicalError::Limit("schema leaves"));
            }
            leaves.push(index);
        } else if children > 0 {
            if children > nodes.len() - index - 1 || stack_len == stack.len() {
                return Err(PhysicalError::Invalid("schema child count or depth"));
            }
            stack[stack_len] = Frame {
                index,
                remaining: children,
            };
            stack_len += 1;
        }
    }
    while stack_len > 0 && stack[stack_len - 1].remaining == 0 {
        work.charge(1, control)?;
        stack_len -= 1;
    }
    if stack_len != 0 {
        return Err(PhysicalError::Invalid("schema children exceed node list"));
    }
    let mut proof = SchemaProof {
        parents,
        leaves,
        path_bytes: 0,
        path_slots: 0,
    };
    for &leaf in &proof.leaves {
        let mut node = leaf;
        let mut repeated = 0;
        while node != 0 {
            work.charge(1, control)?;
            proof.path_bytes = proof
                .path_bytes
                .checked_add(nodes[node].name.unwrap().len())
                .ok_or(PhysicalError::Limit("schema paths"))?;
            proof.path_slots += 1;
            if nodes[node].repetition == Some(2) {
                repeated += 1;
            }
            if repeated > 1 {
                return Err(PhysicalError::Unsupported("nested repeated schema"));
            }
            if proof.path_bytes > limits.max_path_bytes || proof.path_slots > limits.max_path_slots
            {
                return Err(PhysicalError::Limit("root-to-leaf path storage"));
            }
            node = proof.parents[node];
        }
    }
    if capture
        .column_orders
        .is_some_and(|count| count != proof.leaves.len())
    {
        return Err(PhysicalError::Invalid("column order/leaf count"));
    }
    validate_collections(nodes, &proof.parents, work, control, options)?;
    Ok(proof)
}

fn validate_annotation<E>(
    n: &SchemaRecord<'_>,
    root: bool,
    limits: PhysicalLimits,
) -> Result<(), PhysicalError<E>> {
    if root {
        return Ok(());
    }
    if n.physical.is_none() {
        if !matches!(n.converted, None | Some(1..=3)) || !matches!(n.logical, None | Some(2 | 3)) {
            return Err(PhysicalError::Unsupported("group annotation"));
        }
        if let (Some(logical), Some(converted)) = (n.logical, n.converted)
            && !matches!((logical, converted), (2, 1) | (3, 3))
        {
            return Err(PhysicalError::Invalid("conflicting group annotation"));
        }
        if n.children.unwrap_or(0) == 0
            && (n.logical.is_some() || n.converted.is_some() || n.repetition == Some(2))
        {
            return Err(PhysicalError::Unsupported("annotated empty group"));
        }
        return Ok(());
    }
    let physical = n.physical.unwrap();
    if !(0..=7).contains(&physical) {
        return Err(PhysicalError::Invalid("physical type enum"));
    }
    if physical == 7
        && !n
            .type_length
            .is_some_and(|length| length > 0 && length as usize <= limits.max_scalar_bytes)
    {
        return Err(PhysicalError::Limit("fixed binary schema width"));
    }
    let converted = n.converted;
    let valid_converted = match converted {
        None => true,
        Some(0 | 4 | 19 | 20) => physical == 6,
        Some(5) => matches!(physical, 1 | 2 | 6 | 7),
        Some(6 | 7 | 11..=13 | 15..=17) => physical == 1,
        Some(8..=10 | 14 | 18) => physical == 2,
        Some(21) => physical == 7 && n.type_length == Some(12),
        _ => false,
    };
    if !valid_converted {
        return Err(PhysicalError::Invalid("primitive converted annotation"));
    }
    let expected = match n.logical {
        None => None,
        Some(1) if physical == 6 => Some(0),
        Some(4) if physical == 6 => Some(4),
        Some(5) if matches!(physical, 1 | 2 | 6 | 7) => {
            if n.scale != n.logical_scale || n.precision != n.logical_precision {
                return Err(PhysicalError::Invalid(
                    "decimal legacy and logical declarations differ",
                ));
            }
            Some(5)
        }
        Some(6) if physical == 1 => Some(6),
        Some(7) => match (n.time_unit, physical) {
            (Some(1), 1) => Some(7),
            (Some(2), 2) => Some(8),
            (Some(3), 2) => None,
            _ => return Err(PhysicalError::Invalid("time unit/physical compatibility")),
        },
        Some(8) if physical == 2 => match n.time_unit {
            Some(1) => Some(9),
            Some(2) => Some(10),
            Some(3) => None,
            _ => return Err(PhysicalError::Invalid("timestamp unit")),
        },
        Some(10) => {
            let width = n
                .integer_width
                .ok_or(PhysicalError::Invalid("integer width"))?;
            let signed = n
                .integer_signed
                .ok_or(PhysicalError::Invalid("integer signedness"))?;
            let ordinal = match width {
                8 => 0,
                16 => 1,
                32 => 2,
                64 => 3,
                _ => return Err(PhysicalError::Invalid("integer bit width")),
            };
            if !matches!((physical, width), (1, 8 | 16 | 32) | (2, 64)) {
                return Err(PhysicalError::Invalid("integer physical compatibility"));
            }
            Some(if signed { 15 + ordinal } else { 11 + ordinal })
        }
        Some(11) => None,
        Some(12) if physical == 6 => Some(19),
        Some(13) if physical == 6 => Some(20),
        Some(14) if physical == 7 && n.type_length == Some(16) => None,
        Some(15) if physical == 7 && n.type_length == Some(2) => None,
        _ => return Err(PhysicalError::Unsupported("logical/physical annotation")),
    };
    if n.logical.is_some() && converted.is_some() && converted != expected {
        return Err(PhysicalError::Invalid("conflicting primitive annotations"));
    }
    if converted == Some(5) || n.logical == Some(5) {
        let precision = n
            .precision
            .ok_or(PhysicalError::Invalid("decimal precision"))?;
        let scale = n.scale.ok_or(PhysicalError::Invalid("decimal scale"))?;
        if !(1..=38).contains(&precision)
            || scale < 0
            || scale > precision
            || physical == 1 && precision > 9
            || physical == 2 && precision > 18
        {
            return Err(PhysicalError::Unsupported("decimal schema range"));
        }
        if physical == 7 {
            let length = n.type_length.unwrap();
            if length < 16 && 10_i128.pow(precision as u32) - 1 > (1_i128 << (length * 8 - 1)) - 1 {
                return Err(PhysicalError::Invalid("decimal width"));
            }
        }
    }
    Ok(())
}

fn annotated_map(n: &SchemaRecord<'_>) -> bool {
    n.logical == Some(2) || n.converted == Some(1)
}
fn annotated_list(n: &SchemaRecord<'_>) -> bool {
    n.logical == Some(3) || n.converted == Some(3)
}
fn validate_collections<C: PhysicalControl>(
    nodes: &[SchemaRecord<'_>],
    parents: &[usize],
    work: &mut PreparationWork,
    control: &mut C,
    options: super::PhysicalOptions,
) -> Result<(), PhysicalError<C::Error>> {
    for (index, node) in nodes.iter().enumerate().skip(1) {
        // One bounded collection-shape inspection with at most four nodes and
        // the fixed literal wrapper-name comparison.
        work.charge(8, control)?;
        if annotated_map(node) || annotated_list(node) {
            if node.physical.is_some() || node.children != Some(1) {
                return Err(PhysicalError::Invalid("canonical collection outer group"));
            }
            let wrapper = nodes
                .get(index + 1)
                .ok_or(PhysicalError::Invalid("collection wrapper"))?;
            if wrapper.physical.is_some() || wrapper.repetition != Some(2) {
                return Err(PhysicalError::Unsupported(
                    "canonical repeated collection group required",
                ));
            }
            if annotated_map(node) {
                if wrapper.children != Some(2)
                    || !matches!(wrapper.converted, None | Some(2))
                    || wrapper.logical.is_some()
                {
                    return Err(PhysicalError::Invalid("canonical Map entry group"));
                }
                let key = nodes
                    .get(index + 2)
                    .ok_or(PhysicalError::Invalid("Map key"))?;
                let value = nodes
                    .get(index + 3)
                    .ok_or(PhysicalError::Invalid("Map value"))?;
                let string = |n: &SchemaRecord<'_>| {
                    n.physical == Some(6)
                        && matches!((n.logical, n.converted), (Some(1), _) | (_, Some(0)))
                };
                let scalar_value = string(value);
                let struct_value = options.admits_hudi_v6()
                    && value.physical.is_none()
                    && value.children.is_some_and(|count| count > 0)
                    && value.logical.is_none()
                    && value.converted.is_none();
                if key.repetition != Some(0)
                    || !string(key)
                    || !matches!(value.repetition, Some(0 | 1))
                    || !(scalar_value || struct_value)
                {
                    return Err(PhysicalError::Unsupported("Map UTF-8 key/value subset"));
                }
                if struct_value {
                    flat_struct_fields(nodes, parents, index + 3, work, control)?;
                }
            } else {
                let canonical = wrapper.name == Some("list")
                    && wrapper.children == Some(1)
                    && nodes.get(index + 2).is_some_and(|element| {
                        element.physical.is_some() && matches!(element.repetition, Some(0 | 1))
                    });
                let canonical_struct = options.admits_hudi_v6()
                    && wrapper.name == Some("list")
                    && wrapper.children == Some(1)
                    && nodes.get(index + 2).is_some_and(|element| {
                        element.name == Some("element")
                            && element.physical.is_none()
                            && matches!(element.repetition, Some(0 | 1))
                            && element.children.is_some_and(|count| count > 0)
                            && element.logical.is_none()
                            && element.converted.is_none()
                    });
                let legacy = options.admits_hudi_v6()
                    && wrapper.name == Some("array")
                    && wrapper.children.is_some_and(|count| count > 0);
                if wrapper.converted.is_some()
                    || wrapper.logical.is_some()
                    || !(canonical || canonical_struct || legacy)
                {
                    return Err(PhysicalError::Unsupported("canonical scalar List subset"));
                }
                if canonical_struct {
                    flat_struct_fields(nodes, parents, index + 2, work, control)?;
                } else if legacy {
                    flat_struct_fields(nodes, parents, index + 1, work, control)?;
                }
            }
        } else if node.repetition == Some(2) {
            let parent = &nodes[parents[index]];
            if !annotated_map(parent) && !annotated_list(parent) {
                return Err(PhysicalError::Unsupported(
                    "repeated field outside canonical collection",
                ));
            }
        } else if node.converted == Some(2) {
            return Err(PhysicalError::Unsupported(
                "Map entry annotation outside Map",
            ));
        }
    }
    Ok(())
}

fn flat_struct_fields<C: PhysicalControl>(
    nodes: &[SchemaRecord<'_>],
    parents: &[usize],
    index: usize,
    work: &mut PreparationWork,
    control: &mut C,
) -> Result<(), PhysicalError<C::Error>> {
    let count = nodes[index].children.unwrap_or(0);
    for offset in 1..=count {
        work.charge(1, control)?;
        let child_index = index
            .checked_add(offset)
            .ok_or(PhysicalError::Invalid("Struct child extent"))?;
        let child = nodes
            .get(child_index)
            .ok_or(PhysicalError::Invalid("Struct child extent"))?;
        if parents.get(child_index) != Some(&index)
            || child.physical.is_none()
            || !matches!(child.repetition, Some(0 | 1))
        {
            return Err(PhysicalError::Unsupported(
                "direct scalar Struct fields required",
            ));
        }
    }
    Ok(())
}

fn leaf_path<C: PhysicalControl>(
    schema: &SchemaProof,
    leaf: usize,
    work: &mut PreparationWork,
    control: &mut C,
) -> Result<([usize; 33], usize), PhysicalError<C::Error>> {
    let mut path = [0; 33];
    let mut len = 0;
    let mut node = schema.leaves[leaf];
    while node != 0 {
        work.charge(1, control)?;
        path[len] = node;
        len += 1;
        node = schema.parents[node];
    }
    Ok((path, len))
}
fn validate_chunks<C: PhysicalControl>(
    capture: &FooterCapture<'_>,
    schema: &SchemaProof,
    footer_start: u64,
    limits: PhysicalLimits,
    work: &mut PreparationWork,
    control: &mut C,
) -> Result<(), PhysicalError<C::Error>> {
    let mut rows = 0u64;
    let mut values = 0u64;
    let mut intervals = vector(capture.chunks.len())?;
    for row in &capture.rows {
        work.charge(1, control)?;
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        rows = rows
            .checked_add(row.rows)
            .ok_or(PhysicalError::Invalid("row total overflow"))?;
        if row.chunks != schema.leaves.len() {
            return Err(PhysicalError::Invalid("Row Group leaf count"));
        }
        for (leaf, chunk) in capture.chunks[row.first_chunk..row.first_chunk + row.chunks]
            .iter()
            .enumerate()
        {
            work.charge(1, control)?;
            control.checkpoint().map_err(PhysicalError::Interrupted)?;
            if !chunk.metadata_seen || chunk.physical != capture.nodes[schema.leaves[leaf]].physical
            {
                return Err(PhysicalError::Invalid("Column Chunk physical metadata"));
            }
            if !chunk.codec.is_some_and(|codec| (0..=7).contains(&codec)) {
                return Err(PhysicalError::Unsupported("compression enum"));
            }
            values = values
                .checked_add(chunk.values)
                .ok_or(PhysicalError::Limit("aggregate column values"))?;
            if values > limits.max_column_values as u64 {
                return Err(PhysicalError::Limit("aggregate column values"));
            }
            let (path, len) = leaf_path(schema, leaf, work, control)?;
            let names = &capture.paths[chunk.path_start..chunk.path_end];
            if names.len() != len {
                return Err(PhysicalError::Invalid(
                    "Column Chunk path differs from schema leaf",
                ));
            }
            for (actual, index) in names.iter().zip(path[..len].iter().rev()) {
                let expected = capture.nodes[*index].name.unwrap();
                work.charge(1 + actual.len().min(expected.len()), control)?;
                if *actual != expected {
                    return Err(PhysicalError::Invalid(
                        "Column Chunk path differs from schema leaf",
                    ));
                }
            }
            let start = chunk.dictionary_offset.unwrap_or(chunk.data_offset);
            let end = start
                .checked_add(chunk.compressed)
                .ok_or(PhysicalError::Invalid("chunk extent overflow"))?;
            if chunk.compressed == 0
                || start < 4
                || end > footer_start
                || chunk.data_offset < start
                || chunk.data_offset >= end
                || chunk
                    .dictionary_offset
                    .is_some_and(|dict| dict >= chunk.data_offset)
                || chunk.file_offset != 0
                    && (chunk.file_offset < 4 || chunk.file_offset > footer_start)
            {
                return Err(PhysicalError::Invalid("Column Chunk extent"));
            }
            let mut repeated = false;
            for index in &path[..len] {
                work.charge(1, control)?;
                repeated |= capture.nodes[*index].repetition == Some(2);
            }
            if (!repeated && chunk.values != row.rows) || repeated && chunk.values < row.rows {
                return Err(PhysicalError::Invalid(
                    "Column Chunk value/row declarations",
                ));
            }
            intervals.push((start, end));
        }
    }
    if rows != capture.file_rows {
        return Err(PhysicalError::Invalid("file/Row Group row total"));
    }
    // Charge the full pairwise comparison space before the bounded sort. This
    // deliberate policy may refuse large cross-products; it is not a CPU count.
    let sorting_units = intervals
        .len()
        .checked_mul(intervals.len())
        .ok_or(PhysicalError::Limit("preparation work"))?;
    work.charge(sorting_units, control)?;
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    intervals.sort_unstable();
    for pair in intervals.windows(2) {
        work.charge(1, control)?;
        if pair[0].1 > pair[1].0 {
            return Err(PhysicalError::Invalid("overlapping Column Chunks"));
        }
    }
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    Ok(())
}

fn construction_work<E>(
    stats: &FooterStats,
    schema: &SchemaProof,
) -> Result<usize, PhysicalError<E>> {
    // The opaque unit reparses the same wire, constructs flattened/recursive
    // schema and path copies, metadata containers and strings, then performs
    // memory_size's bounded traversal. These are prepaid logical policy units;
    // they do not promise instruction-level accounting or codec interruption.
    let mut units = stats.work_steps;
    for (count, multiplier) in [
        (stats.schema_elements, 8),
        (stats.row_groups, 8),
        (stats.column_chunks, 8),
        (stats.container_items, 4),
        (stats.binary_bytes, 2),
        (schema.path_bytes, 4),
        (schema.path_slots, 8),
    ] {
        units = count
            .checked_mul(multiplier)
            .and_then(|n| units.checked_add(n))
            .ok_or(PhysicalError::Limit("preparation work"))?;
    }
    Ok(units)
}
fn construction_allowance<E>(
    stats: &FooterStats,
    schema: &SchemaProof,
) -> Result<u64, PhysicalError<E>> {
    // Fixed layout guards and deliberately full per-node/per-chunk allowances
    // cover the flat Thrift schema, recursive Types/Arcs and metadata vectors.
    // Schema edges/path duplication are proved above; string/KV bytes and all
    // declared container slots are independently included. Revalidate on upgrade.
    const _: () = assert!(
        size_of::<Type>() <= 512
            && size_of::<ColumnChunkMetaData>() <= 1024
            && size_of::<RowGroupMetaData>() <= 1024
    );
    let mut n = 64 * 1024;
    for amount in [
        mul(stats.schema_elements, 2048)?,
        mul(stats.column_chunks, 4096)?,
        mul(stats.row_groups, 4096)?,
        mul(stats.container_items, 128)?,
        mul(stats.binary_bytes, 4)?,
        mul(schema.path_bytes, 4)?,
        mul(schema.path_slots, 64)?,
    ] {
        n = add(n, amount)?;
    }
    Ok(n)
}
fn verify_constructed<C: PhysicalControl>(
    metadata: &ParquetMetaData,
    capture: &FooterCapture<'_>,
    schema: &SchemaProof,
    work: &mut PreparationWork,
    control: &mut C,
) -> Result<(), PhysicalError<C::Error>> {
    work.charge(1, control)?;
    let descriptor = metadata.file_metadata().schema_descr();
    if metadata.file_metadata().num_rows() != capture.file_rows as i64
        || metadata.num_row_groups() != capture.rows.len()
        || descriptor.num_columns() != schema.leaves.len()
    {
        return Err(PhysicalError::Invalid(
            "constructed metadata count disagreement",
        ));
    }
    for (index, record) in capture.rows.iter().enumerate() {
        work.charge(1, control)?;
        let row = metadata.row_group(index);
        if row.num_rows() != record.rows as i64
            || row.num_columns() != record.chunks
            || row.total_byte_size() != record.byte_size as i64
        {
            return Err(PhysicalError::Invalid("constructed Row Group disagreement"));
        }
        for (leaf, expected) in capture.chunks
            [record.first_chunk..record.first_chunk + record.chunks]
            .iter()
            .enumerate()
        {
            work.charge(1, control)?;
            let column = row.column(leaf);
            if column.column_type() as i32 != expected.physical.unwrap()
                || column.num_values() != expected.values as i64
                || column.compressed_size() != expected.compressed as i64
                || column.uncompressed_size() != expected.uncompressed as i64
                || column.data_page_offset() != expected.data_offset as i64
                || column.dictionary_page_offset() != expected.dictionary_offset.map(|n| n as i64)
                || column.compression_codec() as i32 != expected.codec.unwrap()
            {
                return Err(PhysicalError::Invalid(
                    "constructed Column Chunk disagreement",
                ));
            }
            let (path, len) = leaf_path(schema, leaf, work, control)?;
            let actual = descriptor.column(leaf);
            let actual = actual.path().parts();
            if actual.len() != len {
                return Err(PhysicalError::Invalid(
                    "constructed schema path disagreement",
                ));
            }
            for (name, index) in actual.iter().zip(path[..len].iter().rev()) {
                let expected = capture.nodes[*index].name.unwrap();
                work.charge(1 + name.len().min(expected.len()), control)?;
                if name != expected {
                    return Err(PhysicalError::Invalid(
                        "constructed schema path disagreement",
                    ));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "prepared_tests.rs"]
mod tests;
