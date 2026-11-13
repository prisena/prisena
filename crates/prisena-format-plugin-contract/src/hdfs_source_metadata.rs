//! Complete token-free retained content metadata, carried on a one-use native
//! metadata FD rather than inside a gRPC control message. This codec creates no
//! source, funding, descriptor or readiness authority. A caller pays the exact
//! frame before allocation and retains it while these immutable views are used.
use crate::hdfs_reader_source::{Block, content_fingerprint_iter, encoded_content_fingerprint};

pub const MAX_METADATA_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_BLOCKS: usize = crate::hdfs_reader_source::MAX_BLOCKS;
const MAX_POOL_BYTES: usize = 255;
const MAGIC: &[u8; 8] = b"PRHSM001";
const HEADER_BYTES: usize = 8 + 2 + 2 + 16;
const CONTENT_HEADER_BYTES: usize = 3 * 8 + 2;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Frame,
    Build,
    Version,
    Capacity,
    Content,
    Fingerprint,
}

/// Values borrowed from the actual immutable Host observation. No DN location,
/// service identity, token, credential or HDFS protocol request is encoded.
pub struct MetadataSpec<I> {
    pub file_id: u64,
    pub length: u64,
    pub modified: u64,
    pub blocks: I,
}
impl<'a, I: Clone + ExactSizeIterator<Item = Block<'a>>> MetadataSpec<I> {
    /// Pure exact byte requirement. This is not payment or source admission.
    pub fn encoded_len(&self) -> Result<usize, Error> {
        valid_header(self.file_id, self.length, self.modified, self.blocks.len())?;
        let mut total = HEADER_BYTES + CONTENT_HEADER_BYTES;
        let mut end = 0;
        let mut actual = 0;
        for block in self.blocks.clone().take(MAX_BLOCKS + 1) {
            actual += 1;
            valid_block(&block, end, self.length)?;
            end = end.checked_add(block.length).ok_or(Error::Content)?;
            total = total
                .checked_add(2 + block.pool.len() + 4 * 8)
                .filter(|n| *n <= MAX_METADATA_BYTES)
                .ok_or(Error::Capacity)?;
        }
        if actual != self.blocks.len() || end != self.length {
            return Err(Error::Content);
        }
        Ok(total)
    }

    pub fn fingerprint(&self) -> Result<[u8; 32], Error> {
        self.encoded_len()?;
        content_fingerprint_iter(
            self.file_id,
            self.length,
            self.modified,
            self.blocks.clone(),
        )
        .map_err(|_| Error::Content)
    }

    /// Encode only into the caller's already-paid exact extent. No allocation.
    pub fn encode<'out>(&self, output: &'out mut [u8]) -> Result<&'out [u8], Error> {
        let length = self.encoded_len()?;
        if output.len() != length || crate::BUILD_ID.len() != 16 {
            return Err(Error::Capacity);
        }
        let mut writer = Writer {
            bytes: output,
            position: 0,
        };
        writer.put(MAGIC)?;
        writer.put(&1u16.to_be_bytes())?;
        writer.put(&[0; 2])?;
        writer.put(crate::BUILD_ID.as_bytes())?;
        for value in [self.file_id, self.length, self.modified] {
            writer.put(&value.to_be_bytes())?;
        }
        writer.put(&(self.blocks.len() as u16).to_be_bytes())?;
        for block in self.blocks.clone().take(MAX_BLOCKS + 1) {
            writer.put(&(block.pool.len() as u16).to_be_bytes())?;
            writer.put(block.pool.as_bytes())?;
            for value in [block.id, block.generation, block.offset, block.length] {
                writer.put(&value.to_be_bytes())?;
            }
        }
        if writer.position != length {
            return Err(Error::Frame);
        }
        Ok(writer.bytes)
    }
}

/// Full immutable baseline borrowed from its original paid frame. The digest
/// is only correlation: equality below compares all canonical content values.
pub struct MetadataView<'a> {
    file_id: u64,
    length: u64,
    modified: u64,
    count: usize,
    blocks: &'a [u8],
    fingerprint: [u8; 32],
}
impl<'a> MetadataView<'a> {
    pub fn decode(bytes: &'a [u8], expected_fingerprint: &[u8; 32]) -> Result<Self, Error> {
        if bytes.len() > MAX_METADATA_BYTES {
            return Err(Error::Capacity);
        }
        let mut reader = Reader { bytes, position: 0 };
        if reader.take(8)? != MAGIC {
            return Err(Error::Frame);
        }
        if reader.u16()? != 1 || reader.take(2)? != [0; 2] {
            return Err(Error::Version);
        }
        if reader.take(16)? != crate::BUILD_ID.as_bytes() {
            return Err(Error::Build);
        }
        let witness_start = reader.position;
        let file_id = reader.u64()?;
        let length = reader.u64()?;
        let modified = reader.u64()?;
        let count = usize::from(reader.u16()?);
        valid_header(file_id, length, modified, count)?;
        let block_start = reader.position;
        let mut end = 0;
        for _ in 0..count {
            let block = reader.block()?;
            valid_block(&block, end, length)?;
            end = end.checked_add(block.length).ok_or(Error::Content)?;
        }
        if end != length || reader.position != bytes.len() {
            return Err(Error::Content);
        }
        let fingerprint = encoded_content_fingerprint(&bytes[witness_start..]);
        if &fingerprint != expected_fingerprint {
            return Err(Error::Fingerprint);
        }
        Ok(Self {
            file_id,
            length,
            modified,
            count,
            blocks: &bytes[block_start..],
            fingerprint,
        })
    }
    pub fn file_id(&self) -> u64 {
        self.file_id
    }
    pub fn length(&self) -> u64 {
        self.length
    }
    pub fn modified(&self) -> u64 {
        self.modified
    }
    pub fn block_count(&self) -> usize {
        self.count
    }
    pub fn fingerprint(&self) -> [u8; 32] {
        self.fingerprint
    }
    pub fn blocks(&self) -> impl Iterator<Item = Block<'a>> {
        let mut reader = Reader {
            bytes: self.blocks,
            position: 0,
        };
        (0..self.count).map(move |_| {
            reader
                .block()
                .expect("admitted immutable complete metadata")
        })
    }
    pub fn same_content(&self, other: &Self) -> bool {
        self.file_id == other.file_id
            && self.length == other.length
            && self.modified == other.modified
            && self.count == other.count
            && self.blocks == other.blocks
    }
}

fn valid_header(file_id: u64, length: u64, modified: u64, blocks: usize) -> Result<(), Error> {
    if file_id == 0
        || length > i64::MAX as u64
        || modified > i64::MAX as u64
        || blocks > MAX_BLOCKS
        || (length == 0) != (blocks == 0)
    {
        Err(Error::Content)
    } else {
        Ok(())
    }
}
fn valid_block(block: &Block<'_>, offset: u64, length: u64) -> Result<(), Error> {
    if block.pool.is_empty()
        || block.pool.len() > MAX_POOL_BYTES
        || block.pool.chars().any(char::is_control)
        || block.id == 0
        || block.generation == 0
        || block.offset != offset
        || block.length == 0
        || block
            .offset
            .checked_add(block.length)
            .is_none_or(|end| end > length)
    {
        Err(Error::Content)
    } else {
        Ok(())
    }
}
struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let end = self.position.checked_add(n).ok_or(Error::Frame)?;
        let value = self.bytes.get(self.position..end).ok_or(Error::Frame)?;
        self.position = end;
        Ok(value)
    }
    fn u16(&mut self) -> Result<u16, Error> {
        Ok(u16::from_be_bytes(
            self.take(2)?.try_into().map_err(|_| Error::Frame)?,
        ))
    }
    fn u64(&mut self) -> Result<u64, Error> {
        Ok(u64::from_be_bytes(
            self.take(8)?.try_into().map_err(|_| Error::Frame)?,
        ))
    }
    fn block(&mut self) -> Result<Block<'a>, Error> {
        let n = usize::from(self.u16()?);
        if n == 0 || n > MAX_POOL_BYTES {
            return Err(Error::Content);
        }
        let pool = std::str::from_utf8(self.take(n)?).map_err(|_| Error::Content)?;
        Ok(Block {
            pool,
            id: self.u64()?,
            generation: self.u64()?,
            offset: self.u64()?,
            length: self.u64()?,
        })
    }
}
struct Writer<'a> {
    bytes: &'a mut [u8],
    position: usize,
}
impl Writer<'_> {
    fn put(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let end = self.position.checked_add(bytes.len()).ok_or(Error::Frame)?;
        self.bytes
            .get_mut(self.position..end)
            .ok_or(Error::Frame)?
            .copy_from_slice(bytes);
        self.position = end;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hdfs_reader_source::content_fingerprint;
    fn blocks() -> [Block<'static>; 2] {
        [
            Block {
                pool: "BP-fixture",
                id: 1,
                generation: 2,
                offset: 0,
                length: 3,
            },
            Block {
                pool: "BP-fixture",
                id: 2,
                generation: 3,
                offset: 3,
                length: 5,
            },
        ]
    }
    fn frame(blocks: &[Block<'_>]) -> (Vec<u8>, [u8; 32]) {
        let spec = MetadataSpec {
            file_id: 7,
            length: 8,
            modified: 11,
            blocks: blocks.iter().copied(),
        };
        let mut bytes = vec![0; spec.encoded_len().unwrap()];
        spec.encode(&mut bytes).unwrap();
        (bytes, spec.fingerprint().unwrap())
    }
    #[test]
    fn complete_token_free_vector_round_trips_with_the_existing_reader_fingerprint() {
        let blocks = blocks();
        let (bytes, expected) = frame(&blocks);
        let view = MetadataView::decode(&bytes, &expected).unwrap();
        assert_eq!(view.file_id(), 7);
        assert_eq!(view.length(), 8);
        assert_eq!(view.modified(), 11);
        assert_eq!(view.blocks().collect::<Vec<_>>(), blocks);
        assert_eq!(
            view.fingerprint(),
            content_fingerprint(7, 8, 11, &blocks).unwrap()
        );
        assert!(view.same_content(&MetadataView::decode(&bytes, &expected).unwrap()));
    }
    #[test]
    fn every_incomplete_extent_and_unmatched_fingerprint_refuses() {
        let (bytes, expected) = frame(&blocks());
        for end in 0..bytes.len() {
            assert!(MetadataView::decode(&bytes[..end], &expected).is_err());
        }
        assert!(matches!(
            MetadataView::decode(&bytes, &[0; 32]),
            Err(Error::Fingerprint)
        ));
        let mut tail = bytes.clone();
        tail.push(0);
        assert!(MetadataView::decode(&tail, &expected).is_err());
        let mut foreign_build = bytes.clone();
        foreign_build[12] ^= 1;
        assert!(matches!(
            MetadataView::decode(&foreign_build, &expected),
            Err(Error::Build)
        ));
    }
    #[test]
    fn distinct_equal_sized_content_never_matches_the_retained_full_baseline() {
        let blocks = blocks();
        let (old, old_digest) = frame(&blocks);
        let mut changed = blocks;
        changed[1].generation += 1;
        let (new, new_digest) = frame(&changed);
        assert!(
            !MetadataView::decode(&old, &old_digest)
                .unwrap()
                .same_content(&MetadataView::decode(&new, &new_digest).unwrap())
        );
        assert!(MetadataView::decode(&new, &old_digest).is_err());
    }
    #[test]
    fn malformed_or_noncontiguous_vectors_refuse_before_encoding() {
        let mut blocks = blocks();
        blocks[1].offset += 1;
        assert!(
            MetadataSpec {
                file_id: 7,
                length: 8,
                modified: 11,
                blocks: blocks.iter().copied()
            }
            .encoded_len()
            .is_err()
        );
        blocks[1].offset = 3;
        blocks[1].pool = "bad\n";
        assert!(
            MetadataSpec {
                file_id: 7,
                length: 8,
                modified: 11,
                blocks: blocks.iter().copied()
            }
            .encoded_len()
            .is_err()
        );
        let empty = MetadataSpec {
            file_id: 7,
            length: 0,
            modified: 11,
            blocks: std::iter::empty::<Block<'_>>(),
        };
        let mut out = vec![0; empty.encoded_len().unwrap()];
        empty.encode(&mut out).unwrap();
        assert_eq!(
            MetadataView::decode(&out, &empty.fingerprint().unwrap())
                .unwrap()
                .block_count(),
            0
        );
    }
    #[test]
    fn non_ascii_control_pool_is_refused_before_encoding() {
        for control in ['\u{85}', '\u{9f}'] {
            let pool = format!("BP-{control}");
            let mut blocks = blocks();
            blocks[0].pool = &pool;
            let spec = MetadataSpec {
                file_id: 7,
                length: 8,
                modified: 11,
                blocks: blocks.iter().copied(),
            };
            assert!(
                matches!(spec.encoded_len(), Err(Error::Content)),
                "non-ASCII control must retain the existing Reader text contour"
            );
        }
    }

    #[test]
    fn non_ascii_control_pool_is_refused_when_decoding_raw_canonical_bytes() {
        for control in ['\u{85}', '\u{9f}'] {
            let pool = format!("BP-{control}");
            let mut blocks = blocks();
            blocks[0].pool = &pool;
            // An untrusted frame fixture deliberately bypasses the encoder.
            // The original fingerprint helper hashes canonical values without
            // asserting their text/source admission.
            let expected = content_fingerprint(7, 8, 11, &blocks).unwrap();
            let mut bytes = Vec::new();
            bytes.extend_from_slice(MAGIC);
            bytes.extend_from_slice(&1u16.to_be_bytes());
            bytes.extend_from_slice(&[0; 2]);
            bytes.extend_from_slice(crate::BUILD_ID.as_bytes());
            for value in [7u64, 8, 11] {
                bytes.extend_from_slice(&value.to_be_bytes());
            }
            bytes.extend_from_slice(&(blocks.len() as u16).to_be_bytes());
            for block in blocks {
                bytes.extend_from_slice(&(block.pool.len() as u16).to_be_bytes());
                bytes.extend_from_slice(block.pool.as_bytes());
                for value in [block.id, block.generation, block.offset, block.length] {
                    bytes.extend_from_slice(&value.to_be_bytes());
                }
            }
            assert!(
                matches!(MetadataView::decode(&bytes, &expected), Err(Error::Content)),
                "a matching digest cannot admit non-ASCII control characters"
            );
        }
    }

    #[test]
    fn finite_block_and_frame_limits_reject_before_unbounded_decode() {
        let blocks: Vec<_> = (0..MAX_BLOCKS)
            .map(|ordinal| Block {
                pool: "BP-边界",
                id: ordinal as u64 + 1,
                generation: 2,
                offset: ordinal as u64,
                length: 1,
            })
            .collect();
        let spec = MetadataSpec {
            file_id: 7,
            length: MAX_BLOCKS as u64,
            modified: 11,
            blocks: blocks.iter().copied(),
        };
        let mut bytes = vec![0; spec.encoded_len().unwrap()];
        spec.encode(&mut bytes).unwrap();
        let view = MetadataView::decode(&bytes, &spec.fingerprint().unwrap()).unwrap();
        assert_eq!(view.block_count(), MAX_BLOCKS);
        assert_eq!(
            view.blocks().last().unwrap().offset,
            (MAX_BLOCKS - 1) as u64
        );
        let too_many = blocks
            .iter()
            .copied()
            .chain(std::iter::once(Block {
                pool: "BP-边界",
                id: MAX_BLOCKS as u64 + 1,
                generation: 2,
                offset: MAX_BLOCKS as u64,
                length: 1,
            }))
            .collect::<Vec<_>>();
        assert!(
            MetadataSpec {
                file_id: 7,
                length: too_many.len() as u64,
                modified: 11,
                blocks: too_many.iter().copied()
            }
            .encoded_len()
            .is_err()
        );
        let oversized = vec![0; MAX_METADATA_BYTES + 1];
        assert!(matches!(
            MetadataView::decode(&oversized, &[0; 32]),
            Err(Error::Capacity)
        ));
    }
}
