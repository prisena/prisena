mod connection;
mod error;
mod go_away;
mod peer;
mod ping_pong;
mod settings;
mod streams;
pub(crate) use self::streams::{native_store_requested_layouts, matches_native_store_layouts};
pub(crate) use self::streams::native_stream_state_requested_layouts;

pub(crate) use self::connection::{Config, Connection};
pub use self::error::{Error, Initiator};
pub(crate) use self::peer::{Dyn as DynPeer, Peer};
pub(crate) use self::ping_pong::UserPings;
pub(crate) use self::streams::{DynStreams, OpaqueStreamRef, StreamRef, Streams};
pub(crate) use self::streams::{Open, PollReset, Prioritized};

use crate::codec::Codec;

use self::go_away::GoAway;
use self::ping_pong::PingPong;
use self::settings::Settings;

use crate::frame::{self, Frame};

use bytes::Buf;

use tokio::io::AsyncWrite;

pub type PingPayload = [u8; 8];

pub type WindowSize = u32;

// Constants
pub const MAX_WINDOW_SIZE: WindowSize = (1 << 31) - 1; // i32::MAX as u32
pub const DEFAULT_REMOTE_RESET_STREAM_MAX: usize = 20;
pub const DEFAULT_LOCAL_RESET_COUNT_MAX: usize = 1024;
// RFC 9113 suggests allowing at minimum 100 streams, it seems reasonable to
// by default allow a portion of that to be remembered as reset for some time.
pub const DEFAULT_RESET_STREAM_MAX: usize = 50;
// RFC 9113#5.4.2 suggests ~1 RTT. We don't track that closely, but use a
// reasonable guess of the average here.
pub const DEFAULT_RESET_STREAM_SECS: u64 = 1;
pub const DEFAULT_MAX_SEND_BUFFER_SIZE: usize = 1024 * 400;

#[cfg(test)]
pub(crate) use self::streams::{streams_store_allocated, streams_store_deallocated};

pub(crate) use self::streams::{native_frame_buffer_requested_layouts,native_recv_event_cell_requested_layouts};

#[cfg(test)]
pub(crate) use self::streams::{recv_buffer_before_free,recv_buffer_after_free};

pub(crate) use self::streams::native_send_frame_current_requested_layouts;

pub(crate) use self::streams::native_encoder_current_requested_layouts;

#[cfg(test)]
pub(crate) use self::streams::current_cell_probe;

pub(crate) use self::streams::native_inner_control_requested_layouts;
