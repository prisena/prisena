use std::time::{Duration, SystemTime};

use krb5::{
    Principal,
    stock::{CheckedTime, Failure as ProviderFailure, Tickets},
};
use prisena_hdfs_contract::MinimumProtectionV2;
use tokio::net::TcpStream;
use tokio::time::Instant;
use zeroize::Zeroizing;

use super::{SaslFailure, SaslLayer, select_kerberos_offer, select_layer};
use crate::{
    Failure, LimitReason, NameNodeProtection, Operation, Result,
    client::{Response, SASL_CALL_ID, append_frame, parse_response, read_frame, request_header},
    proto::{self, Budget, Builder, Message},
};

const PREAMBLE: &[u8; 7] = b"hrpc\x09\x00\xdf";
const MAX_HANDSHAKE_FRAME: usize = 128 * 1024;
const APPLICATION_FRAME_OVERHEAD: usize = 16 * 1024;
const MAX_FRAMED_REPLY: usize = proto::MAX_LOGICAL + 4;
const SUCCESS: u64 = 0;
const NEGOTIATE: u64 = 1;
const INITIATE: u64 = 2;
const CHALLENGE: u64 = 3;
const RESPONSE: u64 = 4;
const WRAP: u64 = 5;

pub(crate) async fn open(
    operation: &mut Operation,
    stream: &TcpStream,
    tickets: &Tickets,
    client: &prisena_hdfs_contract::Principal,
    service: &prisena_hdfs_contract::Principal,
    minimum: MinimumProtectionV2,
    record_offer: impl FnOnce(NameNodeProtection),
) -> Result<SaslLayer> {
    let mut components = service.components();
    let protocol = components.next().ok_or(Failure::InvalidRequest)?;
    let server = components.next().ok_or(Failure::InvalidRequest)?;
    let client = Principal::new(1, client.components(), client.realm());
    let service = Principal::new(2, service.components(), service.realm());
    operation
        .write_all_checked(stream, PREAMBLE, || ticket_time(tickets).map(|_| ()))
        .await?;
    send(operation, stream, tickets, NEGOTIATE, None, None).await?;
    let offer = receive_control(operation, stream, tickets).await?;
    let negotiation = Message(offer.body());
    if negotiation.need_uint(2)? == SUCCESS {
        // A SIMPLE peer accepts the SASL preamble and returns SUCCESS without a GSS exchange.
        super::layer::validate_success(offer.body()).map_err(sasl_failure)?;
        return Err(Failure::KerberosAuthenticationMethod);
    }
    let selected =
        select_kerberos_offer(offer.body(), protocol, server).map_err(|error| match error {
            Failure::UnsupportedConfiguration => Failure::KerberosAuthenticationMethod,
            other => other,
        })?;
    let (exchange, initial) = tickets
        .start_name_node_gss(&client, &service, ticket_time(tickets)?)
        .map_err(|error| match error {
            ProviderFailure::Clock => Failure::CredentialExpired,
            _ => Failure::Protocol,
        })?;
    send(
        operation,
        stream,
        tickets,
        INITIATE,
        Some(&initial),
        Some(&selected),
    )
    .await?;

    let reply = receive_control(operation, stream, tickets).await?;
    let ap_rep = token(reply.body(), CHALLENGE)?;
    let context = exchange
        .accept(ap_rep, wall_clock()?)
        .map_err(|error| match error {
            ProviderFailure::Clock => Failure::CredentialExpired,
            _ => Failure::Protocol,
        })?;
    send(operation, stream, tickets, RESPONSE, Some(&[]), None).await?;

    let offer = receive_control(operation, stream, tickets).await?;
    let (selection, reply) = select_layer(
        context,
        token(offer.body(), CHALLENGE)?,
        minimum,
        wall_clock()?,
    )
    .map_err(sasl_failure)?;
    // Once the signed offer is verified, a lost socket cannot allow an
    // alternate NameNode to lower this operation's protection.
    record_offer(selection.protection());
    send(operation, stream, tickets, RESPONSE, Some(&reply), None).await?;

    let success = receive_control(operation, stream, tickets).await?;
    selection
        .confirm(success.body(), wall_clock()?)
        .map_err(sasl_failure)
}

async fn receive_control(
    operation: &mut Operation,
    stream: &TcpStream,
    tickets: &Tickets,
) -> Result<Response> {
    let frame = read_frame(operation, stream, MAX_HANDSHAKE_FRAME).await?;
    ticket_time(tickets)?;
    parse_response(frame, 0, &[], SASL_CALL_ID)
}

pub(crate) async fn write_rpc(
    operation: &mut Operation,
    stream: &TcpStream,
    layer: &mut SaslLayer,
    plaintext: &[u8],
) -> Result<()> {
    let Some(limits) = layer.limits().map_err(sasl_failure)? else {
        return operation
            .write_all_checked(stream, plaintext, || checkpoint(layer))
            .await;
    };
    for chunk in plaintext.chunks(limits.send_plaintext) {
        operation.checkpoint_request()?;
        let wrapped = layer.wrap(chunk, wall_clock()?).map_err(sasl_failure)?;
        let frame = sasl_packet(WRAP, Some(&wrapped), None)?;
        operation
            .write_all_checked(stream, &frame, || checkpoint(layer))
            .await?;
    }
    Ok(())
}

pub(crate) async fn read_rpc(
    operation: &mut Operation,
    stream: &TcpStream,
    layer: &mut SaslLayer,
    client: &[u8; 16],
    call: i32,
) -> Result<Response> {
    let Some(limits) = layer.limits().map_err(sasl_failure)? else {
        checkpoint(layer)?;
        let frame = read_frame(operation, stream, proto::MAX_LOGICAL).await?;
        checkpoint(layer)?;
        return parse_response(frame, 0, client, call);
    };
    let maximum = limits.receive_token + APPLICATION_FRAME_OVERHEAD;
    let mut plaintext = Zeroizing::new(Vec::new());
    loop {
        checkpoint(layer)?;
        let frame = read_frame(operation, stream, maximum).await?;
        let wrapped = parse_response(frame, 0, &[], SASL_CALL_ID)?;
        let fragment = layer
            .unwrap(token(wrapped.body(), WRAP)?, wall_clock()?)
            .map_err(sasl_failure)?;
        if append_reply_fragment(&mut plaintext, &fragment)? {
            return parse_response(plaintext, 4, client, call);
        }
    }
}

fn append_reply_fragment(plaintext: &mut Zeroizing<Vec<u8>>, fragment: &[u8]) -> Result<bool> {
    let size = plaintext.len() + fragment.len();
    if size > MAX_FRAMED_REPLY {
        return Err(Failure::Limit(LimitReason::ProtocolInput));
    }
    if size > plaintext.capacity() {
        let capacity = (2 * plaintext.capacity()).max(size).min(MAX_FRAMED_REPLY);
        let mut grown = Zeroizing::new(Vec::new());
        grown
            .try_reserve_exact(capacity)
            .map_err(|_| Failure::Allocation)?;
        grown.extend_from_slice(plaintext);
        *plaintext = grown;
    }
    plaintext.extend_from_slice(fragment);
    let Some(prefix) = plaintext.first_chunk::<4>() else {
        return Ok(false);
    };
    let length = u32::from_be_bytes(*prefix) as usize;
    if length > proto::MAX_LOGICAL {
        return Err(Failure::Limit(LimitReason::ProtocolInput));
    }
    if length == 0 || size > length + 4 {
        return Err(Failure::Protocol);
    }
    Ok(size == length + 4)
}

fn checkpoint(layer: &mut SaslLayer) -> Result<()> {
    layer.checkpoint(wall_clock()?).map_err(sasl_failure)
}

async fn send(
    operation: &mut Operation,
    stream: &TcpStream,
    tickets: &Tickets,
    state: u64,
    token: Option<&[u8]>,
    auth: Option<&[u8]>,
) -> Result<()> {
    let frame = sasl_packet(state, token, auth)?;
    operation
        .write_all_checked(stream, &frame, || ticket_time(tickets).map(|_| ()))
        .await
}

fn sasl_packet(state: u64, token: Option<&[u8]>, auth: Option<&[u8]>) -> Result<Vec<u8>> {
    let mut message = Builder::new();
    message.uint(2, state)?;
    if let Some(token) = token {
        message.bytes(3, token)?;
    }
    if let Some(auth) = auth {
        message.bytes(4, auth)?;
    }
    let mut body = Vec::new();
    proto::append_delimited(&mut body, &request_header(SASL_CALL_ID, -1, &[])?)?;
    proto::append_delimited(&mut body, &message.finish())?;
    let mut frame = Vec::new();
    append_frame(&mut frame, &body)?;
    Ok(frame)
}

fn token(message: &[u8], expected_state: u64) -> Result<&[u8]> {
    let fields = Message(message);
    fields.verify(&[1, 2, 3], &[], false, &mut Budget::default())?;
    if fields.uint(1)?.is_some_and(|version| version != 0) || fields.need_uint(2)? != expected_state
    {
        return Err(Failure::Protocol);
    }
    fields.need_bytes(3)
}

pub(crate) fn ticket_deadline(tickets: &Tickets) -> Result<Instant> {
    let monotonic_now = Instant::now();
    let now = ticket_time(tickets)?;
    let seconds = u64::try_from(tickets.expires_at() - now.seconds())
        .map_err(|_| Failure::CredentialExpired)?;
    let remaining = Duration::from_secs(seconds)
        .checked_sub(Duration::from_micros(u64::from(now.microseconds())))
        .filter(|time| !time.is_zero())
        .ok_or(Failure::CredentialExpired)?;
    monotonic_now
        .checked_add(remaining)
        .ok_or(Failure::Protocol)
}

pub(crate) fn ticket_time(tickets: &Tickets) -> Result<CheckedTime> {
    let now = wall_clock()?;
    if now.seconds() >= tickets.expires_at() {
        return Err(Failure::CredentialExpired);
    }
    Ok(now)
}

fn wall_clock() -> Result<CheckedTime> {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|_| Failure::Protocol)?;
    let seconds = i64::try_from(now.as_secs()).map_err(|_| Failure::Protocol)?;
    CheckedTime::new(seconds, now.subsec_micros()).map_err(|_| Failure::Protocol)
}

fn sasl_failure(error: SaslFailure) -> Failure {
    match error {
        SaslFailure::CredentialExpired => Failure::CredentialExpired,
        SaslFailure::ProtectionInsufficient(protection) => {
            Failure::KerberosProtectionInsufficient(protection)
        }
        SaslFailure::RecordLimit => Failure::Limit(LimitReason::ProtocolInput),
        SaslFailure::Protocol | SaslFailure::Closed => Failure::Protocol,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reassembles_one_rpc_across_a_split_prefix_and_protected_records() {
        let mut reply = Zeroizing::new(Vec::new());
        assert_eq!(append_reply_fragment(&mut reply, &[0, 0]), Ok(false));
        assert_eq!(append_reply_fragment(&mut reply, &[0, 3, b'a']), Ok(false));
        assert_eq!(append_reply_fragment(&mut reply, b"bc"), Ok(true));
        assert_eq!(&reply[4..], b"abc");
    }

    #[test]
    fn refuses_oversized_and_trailing_application_frames() {
        let oversized = (proto::MAX_LOGICAL as u32 + 1).to_be_bytes();
        assert_eq!(
            append_reply_fragment(&mut Zeroizing::new(Vec::new()), &oversized),
            Err(Failure::Limit(LimitReason::ProtocolInput))
        );
        assert_eq!(
            append_reply_fragment(
                &mut Zeroizing::new(Vec::new()),
                &[0, 0, 0, 2, b'a', b'b', b'c'],
            ),
            Err(Failure::Protocol)
        );
    }
}
