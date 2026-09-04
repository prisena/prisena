// Licensed to the Apache Software Foundation (ASF) under one
// or more contributor license agreements.  See the NOTICE file
// distributed with this work for additional information
// regarding copyright ownership.  The ASF licenses this file
// to you under the Apache License, Version 2.0 (the
// "License"); you may not use this file except in compliance
// with the License.  You may obtain a copy of the License at
//
//   http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing,
// software distributed under the License is distributed on an
// "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY
// KIND, either express or implied.  See the License for the
// specific language governing permissions and limitations
// under the License.

//! Decoder for [`Block`]

use crate::errors::AvroError;
use crate::reader::vlq::VLQDecoder;

/// A file data block
///
/// <https://avro.apache.org/docs/1.11.1/specification/#object-container-files>
#[derive(Debug, Default)]
pub struct Block {
    /// The number of objects in this block
    pub count: usize,
    /// The serialized objects within this block
    pub data: Vec<u8>,
    /// The sync marker
    pub sync: [u8; 16],
}

/// A decoder for [`Block`]
#[derive(Debug)]
pub struct BlockDecoder {
    state: BlockDecoderState,
    in_progress: Block,
    vlq_decoder: VLQDecoder,
    bytes_remaining: usize,
    max_stored_bytes: usize,
}

#[derive(Debug)]
pub(crate) enum BlockDecoderState {
    Count,
    Size,
    Data,
    Sync,
    Finished,
}

impl Default for BlockDecoder {
    fn default() -> Self {
        Self {
            state: BlockDecoderState::Count,
            in_progress: Default::default(),
            vlq_decoder: Default::default(),
            bytes_remaining: 0,
            max_stored_bytes: usize::MAX,
        }
    }
}

impl BlockDecoder {
    pub(crate) fn with_max_stored_bytes(max_stored_bytes: usize) -> Self {
        Self {
            max_stored_bytes,
            ..Self::default()
        }
    }
    /// Parse [`Block`] from `buf`, returning the number of bytes read
    ///
    /// This method can be called multiple times with consecutive chunks of data, allowing
    /// integration with chunked IO systems like [`BufRead::fill_buf`]
    ///
    /// All errors should be considered fatal, and decoding aborted
    ///
    /// Once an entire [`Block`] has been decoded this method will not read any further
    /// input bytes, until [`Self::flush`] is called. Afterwards [`Self::decode`]
    /// can then be used again to read the next block, if any
    ///
    /// [`BufRead::fill_buf`]: std::io::BufRead::fill_buf
    pub fn decode(&mut self, mut buf: &[u8]) -> Result<usize, AvroError> {
        let max_read = buf.len();
        while !buf.is_empty() {
            match self.state {
                BlockDecoderState::Count => {
                    if let Some(c) = self.vlq_decoder.long(&mut buf) {
                        self.in_progress.count = c.try_into().map_err(|_| {
                            AvroError::ParseError(format!(
                                "Block count cannot be negative, got {c}"
                            ))
                        })?;

                        self.state = BlockDecoderState::Size;
                    }
                }
                BlockDecoderState::Size => {
                    if let Some(c) = self.vlq_decoder.long(&mut buf) {
                        self.bytes_remaining = c.try_into().map_err(|_| {
                            AvroError::ParseError(format!("Block size cannot be negative, got {c}"))
                        })?;

                        if self.bytes_remaining > self.max_stored_bytes {
                            return Err(AvroError::ParseError(
                                "Avro stored block exceeds caller limit".to_string(),
                            ));
                        }

                        self.in_progress.data.reserve(self.bytes_remaining);
                        self.state = BlockDecoderState::Data;
                    }
                }
                BlockDecoderState::Data => {
                    let to_read = self.bytes_remaining.min(buf.len());
                    self.in_progress.data.extend_from_slice(&buf[..to_read]);
                    buf = &buf[to_read..];
                    self.bytes_remaining -= to_read;
                    if self.bytes_remaining == 0 {
                        self.bytes_remaining = 16;
                        self.state = BlockDecoderState::Sync;
                    }
                }
                BlockDecoderState::Sync => {
                    let to_decode = buf.len().min(self.bytes_remaining);
                    let write = &mut self.in_progress.sync[16 - self.bytes_remaining..];
                    write[..to_decode].copy_from_slice(&buf[..to_decode]);
                    self.bytes_remaining -= to_decode;
                    buf = &buf[to_decode..];
                    if self.bytes_remaining == 0 {
                        self.state = BlockDecoderState::Finished;
                    }
                }
                BlockDecoderState::Finished => return Ok(max_read - buf.len()),
            }
        }
        Ok(max_read)
    }

    /// Flush this decoder returning the parsed [`Block`] if any
    pub fn flush(&mut self) -> Option<Block> {
        match self.state {
            BlockDecoderState::Finished => {
                self.state = BlockDecoderState::Count;
                Some(std::mem::take(&mut self.in_progress))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod checked_tests {
    use super::*;
    use crate::reader::ReaderBuilder;
    use arrow_array::Int64Array;
    use std::io::{BufReader, Cursor};

    #[test]
    fn stored_block_limit_is_checked_before_reservation() {
        // Zig-zag longs: count=1 => 2, stored size=5 => 10.
        let mut decoder = BlockDecoder::with_max_stored_bytes(4);
        let error = decoder.decode(&[2, 10]).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("stored block exceeds caller limit")
        );
    }

    fn sync_marker_container() -> (Vec<u8>, usize, usize) {
        let schema = br#"{"type":"record","name":"sync_regression","fields":[{"name":"value","type":"long"}]}"#;
        let marker: [u8; 16] = std::array::from_fn(|index| 0xa0 + index as u8);
        let mut bytes = b"Obj\x01".to_vec();
        // One metadata entry: avro.schema. Lengths use Avro's zig-zag long encoding.
        bytes.push(2);
        bytes.push(22);
        bytes.extend_from_slice(b"avro.schema");
        let mut length = (schema.len() as u64) << 1;
        while length >= 128 {
            bytes.push((length as u8 & 127) | 128);
            length >>= 7;
        }
        bytes.push(length as u8);
        bytes.extend_from_slice(schema);
        bytes.push(0);
        let header_sync = bytes.len();
        bytes.extend_from_slice(&marker);
        // One uncompressed long-valued record: count=1, size=1, value=7.
        bytes.extend_from_slice(&[2, 2, 14]);
        let block_sync = bytes.len();
        bytes.extend_from_slice(&marker);
        (bytes, header_sync, block_sync)
    }

    fn assert_sync_roundtrip(bytes: Vec<u8>, capacity: usize) {
        let input = BufReader::with_capacity(capacity, Cursor::new(bytes));
        let mut reader = ReaderBuilder::new()
            .with_batch_size(1)
            .build(input)
            .unwrap();
        let batch = reader.next().unwrap().unwrap();
        assert_eq!(batch.num_rows(), 1);
        let values = batch
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap();
        assert_eq!(values.value(0), 7);
        assert!(reader.next().is_none());
    }

    fn assert_sync_corruption_rejected(bytes: Vec<u8>, capacity: usize) {
        let input = BufReader::with_capacity(capacity, Cursor::new(bytes));
        let mut reader = ReaderBuilder::new().build(input).unwrap();
        let error = reader.next().unwrap().unwrap_err();
        assert!(error.to_string().contains("sync marker does not match"));
    }

    #[test]
    fn header_sync_marker_survives_every_split_and_rejects_corruption() {
        let (bytes, header_sync, _) = sync_marker_container();
        for split in 1..16 {
            let capacity = header_sync + split;
            assert_sync_roundtrip(bytes.clone(), capacity);
            let mut damaged = bytes.clone();
            damaged[header_sync + split - 1] ^= 0x80;
            assert_sync_corruption_rejected(damaged, capacity);
        }
    }

    #[test]
    fn block_sync_marker_survives_every_split_and_rejects_corruption() {
        let (bytes, _, block_sync) = sync_marker_container();
        for split in 1..16 {
            let capacity = block_sync + split;
            assert_sync_roundtrip(bytes.clone(), capacity);
            let mut damaged = bytes.clone();
            damaged[block_sync + split - 1] ^= 0x80;
            assert_sync_corruption_rejected(damaged, capacity);
        }
    }
}

#[cfg(feature = "async")]
impl BlockDecoder {
    pub(crate) fn state(&self) -> &BlockDecoderState {
        &self.state
    }

    pub(crate) fn bytes_remaining(&self) -> usize {
        self.bytes_remaining
    }
}
