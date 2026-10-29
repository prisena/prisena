//! Protocol input ceilings and step timeouts of the FTPS Driver.
//!
//! These are structural ceilings measured by the WP11a-0 prototype, NOT
//! BrowserPolicy values: `BrowserPolicy.protocol` is still PendingD8. WP11b
//! supplies the Driver's limits from the decided policy; `validate` keeps
//! any supplied set inside the wire envelopes before allocation depends on it.
//! Slice budgets (entries, bytes, requests, wall) come from the frozen
//! `OperationSlice`, never from here.

use std::time::Duration;

use crate::workspace_browser::wire::MAX_BROWSER_RAW_NAME_BYTES;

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
    /// The one fixed data-channel read buffer.
    pub data_buffer_bytes: usize,
    /// Data bytes one batch window may read before its dispatch is settled
    /// and another is admitted (`RequestIntent.reserved_input_bytes`).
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

    /// Refuses a set that could not hold one maximal line or name, or whose
    /// name ceiling exceeds the wire envelope.
    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        let positive = [
            self.reply_line_bytes,
            self.reply_total_bytes,
            self.reply_lines,
            self.mlsd_line_bytes,
            self.mlsd_facts,
            self.name_bytes,
            self.locator_bytes,
            self.data_buffer_bytes,
            self.batch_entries,
        ];
        if positive.contains(&0) || self.window_bytes == 0 {
            return Err("FTP protocol limits must be positive");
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
    pub(crate) fn fixed_buffer_bytes(&self) -> u64 {
        (reply_buffer_capacity(self) + self.data_buffer_bytes) as u64
    }
}

pub(super) fn reply_buffer_capacity(limits: &FtpProtocolLimits) -> usize {
    (limits.reply_line_bytes + 2).max(512)
}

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
                ..limits
            }
            .validate()
            .is_err()
        );
    }
}
