//! Closed single-member RFC1952 framing around the published allocation-free
//! miniz_oxide raw DEFLATE core. Output storage is supplied by the paid Page scan.
use super::payload::Work;
use super::{PhysicalControl, PhysicalError, PhysicalLimits};
use miniz_oxide::inflate::{
    TINFLStatus,
    core::{self, DecompressorOxide, inflate_flags},
};
use std::mem::size_of;

type Result<T, C> = std::result::Result<T, PhysicalError<<C as PhysicalControl>::Error>>;
const QUANTUM: usize = 64 * 1024;
fn invalid<E>(s: &'static str) -> PhysicalError<E> {
    PhysicalError::Invalid(s)
}

/// Original-byte slices only. Private fields prevent bypassing header/size/work
/// admission. Neither framing nor the DEFLATE state allocates heap storage.
pub(super) struct Frame<'a> {
    deflate: &'a [u8],
    size: usize,
    crc: u32,
}
fn bytes<'a, C: PhysicalControl>(
    input: &'a [u8],
    at: &mut usize,
    n: usize,
    limit: usize,
    work: &mut Work,
    control: &mut C,
) -> Result<&'a [u8], C> {
    let end = at
        .checked_add(n)
        .filter(|end| *end <= limit)
        .ok_or(invalid("gzip-header"))?;
    let result = input.get(*at..end).ok_or(invalid("gzip-header"))?;
    work.step(n, control)?;
    *at = end;
    Ok(result)
}
fn terminated<C: PhysicalControl>(
    input: &[u8],
    at: &mut usize,
    end: usize,
    work: &mut Work,
    control: &mut C,
) -> Result<(), C> {
    loop {
        if bytes(input, at, 1, end, work, control)?[0] == 0 {
            return Ok(());
        }
    }
}
fn crc<C: PhysicalControl>(input: &[u8], work: &mut Work, control: &mut C) -> Result<u32, C> {
    let mut hash = crc32fast::Hasher::new();
    for chunk in input.chunks(QUANTUM) {
        work.step(chunk.len(), control)?;
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        hash.update(chunk);
    }
    Ok(hash.finalize())
}

/// Check declared exact output, bounded optional header and FHCRC before the
/// caller constructs output storage. The footer is not trusted as stream extent:
/// inflate later requires exact original DEFLATE consumption and CRC agreement.
pub(super) fn preflight<'a, C: PhysicalControl>(
    input: &'a [u8],
    size: usize,
    work: &mut Work,
    control: &mut C,
) -> Result<Frame<'a>, C> {
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    let max = PhysicalLimits::default().max_page_bytes;
    if input.len() > max || size > max {
        return Err(PhysicalError::Limit("gzip-page-bytes"));
    }
    if input.len() < 18 {
        return Err(invalid("gzip-header"));
    }
    let end = input.len() - 8;
    let mut at = 0;
    let h = bytes(input, &mut at, 10, end, work, control)?;
    if h[..3] != [0x1f, 0x8b, 8] || h[3] & 0xe0 != 0 {
        return Err(invalid("gzip-header"));
    }
    let flags = h[3];
    if flags & 4 != 0 {
        let n = bytes(input, &mut at, 2, end, work, control)?;
        let n = u16::from_le_bytes([n[0], n[1]]) as usize;
        bytes(input, &mut at, n, end, work, control)?;
    }
    if flags & 8 != 0 {
        terminated(input, &mut at, end, work, control)?;
    }
    if flags & 16 != 0 {
        terminated(input, &mut at, end, work, control)?;
    }
    if flags & 2 != 0 {
        let actual = crc(&input[..at], work, control)? as u16;
        let expected = bytes(input, &mut at, 2, end, work, control)?;
        if actual != u16::from_le_bytes([expected[0], expected[1]]) {
            return Err(invalid("gzip-header-crc"));
        }
    }
    let trailer = &input[end..];
    work.step(8, control)?;
    let declared = u32::from_le_bytes(
        trailer[4..8]
            .try_into()
            .map_err(|_| invalid("gzip-trailer"))?,
    );
    if declared as usize != size {
        return Err(invalid("gzip-output-size"));
    }
    // This exact public core state consists of fixed inline Huffman arrays.
    // Charge its bounded initialization before construction/output allocation.
    work.step(size_of::<DecompressorOxide>(), control)?;
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    Ok(Frame {
        deflate: &input[at..end],
        size,
        crc: u32::from_le_bytes(
            trailer[..4]
                .try_into()
                .map_err(|_| invalid("gzip-trailer"))?,
        ),
    })
}
impl Frame<'_> {
    pub(super) fn inflate<C: PhysicalControl>(
        self,
        output: &mut [u8],
        work: &mut Work,
        control: &mut C,
    ) -> Result<(), C> {
        if output.len() != self.size {
            return Err(invalid("gzip-output-size"));
        }
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        let mut state = DecompressorOxide::new();
        let (mut input_at, mut output_at) = (0, 0);
        loop {
            let input_end = (input_at + QUANTUM).min(self.deflate.len());
            let output_end = (output_at + QUANTUM).min(output.len());
            let flags = inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF
                | if input_end < self.deflate.len() {
                    inflate_flags::TINFL_FLAG_HAS_MORE_INPUT
                } else {
                    0
                };
            // Each synchronous core call sees <=64KiB new input/output. Full
            // prior output remains available as its non-wrapping dictionary.
            work.step(input_end - input_at + output_end - output_at + 1, control)?;
            control.checkpoint().map_err(PhysicalError::Interrupted)?;
            let (status, used, made) = core::decompress(
                &mut state,
                &self.deflate[input_at..input_end],
                &mut output[..output_end],
                output_at,
                flags,
            );
            control.checkpoint().map_err(PhysicalError::Interrupted)?;
            if used > input_end - input_at || made > output_end - output_at {
                return Err(invalid("gzip-progress"));
            }
            input_at += used;
            output_at += made;
            if status == TINFLStatus::Done {
                if input_at != self.deflate.len() {
                    let remainder = &self.deflate[input_at..];
                    // A second member is valid GZIP/Parquet compatibility, but
                    // outside this explicit first profile. Recognize its header
                    // only after checking this completed member's own trailer.
                    if remainder.len() >= 18
                        && remainder[8..11] == [0x1f, 0x8b, 8]
                        && remainder[11] & 0xe0 == 0
                    {
                        let actual_crc = crc(&output[..output_at], work, control)?;
                        let member_crc = u32::from_le_bytes(
                            remainder[..4]
                                .try_into()
                                .map_err(|_| invalid("gzip-trailer"))?,
                        );
                        let member_size = u32::from_le_bytes(
                            remainder[4..8]
                                .try_into()
                                .map_err(|_| invalid("gzip-trailer"))?,
                        );
                        if actual_crc != member_crc {
                            return Err(invalid("gzip-crc"));
                        }
                        if output_at != member_size as usize {
                            return Err(invalid("gzip-output-size"));
                        }
                        return Err(PhysicalError::Unsupported("gzip-multiple-members"));
                    }
                    return Err(invalid("gzip-trailing"));
                }
                if output_at != output.len() {
                    return Err(invalid("gzip-output-size"));
                }
                if crc(output, work, control)? != self.crc {
                    return Err(invalid("gzip-crc"));
                }
                control.checkpoint().map_err(PhysicalError::Interrupted)?;
                return Ok(());
            }
            if !matches!(
                status,
                TINFLStatus::NeedsMoreInput | TINFLStatus::HasMoreOutput
            ) {
                return Err(invalid("gzip-deflate"));
            }
            if used == 0 && made == 0 {
                return Err(invalid(
                    if status == TINFLStatus::HasMoreOutput && output_at == output.len() {
                        "gzip-output-size"
                    } else {
                        "gzip-progress"
                    },
                ));
            }
            if status == TINFLStatus::NeedsMoreInput && input_at == self.deflate.len() {
                return Err(invalid("gzip-truncated"));
            }
            // This core upgrades NeedsMoreInput to HasMoreOutput when output
            // is full, even if later input contains only empty blocks. Bounded
            // input progress can continue in the SAME fixed output slice. A
            // genuine extra-output demand reaches the no-progress refusal above;
            // work/cancellation still fence every attempt, including the last.
        }
    }
}
#[cfg(test)]
#[path = "gzip_tests.rs"]
mod tests;
