//! Source prototype of the normal RFC 4752 Kerberos SASL mechanism.
//!
//! The caller must already authorize and admit the supplied service credential.
//! This module does not implement credential import, KDC access, transport,
//! production source authority, cancellation, or secret zeroization.

use core::fmt;

use krb5::checked::{CheckedServiceCredential, CheckedTime};
use krb5::initiator::{
    GSS_C_CONF_FLAG, GSS_C_INTEG_FLAG, GSS_C_MUTUAL_FLAG, GSS_C_REPLAY_FLAG, GSS_C_SEQUENCE_FLAG,
};
use krb5::token::{
    ContextKey, FLAG_ACCEPTOR_SUBKEY, FLAG_SEALED, FLAG_SENT_BY_ACCEPTOR, PerMessageTokens, Role,
    Verified,
};
use krb5::{InitiatorContext, Principal};

pub const MAX_TICKET_BYTES: usize = 16 * 1024;
pub const MAX_CONTROL_TOKEN_BYTES: usize = 64 * 1024;
pub const MAX_PROTECTED_TOKEN_BYTES: usize = 64 * 1024;
pub const MAX_PLAINTEXT_BYTES: usize = 16 * 1024;

const MAX_PRINCIPAL_BYTES: usize = 1024;
const MAX_PRINCIPAL_PART_BYTES: usize = 255;
const MAX_CLIENT_COMPONENTS: usize = 8;
const ENCTYPE: i32 = 20;
const SESSION_KEY_BYTES: usize = 32;
const SASL_CONFIDENTIALITY: u8 = 0x04;
const NEGOTIATION_PLAINTEXT_BYTES: usize = 4;
const NEGOTIATION_TOKEN_BYTES: usize = 44;
// Fixed krb5 1.0.0 emit_wrap: header + confounder + protected header + HMAC.
/// Exact selected-provider sealed-token overhead, shared by preflight callers.
pub const SEALED_OVERHEAD_BYTES: usize = 16 + 16 + 16 + 24;
const LOCAL_RECEIVE_TOKEN_BYTES: usize = MAX_PLAINTEXT_BYTES + SEALED_OVERHEAD_BYTES;
// ADR-0250: the NN advertises this fixed receive-only profile. Public/default
// SASL construction (including DN), sends and handshake bounds stay unchanged.
pub(crate) const NAMENODE_RECEIVE_PLAINTEXT_BYTES: usize = 1024 * 1024;
pub(crate) const NAMENODE_RECEIVE_TOKEN_BYTES: usize =
    NAMENODE_RECEIVE_PLAINTEXT_BYTES + SEALED_OVERHEAD_BYTES;
const _: () = assert!(NAMENODE_RECEIVE_TOKEN_BYTES < 1 << 24);
#[derive(Clone, Copy)]
enum ReceiveProfile {
    Standard,
    NameNode,
}
impl ReceiveProfile {
    const fn plaintext_bytes(self) -> usize {
        match self {
            Self::Standard => MAX_PLAINTEXT_BYTES,
            Self::NameNode => NAMENODE_RECEIVE_PLAINTEXT_BYTES,
        }
    }
    const fn token_bytes(self) -> usize {
        self.plaintext_bytes() + SEALED_OVERHEAD_BYTES
    }
}
const REQUESTED_FLAGS: u32 = GSS_C_MUTUAL_FLAG
    | GSS_C_REPLAY_FLAG
    | GSS_C_SEQUENCE_FLAG
    | GSS_C_CONF_FLAG
    | GSS_C_INTEG_FLAG;

type MessageTokens = PerMessageTokens<ContextKey>;

/// Phases contain no credentials or protocol bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    AwaitApRep,
    AwaitLayerOffer,
    AwaitServerSuccess,
    AuthConf,
    Terminal,
}

/// Fixed errors deliberately omit upstream messages and secret material.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Closed,
    Transport,
    WrongPhase,
    InvalidTime,
    Expired,
    CredentialShape,
    CredentialPolicy,
    PrincipalShape,
    ControlTokenBounds,
    ContextStart,
    ContextReply,
    ContextIncomplete,
    ContextFlags,
    ContextKeyPolicy,
    MissingReceiveSequence,
    InternalState,
    NegotiationTokenBounds,
    NegotiationProtection,
    NegotiationPayload,
    ConfidentialityUnavailable,
    PeerMaximum,
    Sequence,
    SequenceExhausted,
    OutputBounds,
    ApplicationBounds,
    ApplicationProtection,
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::Closed => "mechanism closed",
            Self::Transport => "transport failed",
            Self::WrongPhase => "operation does not match mechanism phase",
            Self::InvalidTime => "caller time is invalid or moved backwards",
            Self::Expired => "credential is not currently valid",
            Self::CredentialShape => "credential fields exceed prototype bounds",
            Self::CredentialPolicy => "credential does not meet prototype policy",
            Self::PrincipalShape => "principal fields do not meet prototype bounds",
            Self::ControlTokenBounds => "control token exceeds prototype bounds",
            Self::ContextStart => "context initiation failed",
            Self::ContextReply => "context reply verification failed",
            Self::ContextIncomplete => "mutual context is incomplete",
            Self::ContextFlags => "requested context flags do not match prototype policy",
            Self::ContextKeyPolicy => "context key does not meet prototype policy",
            Self::MissingReceiveSequence => "context lacks an initial receive sequence",
            Self::InternalState => "mechanism state is incomplete",
            Self::NegotiationTokenBounds => "layer token does not meet prototype bounds",
            Self::NegotiationProtection => "layer token protection failed",
            Self::NegotiationPayload => "layer offer does not have four octets",
            Self::ConfidentialityUnavailable => "peer did not offer confidentiality",
            Self::PeerMaximum => "peer protected-token maximum is unusable",
            Self::Sequence => "authenticated sequence does not match the next sequence",
            Self::SequenceExhausted => "sequence space exhausted",
            Self::OutputBounds => "generated token does not meet prototype bounds",
            Self::ApplicationBounds => "application record exceeds prototype bounds",
            Self::ApplicationProtection => "application record protection failed",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for Failure {}

/// A single outbound token. No Debug or Clone implementation is provided.
pub struct OutboundToken {
    bytes: Vec<u8>,
}

impl OutboundToken {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Authenticated plaintext remains private until this owning value is returned.
/// Ordinary Drop does not guarantee erasure.
pub struct Plaintext {
    bytes: Vec<u8>,
}

impl Plaintext {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

/// Public limits are metadata, never a credential/source authorization grant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NegotiatedLimits {
    pub peer_advertised_token_max: u32,
    pub effective_send_token_max: usize,
    pub effective_send_plaintext_max: usize,
    pub local_advertised_receive_token_max: usize,
}

/// The flag getter reports requested flags, not a peer-negotiated flag set.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ContextObservation {
    pub requested_flags: u32,
    pub message_key_enctype: i32,
    pub expected_encryption_key_bytes: usize,
    pub has_acceptor_subkey: bool,
    pub initial_send_sequence: u64,
    pub initial_receive_sequence: u64,
}

/// Single-owner mechanism; all operations require exclusive mutable access.
/// The candidate's private key owners use ordinary Drop, not verified erasure.
pub struct Mechanism {
    phase: Phase,
    receive_profile: ReceiveProfile,
    context: Option<InitiatorContext>,
    tokens: Option<MessageTokens>,
    send_sequence: Option<u64>,
    receive_sequence: Option<u64>,
    observation: Option<ContextObservation>,
    limits: Option<NegotiatedLimits>,
    expires_at: i64,
    last_caller_time: i64,
    first_failure: Option<Failure>,
}

impl Mechanism {
    /// The Host must already admit exact identities, actual Ticket DER,
    /// provenance, service-only authority and expiry before this call.
    /// `now` comes from the caller's trusted clock; this is not a clock grant.
    pub fn start_pre_authorized(
        credential: &CheckedServiceCredential,
        admitted_time: CheckedTime,
    ) -> Result<(Self, OutboundToken), Failure> {
        Self::start_with_receive_profile(credential, admitted_time, ReceiveProfile::Standard)
    }

    pub(crate) fn start_namenode_pre_authorized(
        credential: &CheckedServiceCredential,
        admitted_time: CheckedTime,
    ) -> Result<(Self, OutboundToken), Failure> {
        Self::start_with_receive_profile(credential, admitted_time, ReceiveProfile::NameNode)
    }

    fn start_with_receive_profile(
        credential: &CheckedServiceCredential,
        admitted_time: CheckedTime,
        receive_profile: ReceiveProfile,
    ) -> Result<(Self, OutboundToken), Failure> {
        let now = admitted_time.seconds();
        credential
            .validate_at(admitted_time)
            .map_err(|_| Failure::Expired)?;
        validate_principal(credential.client(), false)?;
        validate_principal(credential.service(), true)?;
        let (context, bytes) = InitiatorContext::new_checked(credential, admitted_time)
            .map_err(|_| Failure::ContextStart)?;
        if bytes.is_empty() || bytes.len() > MAX_CONTROL_TOKEN_BYTES {
            return Err(Failure::OutputBounds);
        }
        let mechanism = Self {
            phase: Phase::AwaitApRep,
            receive_profile,
            context: Some(context),
            tokens: None,
            send_sequence: None,
            receive_sequence: None,
            observation: None,
            limits: None,
            expires_at: credential.endtime(),
            last_caller_time: now,
            first_failure: None,
        };
        Ok((mechanism, OutboundToken { bytes }))
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn first_failure(&self) -> Option<Failure> {
        self.first_failure
    }

    pub fn context_observation(&self) -> Option<ContextObservation> {
        self.observation
    }

    pub fn negotiated_limits(&self) -> Option<NegotiatedLimits> {
        self.limits
    }

    /// Verify the one normal AP-REP and produce the empty SASL continuation.
    pub fn receive_ap_rep(&mut self, token: &[u8], now: i64) -> Result<OutboundToken, Failure> {
        let result = self.receive_ap_rep_inner(token, now);
        self.finish_operation(result)
    }

    fn receive_ap_rep_inner(&mut self, token: &[u8], now: i64) -> Result<OutboundToken, Failure> {
        self.guard(Phase::AwaitApRep, now)?;
        if token.is_empty() || token.len() > MAX_CONTROL_TOKEN_BYTES {
            return Err(Failure::ControlTokenBounds);
        }
        let context = self.context.as_mut().ok_or(Failure::InternalState)?;
        context.step(token).map_err(|_| Failure::ContextReply)?;
        if !context.is_established() {
            return Err(Failure::ContextIncomplete);
        }
        if context.flags() != REQUESTED_FLAGS {
            return Err(Failure::ContextFlags);
        }
        let tokens = context
            .per_message_tokens()
            .map_err(|_| Failure::ContextKeyPolicy)?;
        let enctype = tokens.crypto().enctype();
        if !matches!(tokens.role(), Role::Initiator)
            || enctype.as_i32() != ENCTYPE
            || enctype.ke_len() != SESSION_KEY_BYTES
        {
            return Err(Failure::ContextKeyPolicy);
        }
        let receive_sequence = context.recv_seq().ok_or(Failure::MissingReceiveSequence)?;
        let send_sequence = context.send_seq();
        self.observation = Some(ContextObservation {
            requested_flags: context.flags(),
            message_key_enctype: enctype.as_i32(),
            expected_encryption_key_bytes: enctype.ke_len(),
            has_acceptor_subkey: context.has_acceptor_subkey(),
            initial_send_sequence: send_sequence,
            initial_receive_sequence: receive_sequence,
        });
        self.send_sequence = Some(send_sequence);
        self.receive_sequence = Some(receive_sequence);
        self.tokens = Some(tokens);
        self.context = None;
        self.phase = Phase::AwaitLayerOffer;
        Ok(OutboundToken { bytes: Vec::new() })
    }

    /// Receive the normal integrity-protected offer and select auth-conf.
    pub fn receive_layer_offer(
        &mut self,
        token: &[u8],
        now: i64,
    ) -> Result<OutboundToken, Failure> {
        let result = self.receive_layer_offer_inner(token, now);
        self.finish_operation(result)
    }

    fn receive_layer_offer_inner(
        &mut self,
        token: &[u8],
        now: i64,
    ) -> Result<OutboundToken, Failure> {
        self.guard(Phase::AwaitLayerOffer, now)?;
        if token.len() != NEGOTIATION_TOKEN_BYTES {
            return Err(Failure::NegotiationTokenBounds);
        }
        let tokens = self.tokens.as_ref().ok_or(Failure::InternalState)?;
        let verified = tokens
            .verify_wrap_unsealed(token)
            .map_err(|_| Failure::NegotiationProtection)?;
        self.check_verified(&verified, false)?;
        if verified.message.len() != NEGOTIATION_PLAINTEXT_BYTES {
            return Err(Failure::NegotiationPayload);
        }
        if verified.message[0] & SASL_CONFIDENTIALITY == 0 {
            return Err(Failure::ConfidentialityUnavailable);
        }
        let peer_max = u32::from_be_bytes([
            0,
            verified.message[1],
            verified.message[2],
            verified.message[3],
        ]);
        let effective_max = (peer_max as usize)
            .min(MAX_PROTECTED_TOKEN_BYTES)
            .min(LOCAL_RECEIVE_TOKEN_BYTES);
        let plaintext_max = effective_max
            .checked_sub(SEALED_OVERHEAD_BYTES)
            .filter(|maximum| *maximum > 0)
            .ok_or(Failure::PeerMaximum)?;
        let receive_next = self.next_receive_sequence()?;
        let (send, send_next) = self.next_send_sequence()?;
        let local_max = u32::try_from(self.receive_profile.token_bytes())
            .map_err(|_| Failure::InternalState)?;
        let local_bytes = local_max.to_be_bytes();
        let selection = [
            SASL_CONFIDENTIALITY,
            local_bytes[1],
            local_bytes[2],
            local_bytes[3],
        ];
        // No authorization identity follows: impersonation is outside this slice.
        let bytes = tokens
            .emit_wrap_unsealed(send, &selection, 0)
            .map_err(|_| Failure::NegotiationProtection)?;
        if bytes.len() != NEGOTIATION_TOKEN_BYTES {
            return Err(Failure::OutputBounds);
        }
        self.receive_sequence = Some(receive_next);
        self.send_sequence = Some(send_next);
        self.limits = Some(NegotiatedLimits {
            peer_advertised_token_max: peer_max,
            effective_send_token_max: effective_max,
            effective_send_plaintext_max: plaintext_max.min(MAX_PLAINTEXT_BYTES),
            local_advertised_receive_token_max: self.receive_profile.token_bytes(),
        });
        self.phase = Phase::AwaitServerSuccess;
        Ok(OutboundToken { bytes })
    }

    /// The transport owner must confirm complete selection write and a genuine
    /// successful outer SASL terminal event. This call verifies only local phase.
    pub fn confirm_server_success(&mut self, now: i64) -> Result<(), Failure> {
        let result = self.guard(Phase::AwaitServerSuccess, now);
        let result = result.map(|()| self.phase = Phase::AuthConf);
        self.finish_operation(result)
    }

    pub fn seal_application(
        &mut self,
        plaintext: &[u8],
        now: i64,
    ) -> Result<OutboundToken, Failure> {
        let result = self.seal_application_inner(plaintext, now);
        self.finish_operation(result)
    }

    fn seal_application_inner(
        &mut self,
        plaintext: &[u8],
        now: i64,
    ) -> Result<OutboundToken, Failure> {
        self.guard(Phase::AuthConf, now)?;
        let limits = self.limits.ok_or(Failure::InternalState)?;
        let expected_length = plaintext
            .len()
            .checked_add(SEALED_OVERHEAD_BYTES)
            .ok_or(Failure::ApplicationBounds)?;
        if plaintext.len() > MAX_PLAINTEXT_BYTES
            || plaintext.len() > limits.effective_send_plaintext_max
            || expected_length > limits.effective_send_token_max
            || expected_length > MAX_PROTECTED_TOKEN_BYTES
        {
            return Err(Failure::ApplicationBounds);
        }
        let (send, send_next) = self.next_send_sequence()?;
        let tokens = self.tokens.as_ref().ok_or(Failure::InternalState)?;
        let bytes = tokens
            .emit_wrap(send, plaintext)
            .map_err(|_| Failure::ApplicationProtection)?;
        if bytes.len() != expected_length {
            return Err(Failure::OutputBounds);
        }
        self.send_sequence = Some(send_next);
        Ok(OutboundToken { bytes })
    }

    pub fn open_application(&mut self, token: &[u8], now: i64) -> Result<Plaintext, Failure> {
        let result = self.open_application_inner(token, now);
        self.finish_operation(result)
    }

    fn open_application_inner(&mut self, token: &[u8], now: i64) -> Result<Plaintext, Failure> {
        self.guard(Phase::AuthConf, now)?;
        if token.len() < SEALED_OVERHEAD_BYTES || token.len() > self.receive_profile.token_bytes() {
            return Err(Failure::ApplicationBounds);
        }
        let receive_next = self.next_receive_sequence()?;
        let tokens = self.tokens.as_ref().ok_or(Failure::InternalState)?;
        let verified = tokens
            .unwrap(token)
            .map_err(|_| Failure::ApplicationProtection)?;
        self.check_verified(&verified, true)?;
        if verified.message.len() > self.receive_profile.plaintext_bytes() {
            return Err(Failure::ApplicationBounds);
        }
        self.receive_sequence = Some(receive_next);
        Ok(Plaintext {
            bytes: verified.message,
        })
    }

    /// A generated token must never be retried after an unsuccessful or partial
    /// write. The transport owner reports that outcome through this method.
    pub fn transport_failed(&mut self) -> Failure {
        self.terminate(Failure::Transport)
    }

    pub fn close(&mut self) {
        self.terminate(Failure::Closed);
    }

    fn guard(&mut self, expected: Phase, now: i64) -> Result<(), Failure> {
        if let Some(first) = self.first_failure {
            return Err(first);
        }
        if self.phase != expected {
            return Err(Failure::WrongPhase);
        }
        if now < 0 || now < self.last_caller_time {
            return Err(Failure::InvalidTime);
        }
        if now >= self.expires_at {
            return Err(Failure::Expired);
        }
        self.last_caller_time = now;
        Ok(())
    }

    fn check_verified(&self, verified: &Verified, sealed: bool) -> Result<(), Failure> {
        let observation = self.observation.ok_or(Failure::InternalState)?;
        let mut expected_flags = FLAG_SENT_BY_ACCEPTOR;
        if observation.has_acceptor_subkey {
            expected_flags |= FLAG_ACCEPTOR_SUBKEY;
        }
        if sealed {
            expected_flags |= FLAG_SEALED;
        }
        if verified.flags != expected_flags {
            return Err(if sealed {
                Failure::ApplicationProtection
            } else {
                Failure::NegotiationProtection
            });
        }
        if Some(verified.seq) != self.receive_sequence {
            return Err(Failure::Sequence);
        }
        Ok(())
    }

    fn next_receive_sequence(&self) -> Result<u64, Failure> {
        self.receive_sequence
            .ok_or(Failure::InternalState)?
            .checked_add(1)
            .ok_or(Failure::SequenceExhausted)
    }

    fn next_send_sequence(&self) -> Result<(u64, u64), Failure> {
        let current = self.send_sequence.ok_or(Failure::InternalState)?;
        let next = current.checked_add(1).ok_or(Failure::SequenceExhausted)?;
        Ok((current, next))
    }

    fn finish_operation<T>(&mut self, result: Result<T, Failure>) -> Result<T, Failure> {
        match result {
            Ok(value) => Ok(value),
            Err(failure) => Err(self.terminate(failure)),
        }
    }

    fn terminate(&mut self, failure: Failure) -> Failure {
        let first = *self.first_failure.get_or_insert(failure);
        self.phase = Phase::Terminal;
        self.context = None;
        self.tokens = None;
        self.send_sequence = None;
        self.receive_sequence = None;
        self.observation = None;
        self.limits = None;
        first
    }
}

fn validate_principal(principal: &Principal, service: bool) -> Result<(), Failure> {
    if principal.name_type < 0
        || principal.realm.is_empty()
        || principal.realm.len() > MAX_PRINCIPAL_PART_BYTES
        || principal.components.is_empty()
        || principal.components.len() > MAX_CLIENT_COMPONENTS
        || (service && principal.components.len() != 2)
        || principal.realm.chars().any(char::is_control)
    {
        return Err(Failure::PrincipalShape);
    }
    if service
        && principal
            .components
            .first()
            .is_some_and(|part| part == "krbtgt")
    {
        return Err(Failure::CredentialPolicy);
    }
    let mut total = principal.realm.len();
    for component in &principal.components {
        if component.is_empty()
            || component.len() > MAX_PRINCIPAL_PART_BYTES
            || component.chars().any(char::is_control)
        {
            return Err(Failure::PrincipalShape);
        }
        total = total
            .checked_add(component.len())
            .ok_or(Failure::PrincipalShape)?;
        if total > MAX_PRINCIPAL_BYTES {
            return Err(Failure::PrincipalShape);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "mechanism_tests.rs"]
pub(crate) mod tests;
