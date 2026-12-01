//! Historical fixed-Preview whole-logical allocation diagnostic, test-only.
//! This is not the native source P/W subdivision of ADR-0198: ordinary central
//! parsing/Analyzer/optimizer work retains engine ownership. No complete source
//! or Preview admission is granted by these conditional counts or Required list.
//! The ordinary DF55.1 pipeline is unchanged; no AST interpreter or rule replaces it.

use std::alloc::Layout;
use std::cell::Cell;
use std::mem::{align_of, size_of};
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::catalog::default_table_source::DefaultTableSource;
use datafusion::common::alias::AliasGenerator;
use datafusion::common::{DFSchema, TableReference};
use datafusion::logical_expr::{Expr, LogicalPlan};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Error {
    Arithmetic,
    Platform,
    Window,
    Shape,
    Names,
    Metadata,
    Pipeline,
    Missing(Required),
}
pub(super) type Result<T> = std::result::Result<T, Error>;
pub(super) fn add(a: usize, b: usize) -> Result<usize> {
    a.checked_add(b).ok_or(Error::Arithmetic)
}
pub(super) fn mul(a: usize, b: usize) -> Result<usize> {
    a.checked_mul(b).ok_or(Error::Arithmetic)
}
fn sum<const N: usize>(values: [usize; N]) -> Result<usize> {
    values.into_iter().try_fold(0, add)
}
fn align_up(n: usize, a: usize) -> Result<usize> {
    if !a.is_power_of_two() {
        return Err(Error::Platform);
    }
    Ok(add(n, a - 1)? & !(a - 1))
}
pub(super) fn arc<T>() -> Result<usize> {
    Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<T>())
        .map(|(l, _)| l.pad_to_align().size())
        .map_err(|_| Error::Arithmetic)
}
fn arc_slice<T>(n: usize) -> Result<usize> {
    let payload = Layout::array::<T>(n).map_err(|_| Error::Arithmetic)?;
    Layout::new::<[AtomicUsize; 2]>()
        .extend(payload)
        .map(|(l, _)| l.pad_to_align().size())
        .map_err(|_| Error::Arithmetic)
}
fn exact_vec<T>(n: usize) -> Result<usize> {
    mul(n, size_of::<T>())
}

/// Conditional source-policy arithmetic, never a generic stable Vec ABI claim.
/// Exact rust1.98.1 source/artifact qualification remains pending: Required::Std
/// prevents this arithmetic from becoming an admission token.
fn pushed_vec_cumulative<T>(n: usize) -> Result<usize> {
    if n == 0 || size_of::<T>() == 0 {
        return Ok(0);
    }
    let mut capacity = if size_of::<T>() == 1 {
        8
    } else if size_of::<T>() <= 1024 {
        4
    } else {
        1
    };
    let mut bytes = exact_vec::<T>(capacity)?;
    while capacity < n {
        capacity = mul(capacity, 2)?;
        bytes = add(bytes, exact_vec::<T>(capacity)?)?;
    }
    Ok(bytes)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Required {
    CentralConstructorAndDefaultRuleAllocationIdentities,
    ActualProviderNoLogicalPlanNoConstraintsAndRawSchema,
    ActualArtifactDfCommonSqlAndSqlparserStd,
    Std,
    PinnedStdBTreeNodeSourceAndFieldInventory,
    FixedTableNameSqlParserAndFormattingRequests,
    OptimizerFormattingAndLogSink,
    RecursiveProtectionFeatureAndStackRuntime,
    SourceOwnedFirstErrorAndUnwindLifetime,
}
pub(super) const REQUIRED: [Required; 9] = [
    Required::CentralConstructorAndDefaultRuleAllocationIdentities,
    Required::ActualProviderNoLogicalPlanNoConstraintsAndRawSchema,
    Required::ActualArtifactDfCommonSqlAndSqlparserStd,
    Required::Std,
    Required::PinnedStdBTreeNodeSourceAndFieldInventory,
    Required::FixedTableNameSqlParserAndFormattingRequests,
    Required::OptimizerFormattingAndLogSink,
    Required::RecursiveProtectionFeatureAndStackRuntime,
    Required::SourceOwnedFirstErrorAndUnwindLifetime,
];

/// Necessary borrowed zero-allocation guard, NOT constructor provenance. Rule
/// names cannot authenticate opaque modes or a foreign rule with the same name.
pub(super) fn borrowed_default_precheck(
    state: &datafusion::execution::context::SessionState,
) -> Result<()> {
    const LOGICAL: [&str; 26] = [
        "rewrite_set_comparison",
        "optimize_unions",
        "unions_to_filter",
        "simplify_expressions",
        "replace_distinct_aggregate",
        "eliminate_join",
        "decorrelate_predicate_subquery",
        "scalar_subquery_to_join",
        "decorrelate_lateral_join",
        "extract_equijoin_predicate",
        "eliminate_duplicated_expr",
        "eliminate_filter",
        "eliminate_cross_join",
        "eliminate_limit",
        "propagate_empty_relation",
        "filter_null_join_keys",
        "eliminate_outer_join",
        "push_down_limit",
        "push_down_filter",
        "eliminate_aggregate_distinct",
        "single_distinct_aggregation_to_group_by",
        "eliminate_group_by_constant",
        "common_sub_expression_eliminate",
        "extract_leaf_expressions",
        "push_down_leaf_projections",
        "optimize_projections",
    ];
    let options = state.config_options();
    let analyzer = state.analyzer();
    if !analyzer.function_rewrites().is_empty()
        || analyzer.rules.len() != 2
        || analyzer.rules[0].name() != "resolve_grouping_function"
        || analyzer.rules[1].name() != "type_coercion"
        || state.optimizers().len() != 26
        || state.physical_optimizers().len() != 21
        || state
            .optimizers()
            .iter()
            .zip(LOGICAL)
            .any(|(rule, name)| rule.name() != name)
        || options.optimizer.max_passes != 3
        || options.optimizer.skip_failed_rules
        || options.optimizer.expand_views_at_output
        || options.optimizer.enable_unions_to_filter
        || !options.optimizer.enable_leaf_expression_pushdown
    {
        return Err(Error::Pipeline);
    }
    Ok(())
}

/// Decoding the empty deny_unknown_fields private payload remains the native
/// caller's responsibility. One occurrence and NoDV/NoStats/source authority
/// are independently authenticated there. This borrowed inspector allocates 0.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Dimensions {
    pub fields: usize,
    pub name_bytes: usize,
    pub adds: usize,
    pub offset: u64,
    pub limit: u64,
    pub rows_needed: usize,
    pub initial_literals: usize,
}
impl Dimensions {
    pub(super) fn inspect(schema: &Schema, adds: usize, offset: u64, limit: u64) -> Result<Self> {
        if size_of::<usize>() != 8 || !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            return Err(Error::Platform);
        }
        if offset > (1_u64 << 53) - 1 || !(1..=100).contains(&limit) {
            return Err(Error::Window);
        }
        let rows_needed = usize::try_from(offset.checked_add(limit).ok_or(Error::Arithmetic)?)
            .map_err(|_| Error::Arithmetic)?;
        if !(1..=16).contains(&schema.fields().len()) || !(1..=16).contains(&adds) {
            return Err(Error::Shape);
        }
        // An empty Arrow 60 `Metadata` holds no map, so it owns no storage.
        if !schema.metadata().is_empty() {
            return Err(Error::Metadata);
        }
        let mut name_bytes = 0;
        for (i, field) in schema.fields().iter().enumerate() {
            if !matches!(
                field.data_type(),
                DataType::Boolean
                    | DataType::Int32
                    | DataType::Int64
                    | DataType::Utf8
                    | DataType::Binary
            ) {
                return Err(Error::Shape);
            }
            if !field.metadata().is_empty() {
                return Err(Error::Metadata);
            }
            if field.name().is_empty()
                || field.name().len() > 64
                || !field.name().is_ascii()
                || schema.fields()[..i]
                    .iter()
                    .any(|old| old.name() == field.name())
            {
                return Err(Error::Names);
            }
            name_bytes = add(name_bytes, field.name().len())?;
        }
        Ok(Self {
            fields: schema.fields().len(),
            name_bytes,
            adds,
            offset,
            limit,
            rows_needed,
            initial_literals: 1 + usize::from(offset != 0),
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Counts {
    pub passes_upper: usize,
    pub schema_callbacks_upper: usize,
    pub constraints_callbacks_upper: usize,
    pub get_logical_plan_callbacks: usize,
    pub provider_scan_callbacks: usize,
    pub filter_pushdown_callbacks: usize,
    pub builder_plan_arcs: usize,
    pub first_shared_scan_cow_arcs: usize,
    pub eliminate_join_child_arcs: usize,
    pub push_limit_child_arcs: usize,
    pub limit_expr_boxes: usize,
    pub qualified_schema_builds: usize,
    pub projected_schema_builds: usize,
    pub empty_schema_values_cold_upper: usize,
    pub df_schema_arcs_including_cold_empty_ref: usize,
    pub check_names_upper: usize,
    pub input_ref_vecs_upper: usize,
    pub simplify_literal_calls_upper: usize,
    pub extract_expression_vecs: usize,
}
pub(super) fn counts(d: Dimensions, debug_invariants: bool) -> Result<Counts> {
    // Pass0 installs scan.fetch and Some(all), pass1 repeats the same signature.
    // An earlier signature collision can only reduce work; it cannot add pass2.
    let p = 2;
    let debug_checks = if debug_invariants { mul(26, p)? } else { 0 };
    Ok(Counts {
        passes_upper: p,
        schema_callbacks_upper: add(2, mul(2, p)?)?,
        constraints_callbacks_upper: add(1, p)?,
        get_logical_plan_callbacks: 1,
        provider_scan_callbacks: 0,
        filter_pushdown_callbacks: 0,
        builder_plan_arcs: 3,
        first_shared_scan_cow_arcs: 1,
        eliminate_join_child_arcs: p,
        push_limit_child_arcs: p,
        limit_expr_boxes: add(mul(3, d.initial_literals)?, mul(2, p)?)?,
        qualified_schema_builds: add(2, p)?,
        projected_schema_builds: p,
        empty_schema_values_cold_upper: add(4, p)?,
        df_schema_arcs_including_cold_empty_ref: add(2, mul(3, p)?)?,
        check_names_upper: add(add(6, mul(2, p)?)?, debug_checks)?,
        input_ref_vecs_upper: add(add(12, mul(12, p)?)?, mul(3, debug_checks)?)?,
        simplify_literal_calls_upper: add(d.initial_literals, 2)?,
        extract_expression_vecs: mul(2, p)?,
    })
}

/// Exact pinned hashbrown0.17.1 raw::capacity_to_buckets/TableLayout arithmetic.
/// Group is neon::uint8x8_t on arm64 and is 8 bytes, not 16. Public whole entry
/// Layouts are supplied, including tuple padding; no final pad is requested.
pub(super) fn hashbrown_017_bytes(n: usize, item: Layout) -> Result<usize> {
    let group = 8;
    if !cfg!(all(
        target_os = "macos",
        target_arch = "aarch64",
        target_pointer_width = "64"
    )) {
        return Err(Error::Platform);
    }
    if n == 0 {
        return Ok(0);
    }
    let buckets = if n < 15 {
        let minimum = if item.size() <= 1 { 7 } else { 3 };
        let n = n.max(minimum);
        if n < 4 {
            4
        } else if n < 8 {
            8
        } else {
            16
        }
    } else {
        (mul(n, 8)? / 7)
            .checked_next_power_of_two()
            .ok_or(Error::Arithmetic)?
    };
    sum([
        align_up(mul(buckets, item.size())?, item.align().max(group))?,
        buckets,
        group,
    ])
}

/// CONDITIONAL whole-logical diagnostic families with cumulative counts.
/// These primarily describe central engine work, not native source P debits.
/// There is no complete total method; unknown diagnostic terms are not zero.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Parts {
    pub table_name_parser: ParserParts,
    pub table_source_arc: usize,
    pub builder_plan_arcs: usize,
    pub analyzer_first_scan_cow_arc: usize,
    pub eliminate_join_child_arcs: usize,
    pub push_limit_child_arcs: usize,
    pub literal_expr_boxes: usize,
    pub qualified_schema_arcs: usize,
    pub qualified_schema_qualifiers: usize,
    pub merge_schema_qualifier_clones: usize,
    pub analyzer_scan_merge_field_and_qualifier_growth: usize,
    pub analyzer_scan_merge_fields_arc: usize,
    pub analyzer_scan_merge_schema_arc: usize,
    pub projection_tuple_vectors: usize,
    pub projection_unzip_vector_growth: usize,
    pub projection_fields_arcs: usize,
    pub projection_schema_arcs: usize,
    pub df_schema_arcs: usize,
    pub empty_schema_and_fields_arcs_cold: usize,
    pub optimize_required_indices: usize,
    pub optimize_project_expression_vectors: usize,
    pub optimize_project_expression_name_clones: usize,
    pub simplify_literal_alias_generator_arcs: usize,
    pub simplify_literal_boolean_stack_growth: usize,
    pub extract_expression_vectors: usize,
    pub input_reference_vectors: usize,
    pub previous_signature_set: usize,
    pub eliminate_join_live_column_sets: usize,
    pub schema_name_check_btrees: usize,
    pub unconditional_optimizer_description_formats: usize,
}
impl Parts {
    pub(super) fn conditional_covered_families_sum(self) -> Result<usize> {
        // No SessionState Box/maps/rules, no initial provider schema owner,
        // no physical operators, FSC, metrics, source stats, frame or reader.
        sum([
            self.table_name_parser.conditional_sum()?,
            self.table_source_arc,
            self.builder_plan_arcs,
            self.analyzer_first_scan_cow_arc,
            self.eliminate_join_child_arcs,
            self.push_limit_child_arcs,
            self.literal_expr_boxes,
            self.qualified_schema_arcs,
            self.qualified_schema_qualifiers,
            self.merge_schema_qualifier_clones,
            self.analyzer_scan_merge_field_and_qualifier_growth,
            self.analyzer_scan_merge_fields_arc,
            self.analyzer_scan_merge_schema_arc,
            self.projection_tuple_vectors,
            self.projection_unzip_vector_growth,
            self.projection_fields_arcs,
            self.projection_schema_arcs,
            self.df_schema_arcs,
            self.empty_schema_and_fields_arcs_cold,
            self.optimize_required_indices,
            self.optimize_project_expression_vectors,
            self.optimize_project_expression_name_clones,
            self.simplify_literal_alias_generator_arcs,
            self.simplify_literal_boolean_stack_growth,
            self.extract_expression_vectors,
            self.input_reference_vectors,
            self.previous_signature_set,
            self.eliminate_join_live_column_sets,
            self.schema_name_check_btrees,
            self.unconditional_optimizer_description_formats,
        ])
    }
}

/// Fixed SQL-feature parser path for the actual UNNAMED_TABLE "?table?".
/// Tokenizer produces Placeholder("?"), Word("table"), Placeholder("?").
/// parse_multipart_identifier clones the first token and returns its owning
/// error, converted to one boxed ParserError and swallowed by unwrap_or_default.
/// This conditional standard-library capacity derivation is NOT an executed
/// observation, and cannot qualify the actual DF-common/sqlparser features.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct ParserParts {
    pub recursion_counter_rc: usize,
    pub token_vector: usize,
    pub question_token_strings: usize,
    pub word_string_and_suffix_temporary: usize,
    pub first_token_string_clone: usize,
    pub owning_parser_error_string: usize,
    pub owning_parser_error_box: usize,
    pub fallback_table_name_arc_str: usize,
}
impl ParserParts {
    pub(super) fn conditional_sum(self) -> Result<usize> {
        sum([
            self.recursion_counter_rc,
            self.token_vector,
            self.question_token_strings,
            self.word_string_and_suffix_temporary,
            self.first_token_string_clone,
            self.owning_parser_error_string,
            self.owning_parser_error_box,
            self.fallback_table_name_arc_str,
        ])
    }
}
pub(super) fn conditional_parser_parts() -> Result<ParserParts> {
    use datafusion::sql::sqlparser::parser::ParserError;
    use datafusion::sql::sqlparser::tokenizer::TokenWithSpan;
    let rc = Layout::new::<[Cell<usize>; 2]>()
        .extend(Layout::new::<Cell<usize>>())
        .map(|(l, _)| l.pad_to_align().size())
        .map_err(|_| Error::Arithmetic)?;
    Ok(ParserParts {
        recursion_counter_rc: rc,
        token_vector: pushed_vec_cumulative::<TokenWithSpan>(3)?,
        // format!("?{s}"): s is empty, literal bytes1, source capacity2.
        question_token_strings: mul(2, mul(2, "?".len())?)?,
        // char-array collect reserves1 -> min byte capacity8; suffix "able"
        // is a separate push-grown String8, then appended without growing word.
        word_string_and_suffix_temporary: mul(2, pushed_vec_cumulative::<u8>(1)?)?,
        first_token_string_clone: "?".len(),
        // The full 33-byte error fits source fmt estimated capacity2*32=64.
        owning_parser_error_string: mul(2, "Unexpected token in identifier: ".len())?,
        owning_parser_error_box: size_of::<ParserError>(),
        fallback_table_name_arc_str: arc_slice::<u8>("?table?".len())?,
    })
}

/// Source-complete field-order-independent upper for selected B=6 BTree nodes.
/// It does NOT mirror the compiler's private LeafNode ABI. Every complete field
/// is rounded to common alignment before addition, so every legal field order
/// fits. n<=11 needs one leaf; n12..16 needs two leaves + one internal root;
/// insertion can't split a second leaf before17 keys. No copied names/strings.
/// The selected Rust1.98.1 BTree source still has to prove these exact fields,
/// B value, split/allocate algorithm and lack of other allocating storage.
pub(super) fn conditional_name_check_bytes(n: usize) -> Result<usize> {
    if !(1..=16).contains(&n) {
        return Err(Error::Shape);
    }
    let key = Layout::new::<(&TableReference, &String)>();
    let common = key.align().max(align_of::<usize>());
    let leaf = sum([
        align_up(size_of::<usize>(), common)?,
        align_up(size_of::<u16>(), common)?,
        align_up(size_of::<u16>(), common)?,
        align_up(mul(11, key.size())?, common)?,
    ])?;
    if n <= 11 {
        return Ok(leaf);
    }
    let internal = add(leaf, mul(12, size_of::<usize>())?)?;
    add(mul(2, leaf)?, internal)
}

pub(super) fn conditional_parts(d: Dimensions, debug_invariants: bool) -> Result<(Counts, Parts)> {
    let c = counts(d, debug_invariants)?;
    let p = c.passes_upper;
    let n = d.fields;
    let qualifiers = exact_vec::<Option<TableReference>>(n)?;
    // merge_schema on a single child clones only qualifiers and empty FDs;
    // Arrow Schema/Fields/Field/name metadata owners remain Arc-shared.
    let merge_clone_count = add(1, mul(2, p)?)?;
    let growth_fields = pushed_vec_cumulative::<Arc<Field>>(n)?;
    let growth_qualifiers = pushed_vec_cumulative::<Option<TableReference>>(n)?;
    // These are source-private inline wrappers: ReqIndices = Vec<usize>+bool.
    // No Layout equality is asserted. Every valid Rust field order fits this
    // checked common-alignment upper. Its collection backing remains Std-gated.
    let req_index_slot = align_up(
        add(size_of::<Vec<usize>>(), align_of::<Vec<usize>>())?,
        align_of::<Vec<usize>>(),
    )?;
    let req_child_vec_upper = mul(4, req_index_slot)?;
    // LogicalPlanSignature's complete source fields are NonZeroUsize+u64;
    // these have identical 8-byte size/alignment in the admitted target.
    let signature = Layout::new::<(usize, u64)>();
    Ok((
        c,
        Parts {
            table_name_parser: conditional_parser_parts()?,
            table_source_arc: arc::<DefaultTableSource>()?,
            builder_plan_arcs: mul(c.builder_plan_arcs, arc::<LogicalPlan>()?)?,
            analyzer_first_scan_cow_arc: mul(c.first_shared_scan_cow_arcs, arc::<LogicalPlan>()?)?,
            eliminate_join_child_arcs: mul(c.eliminate_join_child_arcs, arc::<LogicalPlan>()?)?,
            push_limit_child_arcs: mul(c.push_limit_child_arcs, arc::<LogicalPlan>()?)?,
            literal_expr_boxes: mul(c.limit_expr_boxes, size_of::<Expr>())?,
            qualified_schema_arcs: mul(c.qualified_schema_builds, arc::<Schema>()?)?,
            qualified_schema_qualifiers: mul(c.qualified_schema_builds, qualifiers)?,
            merge_schema_qualifier_clones: mul(merge_clone_count, qualifiers)?,
            // Fresh destination Vec::extend also uses amortized reserve. The
            // same source-derived cumulative growth upper covers its request;
            // at 1..=3 fields it must pay four whole qualifier slots.
            analyzer_scan_merge_field_and_qualifier_growth: sum([
                growth_fields,
                growth_qualifiers,
                growth_qualifiers,
            ])?,
            analyzer_scan_merge_fields_arc: arc_slice::<Arc<Field>>(n)?,
            analyzer_scan_merge_schema_arc: arc::<Schema>()?,
            projection_tuple_vectors: mul(
                p,
                exact_vec::<(Option<TableReference>, Arc<Field>)>(n)?,
            )?,
            projection_unzip_vector_growth: mul(p, add(growth_fields, growth_qualifiers)?)?,
            projection_fields_arcs: mul(p, arc_slice::<Arc<Field>>(n)?)?,
            projection_schema_arcs: mul(p, arc::<Schema>()?)?,
            df_schema_arcs: mul(
                c.df_schema_arcs_including_cold_empty_ref,
                arc::<DFSchema>()?,
            )?,
            empty_schema_and_fields_arcs_cold: mul(
                c.empty_schema_values_cold_upper,
                add(arc::<Schema>()?, arc_slice::<Arc<Field>>(0)?)?,
            )?,
            optimize_required_indices: mul(
                p,
                add(mul(2, exact_vec::<usize>(n)?)?, req_child_vec_upper)?,
            )?,
            optimize_project_expression_vectors: mul(p, exact_vec::<Expr>(n)?)?,
            optimize_project_expression_name_clones: mul(p, d.name_bytes)?,
            simplify_literal_alias_generator_arcs: mul(
                c.simplify_literal_calls_upper,
                arc::<AliasGenerator>()?,
            )?,
            simplify_literal_boolean_stack_growth: mul(
                c.simplify_literal_calls_upper,
                pushed_vec_cumulative::<bool>(1)?,
            )?,
            extract_expression_vectors: mul(
                c.extract_expression_vecs,
                pushed_vec_cumulative::<Expr>(2)?,
            )?,
            input_reference_vectors: mul(c.input_ref_vecs_upper, exact_vec::<&LogicalPlan>(1)?)?,
            previous_signature_set: hashbrown_017_bytes(16, signature)?,
            eliminate_join_live_column_sets: mul(
                p,
                hashbrown_017_bytes(n, Layout::new::<usize>())?,
            )?,
            schema_name_check_btrees: mul(c.check_names_upper, conditional_name_check_bytes(n)?)?,
            // These format! arguments are evaluated even when no logger exists.
            // Per pass:2*(22+1) input capacity +2*(21+1) output capacity =90.
            unconditional_optimizer_description_formats: mul(
                p,
                mul(
                    2,
                    sum([
                        "Optimizer input (pass ".len(),
                        ")".len(),
                        "Optimized plan (pass ".len(),
                        ")".len(),
                    ])?,
                )?,
            )?,
        },
    ))
}

/// Preserve the historical incomplete whole-logical diagnostic result. This is
/// not an ordinary Query source-admission hook; production source P/W is admitted
/// at native provider/factory binding. There is no token, bypass or fixed margin.
pub(super) fn complete_component_quote(_: Dimensions) -> Result<usize> {
    Err(Error::Missing(
        Required::CentralConstructorAndDefaultRuleAllocationIdentities,
    ))
}
