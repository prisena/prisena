//! Excluded compile-only API probe: no entry point, fixtures or runtime execution.
//! These signatures demonstrate API availability, not credential admission,
//! negotiated protection, bounded allocation, sequence enforcement or cleanup.

use krb5::initiator::{
    GSS_C_CONF_FLAG, GSS_C_INTEG_FLAG, GSS_C_MUTUAL_FLAG, GSS_C_REPLAY_FLAG, GSS_C_SEQUENCE_FLAG,
};
use krb5::token::{ContextKey, PerMessageTokens, TokenError, Verified};
use krb5::{ClientError, Credentials, InitiatorContext};

pub type MessageTokens = PerMessageTokens<ContextKey>;

pub struct ContextObservation {
    pub established: bool,
    // The upstream getter reports requested flags, not peer-negotiated evidence.
    pub requested_flags: u32,
    pub has_acceptor_subkey: bool,
    pub message_key_enctype: i32,
    pub send_sequence: u64,
    pub receive_sequence: Option<u64>,
}

pub fn begin_with_supplied_service_credential(
    credential: &Credentials,
) -> Result<(InitiatorContext, Vec<u8>), ClientError> {
    InitiatorContext::new(
        credential,
        GSS_C_MUTUAL_FLAG
            | GSS_C_REPLAY_FLAG
            | GSS_C_SEQUENCE_FLAG
            | GSS_C_CONF_FLAG
            | GSS_C_INTEG_FLAG,
    )
}

pub fn consume_peer_reply(context: &mut InitiatorContext, reply: &[u8]) -> Result<(), ClientError> {
    context.step(reply)
}

pub fn observe_context(context: &InitiatorContext) -> Result<ContextObservation, ClientError> {
    let tokens = context.per_message_tokens()?;
    Ok(ContextObservation {
        established: context.is_established(),
        requested_flags: context.flags(),
        has_acceptor_subkey: context.has_acceptor_subkey(),
        message_key_enctype: tokens.crypto().enctype().as_i32(),
        send_sequence: context.send_seq(),
        receive_sequence: context.recv_seq(),
    })
}

pub fn seal(
    tokens: &MessageTokens,
    sequence: u64,
    plaintext: &[u8],
) -> Result<Vec<u8>, TokenError> {
    tokens.emit_wrap(sequence, plaintext)
}

pub fn open(tokens: &MessageTokens, token: &[u8]) -> Result<Verified, TokenError> {
    tokens.unwrap(token)
}

pub fn sign(tokens: &MessageTokens, sequence: u64, message: &[u8]) -> Result<Vec<u8>, TokenError> {
    tokens.emit_mic(sequence, message)
}

pub fn verify(
    tokens: &MessageTokens,
    token: &[u8],
    message: &[u8],
) -> Result<Verified, TokenError> {
    tokens.verify_mic(token, message)
}

pub fn verified_metadata(value: &Verified) -> (u64, u8, usize) {
    (value.seq, value.flags, value.message.len())
}
