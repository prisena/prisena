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

use crate::errors::AvroError;
use crate::reader::DecodeCheckpoint;
use arrow_schema::ArrowError;
#[cfg(any(
    feature = "deflate",
    feature = "zstd",
    feature = "bzip2",
    feature = "xz"
))]
use std::io::{Read, Write};

/// The metadata key used for storing the JSON encoded [`CompressionCodec`]
pub const CODEC_METADATA_KEY: &str = "avro.codec";

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
/// Supported compression codecs for Avro data
///
/// Avro supports multiple compression formats for data blocks.
/// This enum represents the compression codecs available in this implementation.
pub enum CompressionCodec {
    /// Deflate compression (RFC 1951)
    Deflate,
    /// Snappy compression
    Snappy,
    /// ZStandard compression
    ZStandard,
    /// Bzip2 compression
    Bzip2,
    /// Xz compression
    Xz,
}

impl CompressionCodec {
    /// Decode one already admitted OCF payload under the same output/workspace
    /// bounds and cooperative checkpoints as the checked synchronous reader.
    /// The caller owns stored-byte/source admission and repeated sync validation.
    pub fn decompress_block(
        &self,
        block: &[u8],
        max_output_bytes: usize,
        checkpoint: impl Fn() -> Result<(), String> + Send + Sync + 'static,
    ) -> Result<Vec<u8>, AvroError> {
        self.decompress_with_limit(
            block,
            max_output_bytes,
            Some(&DecodeCheckpoint::new(checkpoint)),
        )
    }

    pub(crate) fn decompress_with_limit(
        &self,
        block: &[u8],
        max_output_bytes: usize,
        checkpoint: Option<&DecodeCheckpoint>,
    ) -> Result<Vec<u8>, AvroError> {
        if let Some(checkpoint) = checkpoint {
            checkpoint.check()?;
        }
        if matches!(self, CompressionCodec::Snappy) && block.len() < 4 {
            return Err(AvroError::ParseError(
                "Snappy block is shorter than its four-byte checksum".to_string(),
            ));
        }
        let decoded: Vec<u8> = match self {
            #[cfg(feature = "deflate")]
            CompressionCodec::Deflate => read_bounded(
                flate2::read::DeflateDecoder::new(block),
                max_output_bytes,
                checkpoint,
            ),
            #[cfg(not(feature = "deflate"))]
            CompressionCodec::Deflate => Err(AvroError::ParseError(
                "Deflate codec requires deflate feature".to_string(),
            )),
            #[cfg(feature = "snappy")]
            CompressionCodec::Snappy => {
                let crc = &block[block.len() - 4..];
                let block = &block[..block.len() - 4];
                let decoded_len = snap::raw::decompress_len(block)
                    .map_err(|e| AvroError::External(Box::new(e)))?;
                if decoded_len > max_output_bytes {
                    return Err(AvroError::ParseError(
                        "Avro decompressed block exceeds caller limit".to_string(),
                    ));
                }
                let decoded = snap::raw::Decoder::new()
                    .decompress_vec(block)
                    .map_err(|e| AvroError::External(Box::new(e)))?;
                let checksum = crc::Crc::<u32>::new(&crc::CRC_32_ISO_HDLC).checksum(&decoded);
                let expected: [u8; 4] = crc.try_into().map_err(|_| {
                    AvroError::ParseError("Invalid Snappy checksum extent".to_string())
                })?;
                if checksum != u32::from_be_bytes(expected) {
                    return Err(AvroError::ParseError("Snappy CRC mismatch".to_string()));
                }
                Ok(decoded)
            }
            #[cfg(not(feature = "snappy"))]
            CompressionCodec::Snappy => Err(AvroError::ParseError(
                "Snappy codec requires snappy feature".to_string(),
            )),
            #[cfg(feature = "zstd")]
            CompressionCodec::ZStandard => {
                let mut decoder = zstd::Decoder::with_buffer(block)?;
                decoder.window_log_max(23)?;
                read_bounded(decoder, max_output_bytes, checkpoint)
            }
            #[cfg(not(feature = "zstd"))]
            CompressionCodec::ZStandard => Err(AvroError::ParseError(
                "ZStandard codec requires zstd feature".to_string(),
            )),
            #[cfg(feature = "bzip2")]
            CompressionCodec::Bzip2 => read_bounded(
                bzip2::read::BzDecoder::new(block),
                max_output_bytes,
                checkpoint,
            ),
            #[cfg(not(feature = "bzip2"))]
            CompressionCodec::Bzip2 => Err(AvroError::ParseError(
                "Bzip2 codec requires bzip2 feature".to_string(),
            )),
            #[cfg(feature = "xz")]
            CompressionCodec::Xz => {
                let stream = xz::stream::Stream::new_stream_decoder(64 * 1024 * 1024, 0)
                    .map_err(|e| AvroError::External(Box::new(e)))?;
                read_bounded(
                    xz::read::XzDecoder::new_stream(block, stream),
                    max_output_bytes,
                    checkpoint,
                )
            }
            #[cfg(not(feature = "xz"))]
            CompressionCodec::Xz => Err(AvroError::ParseError(
                "XZ codec requires xz feature".to_string(),
            )),
        }?;
        if decoded.len() > max_output_bytes {
            return Err(AvroError::ParseError(
                "Avro decompressed block exceeds caller limit".to_string(),
            ));
        }
        if let Some(checkpoint) = checkpoint {
            checkpoint.check()?;
        }
        Ok(decoded)
    }

    #[cfg(feature = "async")]
    pub(crate) fn decompress(&self, block: &[u8]) -> Result<Vec<u8>, AvroError> {
        self.decompress_with_limit(block, usize::MAX, None)
    }

    #[allow(unused_variables)]
    pub(crate) fn compress(&self, data: &[u8]) -> Result<Vec<u8>, ArrowError> {
        match self {
            #[cfg(feature = "deflate")]
            CompressionCodec::Deflate => {
                let mut encoder =
                    flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
                encoder.write_all(data)?;
                let compressed = encoder.finish()?;
                Ok(compressed)
            }
            #[cfg(not(feature = "deflate"))]
            CompressionCodec::Deflate => Err(ArrowError::ParseError(
                "Deflate codec requires deflate feature".to_string(),
            )),

            #[cfg(feature = "snappy")]
            CompressionCodec::Snappy => {
                let mut encoder = snap::raw::Encoder::new();
                // Allocate and compress in one step for efficiency
                let mut compressed = encoder
                    .compress_vec(data)
                    .map_err(|e| ArrowError::ExternalError(Box::new(e)))?;
                // Compute CRC32 (ISO‑HDLC poly) of **uncompressed** data
                let crc_val = crc::Crc::<u32>::new(&crc::CRC_32_ISO_HDLC).checksum(data);
                compressed.extend_from_slice(&crc_val.to_be_bytes());
                Ok(compressed)
            }
            #[cfg(not(feature = "snappy"))]
            CompressionCodec::Snappy => Err(ArrowError::ParseError(
                "Snappy codec requires snappy feature".to_string(),
            )),

            #[cfg(feature = "zstd")]
            CompressionCodec::ZStandard => {
                let mut encoder = zstd::Encoder::new(Vec::new(), 0)
                    .map_err(|e| ArrowError::ExternalError(Box::new(e)))?;
                encoder.write_all(data)?;
                let compressed = encoder
                    .finish()
                    .map_err(|e| ArrowError::ExternalError(Box::new(e)))?;
                Ok(compressed)
            }
            #[cfg(not(feature = "zstd"))]
            CompressionCodec::ZStandard => Err(ArrowError::ParseError(
                "ZStandard codec requires zstd feature".to_string(),
            )),

            #[cfg(feature = "bzip2")]
            CompressionCodec::Bzip2 => {
                let mut encoder =
                    bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::default());
                encoder.write_all(data)?;
                let compressed = encoder.finish()?;
                Ok(compressed)
            }
            #[cfg(not(feature = "bzip2"))]
            CompressionCodec::Bzip2 => Err(ArrowError::ParseError(
                "Bzip2 codec requires bzip2 feature".to_string(),
            )),
            #[cfg(feature = "xz")]
            CompressionCodec::Xz => {
                let mut encoder = xz::write::XzEncoder::new(Vec::new(), 6);
                encoder.write_all(data)?;
                let compressed = encoder.finish()?;
                Ok(compressed)
            }
            #[cfg(not(feature = "xz"))]
            CompressionCodec::Xz => Err(ArrowError::ParseError(
                "XZ codec requires xz feature".to_string(),
            )),
        }
    }
}

#[cfg(any(
    feature = "deflate",
    feature = "zstd",
    feature = "bzip2",
    feature = "xz"
))]
fn read_bounded(
    mut reader: impl Read,
    max_output_bytes: usize,
    checkpoint: Option<&DecodeCheckpoint>,
) -> Result<Vec<u8>, AvroError> {
    let mut output = Vec::new();
    let mut chunk = [0_u8; 16 * 1024];
    loop {
        if let Some(checkpoint) = checkpoint {
            checkpoint.check()?;
        }
        let requested = max_output_bytes
            .saturating_sub(output.len())
            .saturating_add(1)
            .min(chunk.len());
        let read = reader.read(&mut chunk[..requested])?;
        if read == 0 {
            return Ok(output);
        }
        let needed = output
            .len()
            .checked_add(read)
            .filter(|&n| n <= max_output_bytes)
            .ok_or_else(|| {
                AvroError::ParseError("Avro decompressed block exceeds caller limit".to_string())
            })?;
        if needed > output.capacity() {
            let target = needed
                .max(output.capacity().saturating_mul(2).max(4096))
                .min(max_output_bytes);
            output
                .try_reserve_exact(target - output.len())
                .map_err(|e| AvroError::External(Box::new(e)))?;
        }
        output.extend_from_slice(&chunk[..read]);
    }
}
