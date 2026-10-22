//! Physical-only borrowed observations emitted by the one Compact walker.
use super::NodeKind;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SchemaRecord<'a> {
    pub name: Option<&'a str>,
    pub physical: Option<i32>,
    pub repetition: Option<i32>,
    pub children: Option<usize>,
    pub converted: Option<i32>,
    pub type_length: Option<i32>,
    pub scale: Option<i32>,
    pub precision: Option<i32>,
    pub field_id: Option<i32>,
    pub logical: Option<i16>,
    pub logical_scale: Option<i32>,
    pub logical_precision: Option<i32>,
    pub integer_width: Option<i8>,
    pub integer_signed: Option<bool>,
    pub time_unit: Option<i16>,
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RowRecord {
    pub first_chunk: usize,
    pub chunks: usize,
    pub rows: u64,
    pub byte_size: u64,
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ChunkRecord {
    pub physical: Option<i32>,
    pub codec: Option<i32>,
    pub values: u64,
    pub compressed: u64,
    pub uncompressed: u64,
    pub data_offset: u64,
    pub dictionary_offset: Option<u64>,
    pub file_offset: u64,
    pub path_start: usize,
    pub path_end: usize,
    pub metadata_seen: bool,
}
pub(crate) struct Capture<'a> {
    pub nodes: Vec<SchemaRecord<'a>>,
    pub rows: Vec<RowRecord>,
    pub chunks: Vec<ChunkRecord>,
    pub paths: Vec<&'a str>,
    pub file_rows: u64,
    pub version: i32,
    pub column_orders: Option<usize>,
    current_node: Option<usize>,
    current_chunk: Option<usize>,
}
impl<'a> Capture<'a> {
    /// Vectors must already have their complete admitted capacity. No callback
    /// in this sink grows them or allocates source strings.
    pub fn new(
        nodes: Vec<SchemaRecord<'a>>,
        rows: Vec<RowRecord>,
        chunks: Vec<ChunkRecord>,
        paths: Vec<&'a str>,
    ) -> Self {
        Self {
            nodes,
            rows,
            chunks,
            paths,
            file_rows: 0,
            version: 0,
            column_orders: None,
            current_node: None,
            current_chunk: None,
        }
    }
    pub(super) fn begin(&mut self, kind: NodeKind) -> bool {
        match kind {
            NodeKind::SchemaElement => {
                if self.nodes.len() == self.nodes.capacity() {
                    return false;
                }
                self.current_node = Some(self.nodes.len());
                self.nodes.push(SchemaRecord::default());
            }
            NodeKind::RowGroup => {
                if self.rows.len() == self.rows.capacity() {
                    return false;
                }
                self.rows.push(RowRecord {
                    first_chunk: self.chunks.len(),
                    ..RowRecord::default()
                });
            }
            NodeKind::ColumnChunk => {
                if self.chunks.len() == self.chunks.capacity() {
                    return false;
                }
                self.current_chunk = Some(self.chunks.len());
                self.chunks.push(ChunkRecord {
                    path_start: self.paths.len(),
                    path_end: self.paths.len(),
                    ..ChunkRecord::default()
                });
            }
            NodeKind::ColumnMetadata => {
                if let Some(i) = self.current_chunk {
                    self.chunks[i].metadata_seen = true;
                }
            }
            _ => {}
        }
        true
    }
    pub(super) fn end(&mut self, kind: NodeKind) {
        match kind {
            NodeKind::SchemaElement => self.current_node = None,
            NodeKind::ColumnChunk => self.current_chunk = None,
            NodeKind::RowGroup => {
                if let Some(row) = self.rows.last_mut() {
                    row.chunks = self.chunks.len() - row.first_chunk;
                }
            }
            _ => {}
        }
    }
    pub(super) fn field(&mut self, kind: NodeKind, id: i16) {
        if let Some(i) = self.current_node {
            match kind {
                NodeKind::LogicalType => self.nodes[i].logical = Some(id),
                NodeKind::TimeUnit => self.nodes[i].time_unit = Some(id),
                _ => {}
            }
        }
    }
    pub(super) fn number(&mut self, kind: NodeKind, id: i16, n: i64) {
        if let Some(i) = self.current_node {
            let node = &mut self.nodes[i];
            match (kind, id) {
                (NodeKind::SchemaElement, 1) => node.physical = Some(n as i32),
                (NodeKind::SchemaElement, 2) => node.type_length = Some(n as i32),
                (NodeKind::SchemaElement, 3) => node.repetition = Some(n as i32),
                (NodeKind::SchemaElement, 5) => node.children = Some(n as usize),
                (NodeKind::SchemaElement, 6) => node.converted = Some(n as i32),
                (NodeKind::SchemaElement, 7) => node.scale = Some(n as i32),
                (NodeKind::SchemaElement, 8) => node.precision = Some(n as i32),
                (NodeKind::SchemaElement, 9) => node.field_id = Some(n as i32),
                (NodeKind::Decimal, 1) => node.logical_scale = Some(n as i32),
                (NodeKind::Decimal, 2) => node.logical_precision = Some(n as i32),
                (NodeKind::Integer, 1) => node.integer_width = Some(n as i8),
                _ => {}
            }
        }
        if let Some(i) = self.current_chunk {
            let chunk = &mut self.chunks[i];
            match (kind, id) {
                (NodeKind::ColumnMetadata, 1) => chunk.physical = Some(n as i32),
                (NodeKind::ColumnMetadata, 4) => chunk.codec = Some(n as i32),
                (NodeKind::ColumnMetadata, 5) => chunk.values = n as u64,
                (NodeKind::ColumnMetadata, 6) => chunk.uncompressed = n as u64,
                (NodeKind::ColumnMetadata, 7) => chunk.compressed = n as u64,
                (NodeKind::ColumnMetadata, 9) => chunk.data_offset = n as u64,
                (NodeKind::ColumnMetadata, 11) => chunk.dictionary_offset = Some(n as u64),
                (NodeKind::ColumnChunk, 2) => chunk.file_offset = n as u64,
                _ => {}
            }
        }
        if matches!(kind, NodeKind::File) {
            match id {
                1 => self.version = n as i32,
                3 => self.file_rows = n as u64,
                _ => {}
            }
        }
        if let Some(row) = self.rows.last_mut() {
            match (kind, id) {
                (NodeKind::RowGroup, 2) => row.byte_size = n as u64,
                (NodeKind::RowGroup, 3) => row.rows = n as u64,
                _ => {}
            }
        }
    }
    pub(super) fn list(&mut self, kind: NodeKind, id: i16, count: usize) {
        if matches!(kind, NodeKind::File) && id == 7 {
            self.column_orders = Some(count);
        }
    }
    pub(super) fn boolean(&mut self, kind: NodeKind, id: i16, value: bool) {
        if matches!(kind, NodeKind::Integer)
            && id == 2
            && let Some(i) = self.current_node
        {
            self.nodes[i].integer_signed = Some(value);
        }
    }
    pub(super) fn text(&mut self, kind: NodeKind, id: i16, text: &'a str) -> bool {
        if matches!(kind, NodeKind::SchemaElement)
            && id == 4
            && let Some(i) = self.current_node
        {
            self.nodes[i].name = Some(text);
        }
        if matches!(kind, NodeKind::ColumnMetadata) && id == 3 {
            if self.paths.len() == self.paths.capacity() {
                return false;
            }
            self.paths.push(text);
            if let Some(i) = self.current_chunk {
                self.chunks[i].path_end = self.paths.len();
            }
        }
        true
    }
}
