//! Refuse terminal preauthentication failure before the provider can apply its
//! informational-PA compatibility retry. This is refusal only, not KDC error
//! classification or admission of a reply; provider preflight remains required.

use krb5::checked::CheckedTime;
use krb5::host::{ExchangeAllowance, HostFailure, HostIo, HostResult};

/// Original caller-owned IO with the HDFS no-retry rule for PREAUTH_FAILED.
///
/// Keep this owner outside the cancellable run future, just like its underlying
/// IO. It adds no allocation, task, socket, deadline or endpoint. The caller
/// still pays actual request/reply IO, including replies refused here. Such a
/// reply is not returned to the provider and is absent from provider reply-byte
/// progress. Error classes remain the existing fixed HostFailure variants.
#[repr(transparent)]
pub struct AcquisitionIo<I> {
    inner: I,
}

impl<I: HostIo> AcquisitionIo<I> {
    /// Wrap the original authorized IO; this grants no acquisition authority.
    pub fn new(inner: I) -> Self {
        Self { inner }
    }

    /// Borrow the original IO for its caller-owned control/retirement duties.
    pub fn inner(&self) -> &I {
        &self.inner
    }
}

impl<I: HostIo> HostIo for AcquisitionIo<I> {
    type Reply = I::Reply;

    fn checkpoint(&self) -> HostResult<CheckedTime> {
        self.inner.checkpoint()
    }

    async fn exchange(
        &self,
        request: &[u8],
        allowance: ExchangeAllowance,
    ) -> HostResult<Self::Reply> {
        let reply = self.inner.exchange(request, allowance).await?;
        let body = reply.as_ref();
        // Oversized input retains the provider's existing bounded rejection.
        // This bounded DER recognizer only refuses; it never admits a reply.
        if body.len() <= allowance.max_reply_bytes && preauth_failed(body) {
            return Err(HostFailure::Protocol);
        }
        Ok(reply)
    }
}

fn preauth_failed(mut message: &[u8]) -> bool {
    let Some((0x7e, mut outer)) = der_value(&mut message) else {
        return false;
    };
    if !message.is_empty() {
        return false;
    }
    let Some((0x30, mut fields)) = der_value(&mut outer) else {
        return false;
    };
    if !outer.is_empty() {
        return false;
    }
    let mut previous = None;
    let mut failed = false;
    while !fields.is_empty() {
        let Some((tag @ 0xa0..=0xac, value)) = der_value(&mut fields) else {
            return false;
        };
        if previous.is_some_and(|old| tag <= old) {
            return false;
        }
        previous = Some(tag);
        if tag == 0xa6 {
            // RFC 4120 KRB-ERROR.error-code[6], canonical INTEGER24.
            failed = value == [2, 1, 24];
        }
    }
    failed
}

// Borrowed, nonrecursive DER TLV walk. The outer reply's existing allowance
// bounds work; integer-width checks follow usize rather than a new policy cap.
fn der_value<'a>(input: &mut &'a [u8]) -> Option<(u8, &'a [u8])> {
    let (&tag, rest) = input.split_first()?;
    let (&first, mut rest) = rest.split_first()?;
    let length = if first < 128 {
        usize::from(first)
    } else {
        let count = usize::from(first & 0x7f);
        if count == 0 || count > core::mem::size_of::<usize>() {
            return None;
        }
        let bytes = rest.get(..count)?;
        if bytes.first() == Some(&0) {
            return None;
        }
        let length = bytes.iter().try_fold(0usize, |length, byte| {
            length.checked_mul(256)?.checked_add(usize::from(*byte))
        })?;
        if length < 128 {
            return None;
        }
        rest = rest.get(count..)?;
        length
    };
    let value = rest.get(..length)?;
    *input = rest.get(length..)?;
    Some((tag, value))
}
