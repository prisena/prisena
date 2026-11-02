//! Bounded Host failure policy. The borrowed DER recognizer only refuses
//! matched KDC errors; successful replies still pass the provider's full checks.
use super::dispatch::TrackedIo;
use super::*;
use krb5::checked::CheckedError;
use krb5::host::{
    ExchangeAllowance, FailureCheckpoint, FailureDiagnostic, HostFailure, HostIo, HostResult,
    KdcPhase,
};
use std::sync::atomic::AtomicU8;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HdfsFailureClass {
    Network,
    Authentication,
    EnvironmentPolicy,
    Protection,
    Permission,
    Source,
    Limit,
    CredentialUnavailable,
    Revoked,
    Canceled,
    Internal,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum HdfsKdcFailure {
    Preauthentication = 1,
    ClientUnknown,
    ClientRevoked,
    KeyExpired,
    AsReplyRejected,
    ClockSkew,
    EnctypePolicy,
    OtherRefusal,
}
impl HdfsKdcFailure {
    fn from_tag(tag: u8) -> Option<Self> {
        Some(match tag {
            1 => Self::Preauthentication,
            2 => Self::ClientUnknown,
            3 => Self::ClientRevoked,
            4 => Self::KeyExpired,
            5 => Self::AsReplyRejected,
            6 => Self::ClockSkew,
            7 => Self::EnctypePolicy,
            8 => Self::OtherRefusal,
            _ => return None,
        })
    }
    fn class(self) -> HdfsFailureClass {
        match self {
            Self::Preauthentication
            | Self::ClientUnknown
            | Self::ClientRevoked
            | Self::KeyExpired
            | Self::AsReplyRejected => HdfsFailureClass::Authentication,
            Self::ClockSkew | Self::EnctypePolicy => HdfsFailureClass::EnvironmentPolicy,
            Self::OtherRefusal => HdfsFailureClass::Protection,
        }
    }
}
impl HdfsAccessFailure {
    pub fn class(self) -> HdfsFailureClass {
        use HdfsFailureClass as Class;
        match self {
            Self::Authority | Self::Revoked => Class::Revoked,
            Self::UnsupportedPath => Class::Source,
            Self::Protocol => Class::Internal,
            Self::DiscoveryLimit(_) => Class::Limit,
            Self::Credential(_) => Class::CredentialUnavailable,
            Self::DnsNotImplemented | Self::Clock => Class::EnvironmentPolicy,
            Self::Canceled => Class::Canceled,
            Self::Deadline | Self::Funding | Self::KdcBudget(_) => Class::Limit,
            Self::Entropy | Self::TaskFailed => Class::Internal,
            Self::Kdc(failure) => failure.class(),
            Self::Authentication(error) => match error {
                AuthFailure::Provider(HostFailure::Transport) => Class::Network,
                AuthFailure::Provider(HostFailure::Canceled) => Class::Canceled,
                AuthFailure::Provider(HostFailure::Clock | HostFailure::Policy)
                | AuthFailure::CurrentKeyMissing
                | AuthFailure::CurrentKeyShape => Class::EnvironmentPolicy,
                AuthFailure::PreparationFunding
                | AuthFailure::OperationLimits
                | AuthFailure::Provider(HostFailure::Budget | HostFailure::Deadline) => {
                    Class::Limit
                }
                AuthFailure::Provider(HostFailure::Protocol) => Class::Protection,
                _ => Class::CredentialUnavailable,
            },
            Self::NameNode(error) => match error {
                NnFailure::Connect | NnFailure::Io | NnFailure::Eof => Class::Network,
                NnFailure::Canceled => Class::Canceled,
                NnFailure::Revoked => Class::Revoked,
                NnFailure::Clock => Class::EnvironmentPolicy,
                NnFailure::Expired | NnFailure::WrongCredential => Class::CredentialUnavailable,
                NnFailure::AccessDenied => Class::Permission,
                NnFailure::NotFound
                | NnFailure::NotDirectory
                | NnFailure::UnresolvedPath
                | NnFailure::UnsupportedEntry(_)
                | NnFailure::UnsupportedPath
                | NnFailure::InvalidScope
                | NnFailure::WrongOperation => Class::Source,
                NnFailure::Limit(_) | NnFailure::Funding | NnFailure::Deadline => Class::Limit,
                NnFailure::Entropy => Class::Internal,
                _ => Class::Protection,
            },
        }
    }
}

pub(super) struct ObservedIo<'a, I> {
    io: &'a I,
    client: &'a str,
    rejection: AtomicU8,
    as_reply: AtomicBool,
    network_failed: AtomicBool,
    exchange_incomplete: AtomicBool,
}
impl<'a, I: TrackedIo> ObservedIo<'a, I> {
    pub(super) fn new(io: &'a I, client: &'a str) -> Self {
        Self {
            io,
            client,
            rejection: AtomicU8::new(0),
            as_reply: AtomicBool::new(false),
            network_failed: AtomicBool::new(false),
            exchange_incomplete: AtomicBool::new(false),
        }
    }
    pub(super) fn feedback(
        &self,
        failure: HdfsAccessFailure,
        authority_failure: Option<HdfsAccessFailure>,
    ) -> HdfsFailureClass {
        if authority_failure == Some(HdfsAccessFailure::Deadline)
            && self.exchange_incomplete.load(Ordering::Acquire)
        {
            // The outer operation deadline may win its select before the
            // pending socket can return Deadline. It is still a KDC timeout;
            // cancellation alone must not be treated as a network outage.
            return HdfsFailureClass::Network;
        }
        if self.network_failed.load(Ordering::Acquire)
            && matches!(
                failure,
                HdfsAccessFailure::Deadline
                    | HdfsAccessFailure::Authentication(AuthFailure::Provider(
                        HostFailure::Deadline | HostFailure::Transport
                    ))
            )
        {
            HdfsFailureClass::Network
        } else {
            failure.class()
        }
    }
    pub(super) fn failure(
        &self,
        error: AuthFailure,
        diagnostic: Option<FailureDiagnostic>,
    ) -> HdfsAccessFailure {
        if let Some(rejection) = HdfsKdcFailure::from_tag(self.rejection.load(Ordering::Acquire)) {
            return HdfsAccessFailure::Kdc(rejection);
        }
        if let Some(diagnostic) = diagnostic {
            if diagnostic.checked == Some(CheckedError::Algorithm) {
                return HdfsAccessFailure::Kdc(HdfsKdcFailure::EnctypePolicy);
            }
            // Outer identity and decrypted-schema failures have distinct
            // checkpoints. The remaining AS-library boundary includes wrong-key
            // decryption and post-decryption nonce/lifetime refusals. Pause it
            // conservatively; this diagnostic does not prove a bad saved key.
            if self.as_reply.load(Ordering::Acquire)
                && diagnostic.phase == KdcPhase::As
                && diagnostic.checkpoint == FailureCheckpoint::AsProcessing
                && diagnostic.failure == HostFailure::Protocol
                && diagnostic.checked.is_none()
            {
                return HdfsAccessFailure::Kdc(HdfsKdcFailure::AsReplyRejected);
            }
        }
        HdfsAccessFailure::Authentication(error)
    }
}
impl<I: TrackedIo> HostIo for ObservedIo<'_, I> {
    type Reply = I::Reply;
    fn checkpoint(&self) -> HostResult<CheckedTime> {
        self.io.checkpoint()
    }
    async fn exchange(
        &self,
        request: &[u8],
        allowance: ExchangeAllowance,
    ) -> HostResult<Self::Reply> {
        if request.first() == Some(&0x6c) {
            // A TGS request is emitted only after the provider admitted the AS
            // result. Cancellation after this point has a known KDC outcome.
            self.io.dispatch().result_known();
        }
        self.exchange_incomplete.store(true, Ordering::Release);
        let exchanged = self.io.exchange(request, allowance).await;
        self.exchange_incomplete.store(false, Ordering::Release);
        let reply = exchanged.inspect_err(|failure| {
            if matches!(failure, HostFailure::Transport | HostFailure::Deadline) {
                self.network_failed.store(true, Ordering::Release);
            }
        })?;
        if request.first() == Some(&0x6a) && reply.as_ref().first() == Some(&0x6b) {
            self.as_reply.store(true, Ordering::Release);
        }
        if reply.as_ref().len() <= allowance.max_reply_bytes
            && let Some(rejection) = matched_error(request, reply.as_ref(), self.client)
        {
            self.io.dispatch().result_known();
            self.rejection.store(rejection as u8, Ordering::Release);
            // All recognized terminal errors end this acquisition before any
            // provider compatibility loop. Foreign identities remain provider
            // OuterReplyPreflight/Identity failures and never pause the Binding.
            return Err(HostFailure::Protocol);
        }
        Ok(reply)
    }
}
/// Borrowed inspection of an already preflighted outbound AS request. This
/// recognizes PA-ENC-TIMESTAMP only; it grants no credential/reply admission.
pub(super) fn has_preauth_timestamp(request: &[u8]) -> bool {
    let inspect = || {
        let outer = fields::<5>(content(content(request, 0x6a)?, 0x30)?)?;
        let mut methods = content(outer[3]?, 0x30)?;
        while !methods.is_empty() {
            let (tag, method) = value(&mut methods)?;
            if tag != 0x30 {
                return None;
            }
            let method = fields::<3>(method)?;
            if integer(method[1]?)? == 2 {
                return Some(true);
            }
        }
        Some(false)
    };
    inspect().unwrap_or(false)
}
fn matched_error(request: &[u8], reply: &[u8], client: &str) -> Option<HdfsKdcFailure> {
    let request_tag = *request.first()?;
    if !matches!(request_tag, 0x6a | 0x6c) {
        return None;
    }
    let request = fields::<5>(content(content(request, request_tag)?, 0x30)?)?;
    let body = fields::<12>(content(request[4]?, 0x30)?)?;
    let realm = body[2]?;
    let service = body[3]?;
    let error = fields::<13>(content(content(reply, 0x7e)?, 0x30)?)?;
    if unsigned_integer(error[0]?)? != 5
        || unsigned_integer(error[1]?)? != 30
        || error[9]? != realm
        || !same_principal(error[10]?, service)
        || error[7].is_some_and(|actual| actual != realm)
        || error[8].is_some_and(|actual| !principal_text(actual, client))
        || (request_tag == 0x6a && !principal_text(body[1]?, client))
    {
        return None;
    }
    // A matched authentication refusal is sufficient for conservative pause,
    // even if unrelated metadata is noncanonical or unsupported. This refuses
    // the acquisition; it never admits malformed credentials or foreign peers.
    match unsigned_integer(error[6]?)? {
        24 => return Some(HdfsKdcFailure::Preauthentication),
        6 => return Some(HdfsKdcFailure::ClientUnknown),
        18 => return Some(HdfsKdcFailure::ClientRevoked),
        23 => return Some(HdfsKdcFailure::KeyExpired),
        _ => {}
    }
    complete(reply)?;
    if !time(error[4]?)
        || error[2].is_some_and(|value| !time(value))
        || error[3].is_some_and(|value| integer(value).is_none_or(|value| value >= 1_000_000))
        || integer(error[5]?)? >= 1_000_000
        || error[11].is_some_and(|text| content(text, 0x1b).is_none_or(|text| text.len() > 1024))
    {
        return None;
    }
    if let Some(data) = error[12] {
        padata(content(data, 4)?)?;
    }
    Some(match integer(error[6]?)? {
        24 => HdfsKdcFailure::Preauthentication,
        6 => HdfsKdcFailure::ClientUnknown,
        18 => HdfsKdcFailure::ClientRevoked,
        23 => HdfsKdcFailure::KeyExpired,
        37 => HdfsKdcFailure::ClockSkew,
        14 => HdfsKdcFailure::EnctypePolicy,
        25 => {
            // HD-8 includes the empty ETYPE-INFO2 case. A complete selected
            // enctype list with no20 is also policy refusal, never key retry.
            if !missing_enctype20(error[12]?)? {
                return None;
            }
            HdfsKdcFailure::EnctypePolicy
        }
        _ => HdfsKdcFailure::OtherRefusal,
    })
}
// These are the existing selected provider preflight ceilings, not new policy
// values (third_party/krb5/src/client/host/wire.rs). This recognizer accepts only
// that bounded KRB-ERROR schema for policy/environment classification. Matched
// authentication refusals use the conservative identity-only path above.
fn complete(bytes: &[u8]) -> Option<()> {
    fn walk(mut bytes: &[u8], depth: usize, nodes: &mut usize) -> Option<()> {
        if depth > 16 {
            return None;
        }
        while !bytes.is_empty() {
            *nodes += 1;
            if *nodes > 4096 {
                return None;
            }
            let (tag, item) = value(&mut bytes)?;
            if tag & 0x20 != 0 {
                walk(item, depth + 1, nodes)?;
            } else if tag == 2
                && (item.is_empty()
                    || item.len() > 9
                    || (item.len() > 1 && item[0] == 0 && item[1] & 128 == 0)
                    || (item.len() > 1 && item[0] == 255 && item[1] & 128 != 0))
            {
                return None;
            }
        }
        Some(())
    }
    if bytes.is_empty() || bytes.len() > 64 * 1024 {
        return None;
    }
    walk(bytes, 0, &mut 0)
}
fn time(bytes: &[u8]) -> bool {
    content(bytes, 0x18).is_some_and(|bytes| {
        bytes.len() == 15 && bytes[14] == b'Z' && bytes[..14].iter().all(u8::is_ascii_digit)
    })
}
fn padata(bytes: &[u8]) -> Option<()> {
    complete(bytes)?;
    let mut methods = content(bytes, 0x30)?;
    let mut seen = [0u32; 32];
    let mut count = 0;
    let mut total = 0usize;
    while !methods.is_empty() {
        if count == seen.len() {
            return None;
        }
        let (tag, item) = value(&mut methods)?;
        if tag != 0x30 {
            return None;
        }
        let pa = fields::<3>(item)?;
        if pa[0].is_some() {
            return None;
        }
        let kind = integer(pa[1]?)?;
        if seen[..count].contains(&kind) {
            return None;
        }
        seen[count] = kind;
        count += 1;
        let item = content(pa[2]?, 4)?;
        total = total.checked_add(item.len())?;
        if total > 16 * 1024 {
            return None;
        }
        match kind {
            11 | 19 => {
                complete(item)?;
                let mut entries = content(item, 0x30)?;
                let mut count = 0;
                while !entries.is_empty() {
                    count += 1;
                    if count > 16 {
                        return None;
                    }
                    let (tag, item) = value(&mut entries)?;
                    if tag != 0x30 {
                        return None;
                    }
                    let fields = fields::<3>(item)?;
                    u16::try_from(integer(fields[0]?)?).ok()?;
                    if let Some(salt) = fields[1]
                        && content(salt, if kind == 19 { 0x1b } else { 4 })?.len() > 1024
                    {
                        return None;
                    }
                    if let Some(params) = fields[2]
                        && (kind != 19 || content(params, 4)?.len() != 4)
                    {
                        return None;
                    }
                }
            }
            3 | 133 if item.len() <= 4096 => {}
            2 | 136 if item.is_empty() => {}
            149 => {
                complete(item)?;
                let fields = fields::<2>(content(item, 0x30)?)?;
                if integer(fields[0]?)? != 20 || content(fields[1]?, 4)?.len() != 24 {
                    return None;
                }
            }
            _ => return None,
        }
    }
    Some(())
}
fn missing_enctype20(data: &[u8]) -> Option<bool> {
    let mut methods = content(content(data, 4)?, 0x30)?;
    let mut info1 = None;
    let mut info2 = None;
    while !methods.is_empty() {
        let (tag, method) = value(&mut methods)?;
        if tag != 0x30 {
            return None;
        }
        let pa = fields::<3>(method)?;
        let kind = integer(pa[1]?)?;
        if matches!(kind, 11 | 19) {
            let mut entries = content(content(pa[2]?, 4)?, 0x30)?;
            let mut supported = false;
            while !entries.is_empty() {
                let (tag, entry) = value(&mut entries)?;
                if tag != 0x30 {
                    return None;
                }
                let entry = fields::<3>(entry)?;
                supported |= integer(entry[0]?)? == 20;
            }
            let info = if kind == 19 { &mut info2 } else { &mut info1 };
            if info.replace(supported).is_some() {
                return None;
            }
        }
    }
    info2.or(info1).map(|supported| !supported)
}
fn principal_text(actual: &[u8], expected: &str) -> bool {
    let check = || {
        let (name, _) = expected.rsplit_once('@')?;
        let actual = fields::<2>(content(actual, 0x30)?)?;
        if !(1..=3).contains(&unsigned_integer(actual[0]?)?) {
            return None;
        }
        let mut components = content(actual[1]?, 0x30)?;
        for expected in name.split('/') {
            let (tag, actual) = value(&mut components)?;
            if tag != 0x1b || actual != expected.as_bytes() {
                return None;
            }
        }
        components.is_empty().then_some(())
    };
    check().is_some()
}
fn same_principal(actual: &[u8], expected: &[u8]) -> bool {
    let check = || {
        let actual = fields::<2>(content(actual, 0x30)?)?;
        let expected = fields::<2>(content(expected, 0x30)?)?;
        Some((1..=3).contains(&unsigned_integer(actual[0]?)?) && actual[1]? == expected[1]?)
    };
    check().unwrap_or(false)
}
fn unsigned_integer(bytes: &[u8]) -> Option<u32> {
    let bytes = content(bytes, 2)?;
    if bytes.is_empty() || bytes[0] & 0x80 != 0 {
        return None;
    }
    bytes.iter().try_fold(0u32, |number, byte| {
        number.checked_mul(256)?.checked_add(u32::from(*byte))
    })
}
fn integer(bytes: &[u8]) -> Option<u32> {
    let bytes = content(bytes, 2)?;
    if bytes.is_empty()
        || bytes[0] & 0x80 != 0
        || (bytes.len() > 1 && bytes[0] == 0 && bytes[1] & 0x80 == 0)
    {
        return None;
    }
    bytes.iter().try_fold(0u32, |number, byte| {
        number.checked_mul(256)?.checked_add(u32::from(*byte))
    })
}
fn fields<const N: usize>(mut bytes: &[u8]) -> Option<[Option<&[u8]>; N]> {
    let mut fields = [None; N];
    let mut previous = None;
    while !bytes.is_empty() {
        let (tag, item) = value(&mut bytes)?;
        if tag & 0xe0 != 0xa0 || previous.is_some_and(|old| tag <= old) {
            return None;
        }
        *fields.get_mut(usize::from(tag & 0x1f))? = Some(item);
        previous = Some(tag);
    }
    Some(fields)
}
fn content(mut bytes: &[u8], tag: u8) -> Option<&[u8]> {
    let (actual, item) = value(&mut bytes)?;
    (actual == tag && bytes.is_empty()).then_some(item)
}
fn value<'a>(input: &mut &'a [u8]) -> Option<(u8, &'a [u8])> {
    let (&tag, rest) = input.split_first()?;
    let (&first, mut rest) = rest.split_first()?;
    let length = if first < 128 {
        usize::from(first)
    } else {
        let count = usize::from(first & 0x7f);
        if count == 0 || count > std::mem::size_of::<usize>() {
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
    let item = rest.get(..length)?;
    *input = rest.get(length..)?;
    Some((tag, item))
}
#[cfg(test)]
mod tests;
