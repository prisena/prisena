//! Protocol input ceilings and step timeouts of the FTPS Driver.
//!
//! These are structural ceilings measured by the WP11a-0 prototype, NOT
//! BrowserPolicy values: `from_policy` narrows the resolved policy to them.
//! WP7/WP11b supply the Driver's configuration; `validate` keeps
//! any supplied set inside the wire envelopes before allocation depends on it.
//! Slice budgets (entries, bytes, requests, wall) come from the frozen
//! `OperationSlice`, never from here.

use std::time::Duration;

use crate::workspace_browser::wire::MAX_BROWSER_RAW_NAME_BYTES;

/// D8: adopted under the owner's 2026-10-31 delegation; WP-P measurement
/// may revise this factor. After the data handshake the finite ciphertext
/// allowance is this factor times the admitted body limit, plus the
/// capture's existing handshake allowance for tickets and stream closure.
pub(super) const CIPHERTEXT_ALLOWANCE_FACTOR: u64 = 2;

pub(super) fn capture_ciphertext_limit(handshake_received: u64, body: u64, allowance: u64) -> u64 {
    handshake_received
        .saturating_add(body.saturating_mul(CIPHERTEXT_ALLOWANCE_FACTOR))
        .saturating_add(allowance)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FtpProtocolLimits {
    /// One control-reply line without CRLF, checked before it is copied.
    pub reply_line_bytes: usize,
    /// All lines of one multi-line reply together.
    pub reply_total_bytes: usize,
    /// Lines of one multi-line reply.
    pub reply_lines: usize,
    /// One MLSD line including facts, separator and CRLF; checked before the
    /// line leaves the fixed data buffer.
    pub mlsd_line_bytes: usize,
    /// Facts of one MLSD line.
    pub mlsd_facts: usize,
    /// Raw name bytes of one entry (at most the wire's raw-name ceiling).
    pub name_bytes: usize,
    /// Retained `unique` fact bytes; longer values are dropped and counted.
    pub unique_bytes: usize,
    /// Complete directory locator (absolute server path) bytes.
    pub locator_bytes: usize,
    pub locator_depth: usize,
    /// The one fixed data-channel read buffer.
    pub data_buffer_bytes: usize,
    /// Data bytes one batch window may read. All windows share the MLSD
    /// request's original dispatch ticket and input reservation.
    pub window_bytes: u64,
    /// Entries in one native batch, independent of the UI window.
    pub batch_entries: usize,
    pub connect_timeout: Duration,
    pub tls_timeout: Duration,
    pub reply_timeout: Duration,
    /// Maximum wait for the next data-channel bytes.
    pub data_idle_timeout: Duration,
    /// Sending our own `close_notify` after the server's on a finished data
    /// connection.
    pub data_close_timeout: Duration,
}

impl FtpProtocolLimits {
    /// The WP11a-0 prototype's measured structural values (64 KiB buffer,
    /// 8 KiB lines, 1024-entry batches). Not a D8 selection.
    pub(crate) fn prototype() -> Self {
        Self {
            reply_line_bytes: 2_048,
            reply_total_bytes: 64 * 1024,
            reply_lines: 512,
            mlsd_line_bytes: 8_192,
            mlsd_facts: 32,
            name_bytes: MAX_BROWSER_RAW_NAME_BYTES,
            unique_bytes: 128,
            locator_bytes: 4_096,
            locator_depth: 4_096,
            data_buffer_bytes: 64 * 1024,
            window_bytes: 8 * 1024 * 1024,
            batch_entries: 1_024,
            connect_timeout: Duration::from_secs(5),
            tls_timeout: Duration::from_secs(10),
            reply_timeout: Duration::from_secs(15),
            data_idle_timeout: Duration::from_secs(15),
            data_close_timeout: Duration::from_secs(1),
        }
    }

    /// Narrow the measured source profile to the resolved Browser policy.
    pub(crate) fn from_policy(
        policy: &crate::workspace_browser::policy::Policy,
    ) -> Result<Self, &'static str> {
        let mut limits = Self::prototype();
        limits.reply_line_bytes = limits.reply_line_bytes.min(policy.protocol.line_bytes);
        limits.reply_total_bytes = limits.reply_total_bytes.min(policy.protocol.body_bytes);
        limits.reply_lines = limits.reply_lines.min(policy.protocol.collection_items);
        limits.mlsd_line_bytes = limits.mlsd_line_bytes.min(policy.protocol.line_bytes);
        limits.mlsd_facts = limits.mlsd_facts.min(policy.protocol.collection_items);
        limits.name_bytes = limits.name_bytes.min(policy.locators.raw_name_bytes);
        limits.unique_bytes = limits.unique_bytes.min(policy.locators.metadata_bytes);
        limits.locator_bytes = limits.locator_bytes.min(policy.locators.locator_bytes);
        limits.locator_depth = limits.locator_depth.min(policy.locators.depth);
        limits.data_buffer_bytes = limits
            .data_buffer_bytes
            .min(policy.protocol.packet_bytes)
            .min(policy.protocol.decoded_bytes);
        limits.window_bytes = limits
            .window_bytes
            .min(policy.protocol.body_bytes as u64)
            .min(policy.slice.source_bytes);
        limits.batch_entries = limits
            .batch_entries
            .min(policy.projection.native_batch.count)
            .min(policy.protocol.collection_items);
        limits.connect_timeout = limits.connect_timeout.min(policy.slice.connect);
        limits.tls_timeout = limits.tls_timeout.min(policy.slice.connect);
        limits.validate()?;
        Ok(limits)
    }

    /// Refuses a set that could not hold one maximal line or name, whose
    /// name ceiling exceeds the wire envelope, or whose values exceed the
    /// structural upper bounds that keep buffer and quote arithmetic exact.
    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        let positive = [
            self.reply_line_bytes,
            self.reply_total_bytes,
            self.reply_lines,
            self.mlsd_line_bytes,
            self.mlsd_facts,
            self.name_bytes,
            self.locator_bytes,
            self.locator_depth,
            self.data_buffer_bytes,
            self.batch_entries,
        ];
        if positive.contains(&0) || self.window_bytes == 0 {
            return Err("FTP protocol limits must be positive");
        }
        let bounded = [
            (self.reply_line_bytes, MAX_REPLY_LINE_BYTES),
            (self.reply_total_bytes, MAX_REPLY_TOTAL_BYTES),
            (self.reply_lines, MAX_REPLY_LINES),
            (self.mlsd_line_bytes, MAX_MLSD_LINE_BYTES),
            (self.mlsd_facts, MAX_MLSD_FACTS),
            (self.unique_bytes, MAX_UNIQUE_BYTES),
            (self.locator_bytes, MAX_LOCATOR_BYTES),
            (self.data_buffer_bytes, MAX_DATA_BUFFER_BYTES),
            (self.batch_entries, MAX_BATCH_ENTRIES),
        ];
        if bounded.iter().any(|(value, ceiling)| value > ceiling)
            || self.window_bytes > MAX_WINDOW_BYTES
        {
            return Err("FTP protocol limits exceed their structural upper bounds");
        }
        if self.name_bytes > MAX_BROWSER_RAW_NAME_BYTES {
            return Err("FTP raw names exceed the wire raw-name ceiling");
        }
        if self.reply_total_bytes < self.reply_line_bytes {
            return Err("FTP reply total is smaller than one reply line");
        }
        if self.data_buffer_bytes < self.mlsd_line_bytes + 2 {
            return Err("FTP data buffer cannot hold one MLSD line");
        }
        if self.mlsd_line_bytes < self.name_bytes + 2 {
            return Err("FTP MLSD line ceiling cannot hold one maximal name");
        }
        Ok(())
    }

    /// Fixed buffers one operation owns while it streams: the control reply
    /// buffer and the data line buffer.
    /// The Mounted Root Check's Driver: control replies may carry one MLST
    /// fact line, which repeats the Mount path, so they are bounded like an
    /// MLSD line (the reply buffer grows with them; the total stays).
    pub(crate) fn for_mlst_probe(mut self) -> Self {
        self.reply_line_bytes = self.reply_line_bytes.max(self.mlsd_line_bytes);
        self
    }

    pub(crate) fn fixed_buffer_bytes(&self) -> u64 {
        (reply_buffer_capacity(self) + self.data_buffer_bytes) as u64
    }
}

pub(super) fn reply_buffer_capacity(limits: &FtpProtocolLimits) -> usize {
    limits.reply_line_bytes.saturating_add(2).max(512)
}

/// Upper bounds for any supplied set. They are far above the prototype
/// values and keep `+ 2` line framing and `x 8` reply quotes from overflowing.
const MAX_REPLY_LINE_BYTES: usize = 64 * 1024;
const MAX_REPLY_TOTAL_BYTES: usize = 1024 * 1024;
const MAX_REPLY_LINES: usize = 65_536;
const MAX_MLSD_LINE_BYTES: usize = 1024 * 1024;
const MAX_MLSD_FACTS: usize = 1_024;
const MAX_UNIQUE_BYTES: usize = 4_096;
const MAX_LOCATOR_BYTES: usize = 64 * 1024;
const MAX_DATA_BUFFER_BYTES: usize = 16 * 1024 * 1024;
const MAX_BATCH_ENTRIES: usize = 1 << 20;
const MAX_WINDOW_BYTES: u64 = 1 << 30;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prototype_limits_fit_the_wire_envelope() {
        let limits = FtpProtocolLimits::prototype();
        assert_eq!(limits.validate(), Ok(()));
        assert_eq!(limits.fixed_buffer_bytes(), 2_050 + 64 * 1024);
        let oversized = FtpProtocolLimits {
            name_bytes: MAX_BROWSER_RAW_NAME_BYTES + 1,
            mlsd_line_bytes: MAX_BROWSER_RAW_NAME_BYTES + 64,
            ..limits.clone()
        };
        assert!(oversized.validate().is_err());
        let small_buffer = FtpProtocolLimits {
            data_buffer_bytes: limits.mlsd_line_bytes,
            ..limits.clone()
        };
        assert!(small_buffer.validate().is_err());
        assert!(
            FtpProtocolLimits {
                batch_entries: 0,
                ..limits.clone()
            }
            .validate()
            .is_err()
        );
        for oversized in [
            FtpProtocolLimits {
                reply_line_bytes: usize::MAX - 1,
                reply_total_bytes: usize::MAX,
                ..limits.clone()
            },
            FtpProtocolLimits {
                window_bytes: u64::MAX,
                ..limits.clone()
            },
            FtpProtocolLimits {
                data_buffer_bytes: usize::MAX,
                ..limits
            },
        ] {
            assert!(oversized.validate().is_err());
        }
    }
}
