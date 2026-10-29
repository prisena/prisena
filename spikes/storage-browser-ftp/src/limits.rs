//! Spike limits. These are prototype values for measurement, not BrowserPolicy
//! numbers (D8 decides those).

use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Limits {
    /// One control-reply line, excluding CRLF. Checked before the line is copied.
    pub reply_line_bytes: usize,
    /// All lines of one (multi-line) reply together.
    pub reply_total_bytes: usize,
    /// Lines of one multi-line reply.
    pub reply_lines: usize,
    /// One MLSD line including facts, separator and CRLF. Checked before the
    /// line leaves the fixed read buffer.
    pub mlsd_line_bytes: usize,
    /// Facts in one MLSD line.
    pub mlsd_facts: usize,
    /// Raw name bytes of one MLSD entry.
    pub name_bytes: usize,
    /// Retained `unique` fact bytes; longer values are dropped and counted.
    pub unique_bytes: usize,
    /// Entries handed to the sink in one batch.
    pub batch_entries: usize,
    /// Fixed data-channel read buffer.
    pub data_buffer_bytes: usize,
    pub connect_timeout: Duration,
    pub tls_timeout: Duration,
    pub reply_timeout: Duration,
    /// Maximum wait for the next data-channel bytes.
    pub data_idle_timeout: Duration,
    /// Settling a cancelled transfer: ABOR replies plus the NOOP sentinel.
    pub abort_drain_timeout: Duration,
    pub quit_timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            reply_line_bytes: 2048,
            reply_total_bytes: 64 * 1024,
            reply_lines: 512,
            mlsd_line_bytes: 8192,
            mlsd_facts: 32,
            name_bytes: 4096,
            unique_bytes: 128,
            batch_entries: 1024,
            data_buffer_bytes: 64 * 1024,
            connect_timeout: Duration::from_secs(5),
            tls_timeout: Duration::from_secs(10),
            reply_timeout: Duration::from_secs(15),
            data_idle_timeout: Duration::from_secs(15),
            abort_drain_timeout: Duration::from_secs(5),
            quit_timeout: Duration::from_secs(2),
        }
    }
}

/// Finite allowance for one listing pass (an OperationSlice stand-in).
#[derive(Clone, Debug)]
pub struct PassBudget {
    pub max_entries: u64,
    pub max_data_bytes: u64,
    pub deadline: Duration,
}

impl Default for PassBudget {
    fn default() -> Self {
        Self {
            max_entries: 2_000_000,
            max_data_bytes: 1 << 30,
            deadline: Duration::from_secs(300),
        }
    }
}
