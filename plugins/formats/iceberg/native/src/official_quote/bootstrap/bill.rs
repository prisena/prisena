//! Fixed regex-lite0.1.9 source request envelopes. No parser or private Rust
//! layout mirror is constructed. The admitted64-bit ABI/source/artifact gate
//! separately qualifies these source field-sum upper bounds.
use super::super::layout_math as m;
use super::BootstrapError;
use std::alloc::Layout;
use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PatternBill {
    pub construction: usize,
    pub cache_and_future_growth: usize,
    pub total: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FixedProcessBill {
    pub name: PatternBill,
    pub field: PatternBill,
    pub constructor_mutex: usize,
    pub total: usize,
}
impl From<m::Overflow> for BootstrapError {
    fn from(_: m::Overflow) -> Self {
        Self::Arithmetic
    }
}
fn add(a: usize, b: usize) -> Result<usize, BootstrapError> {
    Ok(m::add(a, b)?)
}
fn mul(a: usize, b: usize) -> Result<usize, BootstrapError> {
    Ok(m::mul(a, b)?)
}
fn sum(values: &[usize]) -> Result<usize, BootstrapError> {
    Ok(m::sum(values)?)
}
// Each source field is independently padded to the maximum admitted alignment.
// Reordering/niches cannot increase this upper on the fixed Rust64-bit ABI.
fn fields(values: &[Layout]) -> Result<usize, BootstrapError> {
    values
        .iter()
        .try_fold(0, |n, value| add(n, m::align(value.size(), 8)?))
}
fn vector_push_requests(n: usize, element: usize) -> Result<usize, BootstrapError> {
    if n == 0 || element == 0 {
        return Ok(0);
    }
    let mut capacity = if element == 1 {
        8
    } else if element <= 1024 {
        4
    } else {
        1
    };
    let mut paid = 0;
    loop {
        paid = add(paid, mul(capacity, element)?)?;
        if capacity >= n {
            return Ok(paid);
        }
        capacity = mul(capacity, 2)?;
    }
}
fn raw(size: usize) -> Result<Layout, BootstrapError> {
    Layout::from_size_align(size, 8).map_err(|_| BootstrapError::Arithmetic)
}
fn arc(size: usize) -> Result<usize, BootstrapError> {
    Ok(m::arc(raw(size)?)?)
}

/// Source inventory, not an opaque margin: State's largest variant contains
/// Vec + u32/bool; HirKind's largest contains Capture/Repetition fields. One
/// usize discriminant overbounds the seven/eight source enum alternatives.
fn state_upper() -> Result<usize, BootstrapError> {
    let range = fields(&[Layout::new::<u32>(), Layout::new::<Vec<(char, char)>>()])?;
    let split = fields(&[Layout::new::<Vec<u32>>(), Layout::new::<bool>()])?;
    let goto = fields(&[Layout::new::<u32>(), Layout::new::<Option<usize>>()])?;
    add(range.max(split).max(goto), Layout::new::<usize>().size())
}
fn hir_upper() -> Result<usize, BootstrapError> {
    let repetition = fields(&[
        Layout::new::<u32>(),
        Layout::new::<Option<u32>>(),
        Layout::new::<bool>(),
        Layout::new::<Box<()>>(),
    ])?;
    let capture = fields(&[
        Layout::new::<u32>(),
        Layout::new::<Option<Box<str>>>(),
        Layout::new::<Box<()>>(),
    ])?;
    let kind = add(
        repetition.max(capture).max(Layout::new::<Vec<()>>().size()),
        8,
    )?;
    add(
        kind,
        fields(&[
            Layout::new::<bool>(),
            Layout::new::<bool>(),
            Layout::new::<Option<usize>>(),
        ])?,
    )
}
fn nfa_upper() -> Result<usize, BootstrapError> {
    fields(&[
        Layout::new::<String>(),
        Layout::new::<Vec<()>>(),
        Layout::new::<u32>(),
        Layout::new::<bool>(),
        Layout::new::<bool>(),
        Layout::new::<Option<usize>>(),
        Layout::new::<HashMap<Arc<str>, u32>>(),
        Layout::new::<Vec<Option<Arc<str>>>>(),
        Layout::new::<usize>(),
    ])
}
fn cache_upper() -> Result<usize, BootstrapError> {
    // Cache.stack +2*(SparseSet(len,dense,sparse)+SlotTable(table,2 strides)).
    add(
        Layout::new::<Vec<()>>().size(),
        mul(
            2,
            fields(&[
                Layout::new::<usize>(),
                Layout::new::<Vec<u32>>(),
                Layout::new::<Vec<u32>>(),
                Layout::new::<Vec<Option<NonZeroUsize>>>(),
                Layout::new::<usize>(),
                Layout::new::<usize>(),
            ])?,
        )?,
    )
}
fn follow_upper() -> Result<usize, BootstrapError> {
    // Explore(u32) or RestoreCapture{u32,Option<repr-transparent NonZeroUsize>}.
    add(
        fields(&[Layout::new::<u32>(), Layout::new::<Option<NonZeroUsize>>()])?,
        8,
    )
}
fn pthread_mutex() -> Result<usize, BootstrapError> {
    // Exact Darwin64 ABI __darwin_pthread_mutex_t: long signature +56 opaque
    // bytes. Rust1.98 pal::Mutex contains only UnsafeCell of this C type.
    fields(&[Layout::new::<i64>(), Layout::new::<[u8; 56]>()])
}
struct PatternSource {
    pattern_bytes: usize,
    groups: usize,
    hir_nodes: usize,
    parse_calls: usize,
    boxes: usize,
    classes: usize,
    states: usize,
    splits: usize,
    named: bool,
}
fn pattern(source: PatternSource) -> Result<PatternBill, BootstrapError> {
    let PatternSource {
        pattern_bytes,
        groups,
        hir_nodes,
        parse_calls,
        boxes,
        classes,
        states,
        splits,
        named,
    } = source;
    let hir = hir_upper()?;
    let state = state_upper()?;
    // Each parse_inner has one <=4-child concat and one single alternative;
    // classes canonicalize3/4 source ranges by appending into capacity8, plus
    // one temporary singleton '_' range per class. Fixed source has no fold,
    // negation, counted repetition, alternation or parser error path.
    let hir_build = sum(&[
        mul(boxes, hir)?,
        mul(mul(parse_calls, 8)?, hir)?,
        mul(classes, mul(13, Layout::new::<(char, char)>().size())?)?,
    ])?;
    // Hir::Drop uses one work Vec with <=hir_nodes live entries. Exact-size
    // initial1 and later geometric/extend growth sum to <=4*node count.
    let hir_drop = mul(mul(4, hir_nodes)?, hir)?;
    let names = if named {
        sum(&[
            26,
            vector_push_requests(2, Layout::new::<String>().size())?,
            m::hash(2, Layout::new::<(Arc<str>, u32)>())?,
            m::arc(Layout::array::<u8>(9).map_err(|_| BootstrapError::Arithmetic)?)?,
            m::arc(Layout::array::<u8>(4).map_err(|_| BootstrapError::Arithmetic)?)?,
        ])?
    } else {
        0
    };
    let nfa = sum(&[
        vector_push_requests(states, state)?,
        vector_push_requests(groups, Layout::new::<Option<Arc<str>>>().size())?,
        mul(classes / 2, mul(7, Layout::new::<(char, char)>().size())?)?,
        mul(
            splits,
            vector_push_requests(2, Layout::new::<u32>().size())?,
        )?,
        arc(nfa_upper()?)?,
        Layout::new::<Arc<()>>().size(),
    ])?;
    let construction = sum(&[mul(2, pattern_bytes)?, hir_build, hir_drop, names, nfa])?;
    let frames = add(mul(2, states)?, 1)?;
    let cache_and_future_growth = sum(&[
        cache_upper()?,
        mul(mul(4, states)?, Layout::new::<u32>().size())?,
        mul(
            mul(2, add(states, 1)?)?,
            mul(
                mul(2, groups)?,
                Layout::new::<Option<NonZeroUsize>>().size(),
            )?,
        )?,
        vector_push_requests(frames, follow_upper()?)?,
        vector_push_requests(1, Layout::new::<Box<()>>().size())?,
        pthread_mutex()?,
    ])?;
    Ok(PatternBill {
        construction,
        cache_and_future_growth,
        total: add(construction, cache_and_future_growth)?,
    })
}
/// Pure fixed source bill. Actual source/artifact gates remain mandatory; this
/// names no arbitrary pattern and creates no Schema, Regex, cache or payment.
pub fn fixed_process_bill() -> Result<FixedProcessBill, BootstrapError> {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64"))
        || Layout::new::<usize>().size() != 8
        || Layout::new::<Vec<usize>>().size() != 24
        || Layout::new::<Option<NonZeroUsize>>().size() != 8
    {
        return Err(BootstrapError::Profile);
    }
    // Name:26HIR nodes,11 boxes,6 parses,6 classes,31NFA states,6 splits.
    // Field:6HIR nodes,1 box,1 parse,2 classes,8NFA states,1 split.
    let name = pattern(PatternSource {
        pattern_bytes: 106,
        groups: 6,
        hir_nodes: 26,
        parse_calls: 6,
        boxes: 11,
        classes: 6,
        states: 31,
        splits: 6,
        named: true,
    })?;
    let field = pattern(PatternSource {
        pattern_bytes: super::FIELD_PATTERN.len(),
        groups: 1,
        hir_nodes: 6,
        parse_calls: 1,
        boxes: 1,
        classes: 2,
        states: 8,
        splits: 1,
        named: false,
    })?;
    let constructor_mutex = pthread_mutex()?;
    Ok(FixedProcessBill {
        name,
        field,
        constructor_mutex,
        total: sum(&[name.total, field.total, constructor_mutex])?,
    })
}
