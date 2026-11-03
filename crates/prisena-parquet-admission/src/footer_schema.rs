//! Zero-allocation flattened-schema admission and constructor request counts.
//! This is not metadata/row authority and does not admit logical normalization.
use super::NodeKind;

pub const MAX_METADATA_SCHEMA_DEPTH: usize = 32;

/// Actual wire schema geometry needed BEFORE the selected Type and descriptor
/// constructors run. Bytes/counts are not a metadata allocation measurement.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FooterSchemaStats {
    pub nodes: usize,
    pub leaves: usize,
    pub groups: usize,
    pub child_slots: usize,
    pub name_bytes: usize,
    /// Maximum path depth excluding the message root.
    pub max_depth: usize,
    /// Sum of component counts over all leaf descriptor paths, excluding root.
    pub leaf_path_components: usize,
    /// Sum max(path depth,4) for the selected new-Vec+extend String paths.
    /// This source capacity count is separate from logical component count.
    pub leaf_path_capacity_slots: usize,
    /// Sum of UTF-8 bytes over all copied leaf-path components, excluding root.
    pub leaf_path_name_bytes: usize,
    /// Text owned by Geometry/Geography logical annotations before Type builds.
    pub logical_text_bytes: usize,
}
#[derive(Clone, Copy, Default)]
struct Frame {
    remaining: usize,
    path_name_bytes: usize,
}
#[derive(Clone, Copy, Default)]
struct Node {
    physical: Option<i64>,
    repetition: Option<i64>,
    children: Option<usize>,
    name_bytes: usize,
}
pub(super) struct SchemaTracker {
    stats: FooterSchemaStats,
    declared: Option<usize>,
    frames: [Frame; MAX_METADATA_SCHEMA_DEPTH + 1],
    depth: usize,
    node: Node,
    failed: bool,
}
impl SchemaTracker {
    pub fn new() -> Self {
        Self {
            stats: FooterSchemaStats::default(),
            declared: None,
            frames: [Frame::default(); MAX_METADATA_SCHEMA_DEPTH + 1],
            depth: 0,
            node: Node::default(),
            failed: false,
        }
    }
    pub fn begin(&mut self, kind: NodeKind) {
        if matches!(kind, NodeKind::SchemaElement) {
            self.node = Node::default();
        }
    }
    pub fn list(&mut self, kind: NodeKind, id: i16, count: usize) {
        if matches!(kind, NodeKind::File)
            && id == 2
            && (self.declared.replace(count).is_some() || count == 0)
        {
            self.failed = true;
        }
    }
    pub fn number(&mut self, kind: NodeKind, id: i16, value: i64) {
        if matches!(kind, NodeKind::SchemaElement) {
            match id {
                1 => self.node.physical = Some(value),
                3 => self.node.repetition = Some(value),
                5 => match usize::try_from(value) {
                    Ok(value) => self.node.children = Some(value),
                    Err(_) => self.failed = true,
                },
                _ => {}
            }
        }
    }
    pub fn text(&mut self, kind: NodeKind, id: i16, bytes: usize) {
        if matches!(kind, NodeKind::SchemaElement) && id == 4 {
            self.node.name_bytes = bytes;
        }
        if matches!(kind, NodeKind::Geometry | NodeKind::Geography) && id == 1 {
            match self.stats.logical_text_bytes.checked_add(bytes) {
                Some(total) => self.stats.logical_text_bytes = total,
                None => self.failed = true,
            }
        }
    }
    pub fn end(&mut self, kind: NodeKind) -> bool {
        if !matches!(kind, NodeKind::SchemaElement) {
            return !self.failed;
        }
        if self.failed || self.element().is_none() {
            self.failed = true;
        }
        !self.failed
    }
    fn element(&mut self) -> Option<()> {
        let declared = self.declared?;
        if self.stats.nodes >= declared {
            return None;
        }
        while self.depth > 0 && self.frames[self.depth - 1].remaining == 0 {
            self.depth -= 1;
        }
        let root = self.stats.nodes == 0;
        if root {
            if self.depth != 0 || self.node.physical.is_some() {
                return None;
            }
        } else {
            if self.depth == 0 || !matches!(self.node.repetition, Some(0..=2)) {
                return None;
            }
            self.frames[self.depth - 1].remaining -= 1;
        }
        let depth = self.depth;
        if depth > MAX_METADATA_SCHEMA_DEPTH {
            return None;
        }
        let path_bytes = if root {
            0
        } else {
            self.frames[depth - 1]
                .path_name_bytes
                .checked_add(self.node.name_bytes)?
        };
        let children = self.node.children.unwrap_or(0);
        if self.node.physical.is_some() {
            if !matches!(self.node.physical, Some(0..=7)) || children != 0 {
                return None;
            }
            self.stats.leaves = self.stats.leaves.checked_add(1)?;
            self.stats.leaf_path_components = self.stats.leaf_path_components.checked_add(depth)?;
            self.stats.leaf_path_capacity_slots = self
                .stats
                .leaf_path_capacity_slots
                .checked_add(depth.max(4))?;
            self.stats.leaf_path_name_bytes =
                self.stats.leaf_path_name_bytes.checked_add(path_bytes)?;
        } else {
            self.stats.groups = self.stats.groups.checked_add(1)?;
            self.stats.child_slots = self.stats.child_slots.checked_add(children)?;
            if self.stats.child_slots > declared - 1 {
                return None;
            }
            if children != 0 {
                if self.depth == self.frames.len() {
                    return None;
                }
                self.frames[self.depth] = Frame {
                    remaining: children,
                    path_name_bytes: path_bytes,
                };
                self.depth += 1;
            }
        }
        self.stats.nodes += 1;
        self.stats.name_bytes = self.stats.name_bytes.checked_add(self.node.name_bytes)?;
        self.stats.max_depth = self.stats.max_depth.max(depth);
        Some(())
    }
    pub fn completed(&self) -> Option<FooterSchemaStats> {
        if self.failed
            || self.declared != Some(self.stats.nodes)
            || self.stats.child_slots != self.stats.nodes.checked_sub(1)?
            || self.frames[..self.depth]
                .iter()
                .any(|frame| frame.remaining != 0)
        {
            return None;
        }
        Some(self.stats)
    }
    pub fn finish(self) -> Option<FooterSchemaStats> {
        self.completed()
    }
}

#[cfg(test)]
#[path = "footer_schema/tests.rs"]
mod tests;
