//! Refuse terminal preauthentication failure before the provider can apply its
//! informational-PA compatibility retry. Match the identities against the
//! preflighted AS request first; foreign identities retain provider diagnostics.
//! This is refusal only, not full KDC error classification or reply admission.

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
        if body.len() <= allowance.max_reply_bytes && preauth_failed(request, body) {
            return Err(HostFailure::Protocol);
        }
        Ok(reply)
    }
}

fn preauth_failed(request: &[u8], message: &[u8]) -> bool {
    matched_preauth_failed(request, message).is_some()
}

fn matched_preauth_failed(request: &[u8], message: &[u8]) -> Option<()> {
    // HostAcquisition preflights this exact request before dispatch. Its AS
    // request carries both the client and same-realm requested TGT identity.
    // TGS has no informational-PA retry; leave its complete reply admission
    // (including optional client identity) entirely with the provider.
    let request = explicit_fields::<5>(der_content(der_content(request, 0x6a)?, 0x30)?)?;
    let body = explicit_fields::<12>(der_content(request[4]?, 0x30)?)?;
    let realm = body[2]?;
    let client = body[1]?;
    let service = body[3]?;
    let error = explicit_fields::<13>(der_content(der_content(message, 0x7e)?, 0x30)?)?;
    if error[0]? != [2, 1, 5]
        || error[1]? != [2, 1, 30]
        || error[6]? != [2, 1, 24]
        || error[9]? != realm
        || !same_principal(error[10]?, service)
        || error[7].is_some_and(|actual| actual != realm)
        || error[8].is_some_and(|actual| !same_principal(actual, client))
    {
        return None;
    }
    Some(())
}

fn same_principal(actual: &[u8], expected: &[u8]) -> bool {
    let check = || {
        let actual = explicit_fields::<2>(der_content(actual, 0x30)?)?;
        let expected = explicit_fields::<2>(der_content(expected, 0x30)?)?;
        // Name type is a hint, as in provider identity preflight. The exact
        // canonical component sequence must equal the preflighted request.
        Some(matches!(actual[0]?, [2, 1, 1..=3]) && actual[1]? == expected[1]?)
    };
    check().unwrap_or(false)
}

fn explicit_fields<const N: usize>(mut bytes: &[u8]) -> Option<[Option<&[u8]>; N]> {
    let mut fields = [None; N];
    let mut previous = None;
    while !bytes.is_empty() {
        let (tag, value) = der_value(&mut bytes)?;
        if tag & 0xe0 != 0xa0 || previous.is_some_and(|old| tag <= old) {
            return None;
        }
        let index = usize::from(tag & 0x1f);
        *fields.get_mut(index)? = Some(value);
        previous = Some(tag);
    }
    Some(fields)
}

fn der_content(mut bytes: &[u8], expected: u8) -> Option<&[u8]> {
    let (tag, content) = der_value(&mut bytes)?;
    (tag == expected && bytes.is_empty()).then_some(content)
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
