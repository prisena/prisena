//! The SEND buffer uses the same nongeneric affine Slot representation as the
//! receive buffer, with an INDEPENDENT array/invoice and independent lifetime.
//! Frame<B> occupies only a separate actual current Cell, never structural base.
pub(super) use super::recv_buffer::{Buffer,Deque};
