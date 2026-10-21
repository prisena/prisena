//! ORC chunk framing and output-limited metadata codecs. These routines are
//! deliberately separate from the published reader's growing decompressor.

use std::io::Read;

use crate::proto::CompressionKind;

use super::allocate;

pub(super) fn decode(
    stored: &[u8],
    kind: CompressionKind,
    block_size: u64,
    limit: u64,
    checkpoint: &mut dyn FnMut() -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    checkpoint()?;
    if kind == CompressionKind::None {
        if stored.len() as u64 > limit {
            return Err("ORC metadata exceeds the decoded-byte budget".into());
        }
        return Ok(stored.to_vec());
    }
    let block_size = usize::try_from(block_size).map_err(|_| "ORC block size is too large")?;
    if block_size == 0 || block_size > 8 * 1024 * 1024 {
        return Err("ORC compression block size is outside the bounded codec ceiling".into());
    }
    let mut output = Vec::new();
    let mut position = 0_usize;
    while position < stored.len() {
        checkpoint()?;
        let header = stored
            .get(position..position + 3)
            .ok_or("ORC compressed metadata has a truncated chunk header")?;
        let header = u32::from_le_bytes([header[0], header[1], header[2], 0]);
        let original = header & 1 != 0;
        let length = (header >> 1) as usize;
        if length == 0 || length > block_size {
            return Err(
                "ORC compression chunk length is zero or exceeds its block-size declaration".into(),
            );
        }
        position += 3;
        let end = position
            .checked_add(length)
            .ok_or("ORC compressed chunk extent overflows")?;
        let chunk = stored
            .get(position..end)
            .ok_or("ORC compressed metadata has a truncated chunk")?;
        position = end;
        let remaining = limit
            .checked_sub(output.len() as u64)
            .ok_or("ORC metadata exceeds the decoded-byte budget")?;
        // Do not allocate a declared-size output block when the remaining
        // cumulative allowance is smaller. One extra byte detects overflow.
        let admitted = block_size.min(usize::try_from(remaining).unwrap_or(usize::MAX));
        let decoded = if original {
            if chunk.len() > admitted {
                return Err("ORC original chunk exceeds the decoded-byte budget".into());
            }
            chunk.to_vec()
        } else {
            decompress_chunk(chunk, kind, admitted, checkpoint)?
        };
        let needed = output
            .len()
            .checked_add(decoded.len())
            .ok_or("ORC decoded metadata length overflows")?;
        if needed > output.capacity() {
            // Grow geometrically without admitting a capacity beyond the
            // cumulative decoded allowance. Tiny original chunks must not
            // force a reallocation/copy for every byte of a large section.
            let limit = usize::try_from(limit).map_err(|_| "ORC decoded limit is too large")?;
            let target = needed
                .max(output.capacity().saturating_mul(2).max(4096))
                .min(limit);
            output
                .try_reserve_exact(target - output.len())
                .map_err(|_| "Cannot reserve bounded decoded ORC metadata")?;
        }
        output.extend_from_slice(&decoded);
    }
    // Retain exactly the initialized extent, rather than every tiny stream's
    // geometric growth capacity, when the complete Stripe keeps these bytes.
    Ok(output.into_boxed_slice().into_vec())
}

fn decompress_chunk(
    chunk: &[u8],
    kind: CompressionKind,
    admitted: usize,
    checkpoint: &mut dyn FnMut() -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    let mut output = allocate(admitted)?;
    let length = match kind {
        CompressionKind::Zlib => decode_deflate(chunk, &mut output, checkpoint)?,
        CompressionKind::Snappy => {
            let length = snap::raw::decompress_len(chunk)
                .map_err(|error| format!("Invalid ORC SNAPPY chunk length: {error}"))?;
            if length > admitted {
                return Err(
                    "ORC SNAPPY output exceeds the decoded-byte budget or block size".into(),
                );
            }
            checkpoint()?;
            snap::raw::Decoder::new()
                .decompress(chunk, &mut output[..length])
                .map_err(|error| format!("Invalid ORC SNAPPY chunk: {error}"))?
        }
        CompressionKind::Lz4 => {
            checkpoint()?;
            lz4_flex::block::decompress_into(chunk, &mut output)
                .map_err(|error| format!("Invalid or oversized ORC LZ4 chunk: {error}"))?
        }
        CompressionKind::Zstd => {
            let mut decoder = zstd::stream::read::Decoder::with_buffer(chunk)
                .map_err(|error| format!("Invalid ORC ZSTD chunk: {error}"))?;
            // Bound the codec's frame window independently of output. A tiny
            // output allowance must not admit a hostile multi-gigabyte window.
            decoder
                .window_log_max(23)
                .map_err(|error| format!("Cannot bound ORC ZSTD workspace: {error}"))?;
            read_limited(&mut decoder, &mut output, checkpoint)?
        }
        CompressionKind::None | CompressionKind::Lzo => {
            return Err("Unsupported ORC metadata compression codec".into());
        }
    };
    output.truncate(length);
    checkpoint()?;
    Ok(output)
}

fn decode_deflate(
    chunk: &[u8],
    output: &mut [u8],
    checkpoint: &mut dyn FnMut() -> Result<(), String>,
) -> Result<usize, String> {
    let mut decoder = flate2::Decompress::new(false);
    let mut position = 0_usize;
    loop {
        checkpoint()?;
        let before_input = decoder.total_in();
        let before_output = decoder.total_out();
        let mut overflow = [0_u8; 1];
        let end = output.len().min(position + 16 * 1024);
        let full = position == output.len();
        let destination = if full {
            &mut overflow[..]
        } else {
            &mut output[position..end]
        };
        let status = decoder
            .decompress(
                &chunk[before_input as usize..],
                destination,
                flate2::FlushDecompress::None,
            )
            .map_err(|error| format!("Invalid ORC ZLIB chunk: {error}"))?;
        let produced = (decoder.total_out() - before_output) as usize;
        if full && produced != 0 {
            return Err(
                "ORC compressed output exceeds the decoded-byte budget or block size".into(),
            );
        }
        position += produced;
        if status == flate2::Status::StreamEnd {
            if decoder.total_in() != chunk.len() as u64 {
                return Err("ORC ZLIB chunk has trailing compressed input".into());
            }
            return Ok(position);
        }
        if decoder.total_in() == before_input && produced == 0 {
            return Err("ORC ZLIB chunk has incomplete compressed input".into());
        }
    }
}

fn read_limited(
    decoder: &mut impl Read,
    output: &mut [u8],
    checkpoint: &mut dyn FnMut() -> Result<(), String>,
) -> Result<usize, String> {
    let mut position = 0_usize;
    while position < output.len() {
        checkpoint()?;
        let end = output.len().min(position + 16 * 1024);
        let count = decoder
            .read(&mut output[position..end])
            .map_err(|error| format!("Invalid ORC compressed metadata: {error}"))?;
        if count == 0 {
            return Ok(position);
        }
        position += count;
    }
    checkpoint()?;
    let mut overflow = [0_u8; 1];
    if decoder
        .read(&mut overflow)
        .map_err(|error| format!("Invalid ORC compressed metadata: {error}"))?
        != 0
    {
        return Err("ORC compressed output exceeds the decoded-byte budget or block size".into());
    }
    Ok(position)
}
