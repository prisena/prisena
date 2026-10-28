//! A finite, single-owner, read-only native NameNode RPC interoperability client.
//! This prototype has no application source authority or Host/Reader isolation.

use crate::auth::now;
use crate::error::{Error, Result};
use crate::host_io::Permit;
use crate::wire::{self, Builder, Fields};
use krb5::checked::CheckedServiceCredential;
use mechanism::{ContextObservation, Mechanism};
use rand::RngCore;
use std::io::{Cursor, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

const PROTOCOL: &str = "org.apache.hadoop.hdfs.protocol.ClientProtocol";
const MAX_FRAME: usize = 65_536;
const MAX_METADATA: usize = 2 * 1024 * 1024;
const MAX_FILE: u64 = 1024 * 1024;
const MAX_BLOCKS: usize = 16;
const SASL_CALL: u64 = (-33i32) as u32 as u64;

pub struct Token {
    pub identifier: Vec<u8>,
    pub password: Vec<u8>,
    pub kind: String,
    pub service: String,
}

pub struct Block {
    pub pool: String,
    pub id: u64,
    pub generation: u64,
    pub length: u64,
    pub offset: u64,
    pub token: Token,
    pub dn_ip: String,
    pub dn_port: u16,
    pub dn_uuid: String,
}

pub struct LocatedFile {
    pub length: u64,
    pub file_id: u64,
    pub block_size: u64,
    pub replication: u32,
    pub blocks: Vec<Block>,
}

pub struct NnClient {
    stream: TcpStream,
    mechanism: Mechanism,
    client_id: [u8; 16],
    next_call: i32,
    metadata_reserved: usize,
    metadata_wire_bytes: usize,
    protected_records: usize,
    privacy_records: usize,
    pending: Vec<u8>,
    pending_position: usize,
    deadline: Instant,
    failed: bool,
    // Last field: release only after the context and retained buffers.
    _payment: Permit,
}

fn required_uint(fields: &Fields<'_>, tag: u32) -> Result<u64> {
    fields.uint(tag)?.ok_or(Error("nn-required-field"))
}

fn required_bytes<'a>(fields: &Fields<'a>, tag: u32) -> Result<&'a [u8]> {
    fields.bytes(tag)?.ok_or(Error("nn-required-field"))
}

fn public_text(bytes: &[u8], maximum: usize, empty: bool) -> Result<String> {
    if bytes.len() > maximum || (!empty && bytes.is_empty()) {
        return Err(Error("nn-text-bound"));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Error("nn-text-utf8"))?;
    if text.chars().any(char::is_control) {
        return Err(Error("nn-text-shape"));
    }
    Ok(text.to_owned())
}

fn length_delimited<'a>(input: &'a [u8], position: &mut usize) -> Result<&'a [u8]> {
    let mut reader = Cursor::new(input.get(*position..).ok_or(Error("nn-delimited-bound"))?);
    let count = wire::read_varint(&mut reader)?;
    let consumed = usize::try_from(reader.position()).map_err(|_| Error("nn-delimited-bound"))?;
    let start = position
        .checked_add(consumed)
        .ok_or(Error("nn-delimited-bound"))?;
    let end = start
        .checked_add(count)
        .ok_or(Error("nn-delimited-bound"))?;
    let bytes = input.get(start..end).ok_or(Error("nn-delimited-eof"))?;
    *position = end;
    Ok(bytes)
}

fn append_delimited(output: &mut Vec<u8>, message: &[u8]) -> Result<()> {
    let prefix = wire::varint(message.len() as u64);
    let total = output
        .len()
        .checked_add(prefix.len())
        .and_then(|value| value.checked_add(message.len()))
        .ok_or(Error("nn-frame-bound"))?;
    if total > MAX_FRAME {
        return Err(Error("nn-frame-bound"));
    }
    output.extend_from_slice(&prefix);
    output.extend_from_slice(message);
    Ok(())
}

fn request_header(call: i32, retry: i32, client: &[u8]) -> Result<Vec<u8>> {
    let mut header = Builder::new();
    header.uint(1, 2)?;
    header.uint(2, 0)?;
    header.sint32(3, call)?;
    header.bytes(4, client)?;
    header.sint32(5, retry)?;
    Ok(header.finish())
}

fn check_response_header(input: &[u8], call: u64, client: Option<&[u8]>) -> Result<()> {
    let fields = Fields::parse(input)?;
    fields
        .only(&[1, 2, 3, 4, 5, 6, 7, 8, 9])
        .map_err(|_| Error("nn-field-set-1"))?;
    if required_uint(&fields, 1)? != call || required_uint(&fields, 2)? != 0 {
        return Err(Error("nn-rpc-status-or-call"));
    }
    // Error metadata never becomes user-visible text, even on a SUCCESS header.
    if fields.has(4) || fields.has(5) || fields.has(6) {
        return Err(Error("nn-rpc-error-metadata"));
    }
    let _ = fields.uint(3)?;
    let _ = fields.uint(8)?;
    let _ = fields.uint(9)?;
    if let Some(actual) = fields.bytes(7)?
        && client.is_some_and(|expected| expected != actual)
    {
        return Err(Error("nn-rpc-client-id"));
    }
    Ok(())
}

impl NnClient {
    pub fn connect(credential: &CheckedServiceCredential, payment: Permit) -> Result<Self> {
        if credential.service().components != ["nn", "localhost"]
            || credential.client().components != ["coexist"]
            || credential.client().realm != credential.service().realm
            || credential.client().realm != crate::auth::REALM
        {
            return Err(Error("nn-credential-identity"));
        }
        let (mechanism, initial) = Mechanism::start_pre_authorized(credential, now()?)
            .map_err(|_| Error("nn-gss-start"))?;
        let address: SocketAddr = "127.0.0.1:19100"
            .parse()
            .map_err(|_| Error("nn-fixed-address"))?;
        let stream = TcpStream::connect_timeout(&address, Duration::from_secs(3))
            .map_err(|_| Error("nn-connect"))?;
        if stream.peer_addr().map_err(|_| Error("nn-peer"))? != address {
            return Err(Error("nn-peer"));
        }
        stream
            .set_nodelay(true)
            .map_err(|_| Error("nn-socket-option"))?;
        let mut client_id = [0u8; 16];
        rand::rngs::OsRng
            .try_fill_bytes(&mut client_id)
            .map_err(|_| Error("nn-client-id-random"))?;
        let mut client = Self {
            stream,
            mechanism,
            client_id,
            next_call: 0,
            metadata_reserved: 0,
            metadata_wire_bytes: 0,
            protected_records: 0,
            privacy_records: 0,
            pending: Vec::new(),
            pending_position: 0,
            deadline: Instant::now() + Duration::from_secs(30),
            failed: false,
            _payment: payment,
        };
        let result = client.handshake(initial.as_bytes());
        // On handshake failure, retire this local token before Self/payment.
        drop(initial);
        if result.is_err() {
            client.poison();
        }
        result?;
        Ok(client)
    }

    fn poison(&mut self) {
        self.failed = true;
        self.mechanism.transport_failed();
        let _ = self.stream.shutdown(Shutdown::Both);
    }

    fn reserve(&mut self, count: usize) -> Result<()> {
        if self.failed {
            return Err(Error("nn-terminal"));
        }
        let remaining = self
            .deadline
            .checked_duration_since(Instant::now())
            .filter(|value| !value.is_zero())
            .ok_or(Error("nn-deadline"))?;
        let timeout = remaining.min(Duration::from_secs(10));
        self.stream
            .set_read_timeout(Some(timeout))
            .map_err(|_| Error("nn-read-timeout"))?;
        self.stream
            .set_write_timeout(Some(timeout))
            .map_err(|_| Error("nn-write-timeout"))?;
        let total = self
            .metadata_reserved
            .checked_add(count)
            .ok_or(Error("nn-metadata-bound"))?;
        if total > MAX_METADATA {
            return Err(Error("nn-metadata-bound"));
        }
        self.metadata_reserved = total;
        Ok(())
    }

    fn write_raw(&mut self, bytes: &[u8]) -> Result<()> {
        self.reserve(bytes.len())?;
        let mut position = 0;
        while position < bytes.len() {
            self.check_io_deadline()?;
            match self.stream.write(&bytes[position..]) {
                Ok(0) => return Err(Error("nn-write-zero")),
                Ok(count) => {
                    position += count;
                    self.metadata_wire_bytes += count;
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(Error("nn-write")),
            }
        }
        Ok(())
    }

    fn read_raw(&mut self, bytes: &mut [u8]) -> Result<()> {
        self.reserve(bytes.len())?;
        let mut position = 0;
        while position < bytes.len() {
            self.check_io_deadline()?;
            match self.stream.read(&mut bytes[position..]) {
                Ok(0) => return Err(Error("nn-read-eof")),
                Ok(count) => {
                    position += count;
                    self.metadata_wire_bytes += count;
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(Error("nn-read")),
            }
        }
        Ok(())
    }

    fn check_io_deadline(&self) -> Result<()> {
        let remaining = self
            .deadline
            .checked_duration_since(Instant::now())
            .filter(|value| !value.is_zero())
            .ok_or(Error("nn-deadline"))?;
        let timeout = remaining.min(Duration::from_secs(10));
        self.stream
            .set_read_timeout(Some(timeout))
            .map_err(|_| Error("nn-read-timeout"))?;
        self.stream
            .set_write_timeout(Some(timeout))
            .map_err(|_| Error("nn-write-timeout"))?;
        Ok(())
    }

    fn send_sasl(&mut self, state: u64, token: Option<&[u8]>, auth: Option<&[u8]>) -> Result<()> {
        let mut message = Builder::new();
        message.uint(2, state)?;
        if let Some(token) = token {
            message.bytes(3, token)?;
        }
        if let Some(auth) = auth {
            message.bytes(4, auth)?;
        }
        let mut body = Vec::new();
        append_delimited(&mut body, &request_header(-33, -1, &[])?)?;
        append_delimited(&mut body, &message.finish())?;
        self.write_raw(&(body.len() as u32).to_be_bytes())?;
        self.write_raw(&body)
    }

    fn receive_sasl(&mut self) -> Result<Vec<u8>> {
        let mut prefix = [0u8; 4];
        self.read_raw(&mut prefix)?;
        let length = u32::from_be_bytes(prefix) as usize;
        if length == 0 || length > MAX_FRAME {
            return Err(Error("nn-sasl-frame-bound"));
        }
        let mut body = vec![0u8; length];
        self.read_raw(&mut body)?;
        let mut position = 0;
        check_response_header(length_delimited(&body, &mut position)?, SASL_CALL, None)?;
        let message = length_delimited(&body, &mut position)?;
        if position != body.len() {
            return Err(Error("nn-sasl-trailing"));
        }
        Ok(message.to_vec())
    }

    fn challenge(&mut self) -> Result<Vec<u8>> {
        let message = self.receive_sasl()?;
        let fields = Fields::parse(&message)?;
        fields
            .only(&[1, 2, 3])
            .map_err(|_| Error("nn-field-set-2"))?;
        let _ = fields.uint(1)?;
        if required_uint(&fields, 2)? != 3 {
            return Err(Error("nn-sasl-challenge-state"));
        }
        Ok(required_bytes(&fields, 3)?.to_vec())
    }

    fn handshake(&mut self, initial: &[u8]) -> Result<()> {
        self.write_raw(b"hrpc\x09\x00\xdf")?;
        self.send_sasl(1, None, None)?;
        let negotiation = self.receive_sasl()?;
        let fields = Fields::parse(&negotiation)?;
        fields
            .only(&[1, 2, 3, 4])
            .map_err(|_| Error("nn-field-set-3"))?;
        let _ = fields.uint(1)?;
        if required_uint(&fields, 2)? != 1
            || fields.bytes(3)?.is_some_and(|value| !value.is_empty())
        {
            return Err(Error("nn-sasl-negotiation-state"));
        }
        let advertised = fields.repeated_bytes(4)?;
        if advertised.is_empty() || advertised.len() > 8 {
            return Err(Error("nn-sasl-auth-count"));
        }
        let mut selected = None;
        for bytes in advertised {
            let auth = Fields::parse(bytes)?;
            auth.only(&[1, 2, 3, 4, 5])
                .map_err(|_| Error("nn-field-set-4"))?;
            let method = required_bytes(&auth, 1)?;
            let mechanism = required_bytes(&auth, 2)?;
            let protocol = auth.bytes(3)?;
            let server = auth.bytes(4)?;
            let challenge = auth.bytes(5)?;
            if method == b"KERBEROS" && mechanism == b"GSSAPI" {
                if selected.is_some()
                    || protocol != Some(b"nn".as_slice())
                    || server != Some(b"localhost".as_slice())
                    || challenge.is_some_and(|value| !value.is_empty())
                {
                    return Err(Error("nn-sasl-service-identity"));
                }
                let mut choice = Builder::new();
                choice.text(1, "KERBEROS")?;
                choice.text(2, "GSSAPI")?;
                choice.text(3, "nn")?;
                choice.text(4, "localhost")?;
                selected = Some(choice.finish());
            }
        }
        let selected = selected.ok_or(Error("nn-sasl-gss-unavailable"))?;
        self.send_sasl(2, Some(initial), Some(&selected))?;
        let reply = self.challenge()?;
        let completion = self
            .mechanism
            .receive_ap_rep(&reply, now()?)
            .map_err(|_| Error("nn-gss-reply"))?;
        self.send_sasl(4, Some(completion.as_bytes()), None)?;
        let offer = self.challenge()?;
        let selection = self
            .mechanism
            .receive_layer_offer(&offer, now()?)
            .map_err(|_| Error("nn-gss-offer"))?;
        self.send_sasl(4, Some(selection.as_bytes()), None)?;
        let success = self.receive_sasl()?;
        let fields = Fields::parse(&success)?;
        fields
            .only(&[1, 2, 3])
            .map_err(|_| Error("nn-field-set-5"))?;
        let _ = fields.uint(1)?;
        if required_uint(&fields, 2)? != 0
            || fields.bytes(3)?.is_some_and(|value| !value.is_empty())
        {
            return Err(Error("nn-sasl-success-state"));
        }
        self.mechanism
            .confirm_server_success(now()?)
            .map_err(|_| Error("nn-gss-success"))?;
        let mut user = Builder::new();
        user.text(1, "coexist@PRISENA.DUAL.NORMAL")?;
        let mut context = Builder::new();
        context.bytes(2, &user.finish())?;
        context.text(3, PROTOCOL)?;
        let mut body = Vec::new();
        append_delimited(&mut body, &request_header(-3, -1, &self.client_id)?)?;
        append_delimited(&mut body, &context.finish())?;
        self.send_plain_frame(&body)
    }

    fn send_plain_frame(&mut self, body: &[u8]) -> Result<()> {
        if body.is_empty() || body.len() > MAX_FRAME {
            return Err(Error("nn-rpc-frame-bound"));
        }
        let maximum = self
            .mechanism
            .negotiated_limits()
            .ok_or(Error("nn-gss-limits"))?
            .effective_send_plaintext_max;
        if maximum == 0 {
            return Err(Error("nn-gss-limits"));
        }
        let mut framed = Vec::with_capacity(body.len() + 4);
        framed.extend_from_slice(&(body.len() as u32).to_be_bytes());
        framed.extend_from_slice(body);
        for chunk in framed.chunks(maximum) {
            let token = self
                .mechanism
                .seal_application(chunk, now()?)
                .map_err(|_| Error("nn-gss-seal"))?;
            self.send_sasl(5, Some(token.as_bytes()), None)?;
        }
        Ok(())
    }

    fn read_plain(&mut self, output: &mut [u8]) -> Result<()> {
        let mut position = 0;
        while position < output.len() {
            if self.pending_position == self.pending.len() {
                self.protected_records += 1;
                if self.protected_records > 512 {
                    return Err(Error("nn-gss-record-count"));
                }
                let message = self.receive_sasl()?;
                let fields = Fields::parse(&message)?;
                fields
                    .only(&[1, 2, 3])
                    .map_err(|_| Error("nn-field-set-6"))?;
                let _ = fields.uint(1)?;
                if required_uint(&fields, 2)? != 5 {
                    return Err(Error("nn-gss-wrap-state"));
                }
                let plaintext = self
                    .mechanism
                    .open_application(required_bytes(&fields, 3)?, now()?)
                    .map_err(|_| Error("nn-gss-open"))?;
                if plaintext.as_bytes().is_empty() {
                    return Err(Error("nn-gss-empty-record"));
                }
                self.privacy_records += 1;
                self.pending = plaintext.as_bytes().to_vec();
                self.pending_position = 0;
            }
            let count = (output.len() - position).min(self.pending.len() - self.pending_position);
            output[position..position + count].copy_from_slice(
                &self.pending[self.pending_position..self.pending_position + count],
            );
            position += count;
            self.pending_position += count;
        }
        Ok(())
    }

    fn call(&mut self, method: &str, request: &[u8]) -> Result<Vec<u8>> {
        let call = self.next_call;
        self.next_call = self
            .next_call
            .checked_add(1)
            .ok_or(Error("nn-call-count"))?;
        let mut method_header = Builder::new();
        method_header.text(1, method)?;
        method_header.text(2, PROTOCOL)?;
        method_header.uint(3, 1)?;
        let mut body = Vec::new();
        append_delimited(&mut body, &request_header(call, 0, &self.client_id)?)?;
        append_delimited(&mut body, &method_header.finish())?;
        append_delimited(&mut body, request)?;
        self.send_plain_frame(&body)?;
        let mut prefix = [0u8; 4];
        self.read_plain(&mut prefix)?;
        let length = u32::from_be_bytes(prefix) as usize;
        if length == 0 || length > MAX_FRAME {
            return Err(Error("nn-rpc-frame-bound"));
        }
        let mut response = vec![0u8; length];
        self.read_plain(&mut response)?;
        let mut position = 0;
        check_response_header(
            length_delimited(&response, &mut position)?,
            call as u32 as u64,
            Some(&self.client_id),
        )?;
        let result = length_delimited(&response, &mut position)?;
        if position != response.len() || self.pending_position != self.pending.len() {
            return Err(Error("nn-rpc-trailing"));
        }
        Ok(result.to_vec())
    }

    pub fn locate(&mut self, path: &str) -> Result<LocatedFile> {
        let result = self.locate_inner(path);
        if result.is_err() {
            self.poison();
        }
        result
    }

    fn locate_inner(&mut self, path: &str) -> Result<LocatedFile> {
        if !path.starts_with('/') || path.len() > 1024 || path.chars().any(char::is_control) {
            return Err(Error("nn-path-shape"));
        }
        let mut request = Builder::new();
        request.text(1, path)?;
        let status_body = self.call("getFileInfo", &request.finish())?;
        let response = Fields::parse(&status_body)?;
        response.only(&[1]).map_err(|_| Error("nn-field-set-7"))?;
        let status = Fields::parse(required_bytes(&response, 1)?)?;
        status
            .only(&[
                1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19,
            ])
            .map_err(|_| Error("nn-field-set-8"))?;
        if required_uint(&status, 1)? != 2
            || status.has(9)
            || status.has(12)
            || status.has(15)
            || status.has(17)
            || status.has(19)
        {
            return Err(Error("nn-file-kind-unsupported"));
        }
        let local_name = required_bytes(&status, 2)?;
        if !local_name.is_empty()
            && local_name != path.rsplit('/').next().unwrap_or_default().as_bytes()
        {
            return Err(Error("nn-file-name"));
        }
        let permission = Fields::parse(required_bytes(&status, 4)?)?;
        permission.only(&[1]).map_err(|_| Error("nn-field-set-9"))?;
        if required_uint(&permission, 1)? > 0o7777 {
            return Err(Error("nn-permission-shape"));
        }
        let _ = public_text(required_bytes(&status, 5)?, 255, false)?;
        let _ = public_text(required_bytes(&status, 6)?, 255, false)?;
        let _ = required_uint(&status, 7)?;
        let _ = required_uint(&status, 8)?;
        let _ = status.uint(14)?;
        let _ = status.uint(16)?;
        let flags = status.uint(18)?.unwrap_or(0);
        if flags & !0x0f != 0 || flags & 0x06 != 0 {
            return Err(Error("nn-file-flags-unsupported"));
        }
        let length = required_uint(&status, 3)?;
        let file_id = required_uint(&status, 13)?;
        let block_size = required_uint(&status, 11)?;
        let replication = u32::try_from(required_uint(&status, 10)?)
            .map_err(|_| Error("nn-replication-bound"))?;
        if length == 0
            || length > MAX_FILE
            || file_id == 0
            || block_size == 0
            || block_size > MAX_FILE
            || replication != 1
        {
            return Err(Error("nn-file-cohort"));
        }
        let mut request = Builder::new();
        request.text(1, path)?;
        request.uint(2, 0)?;
        request.uint(3, length)?;
        let locations_body = self.call("getBlockLocations", &request.finish())?;
        let response = Fields::parse(&locations_body)?;
        response.only(&[1]).map_err(|_| Error("nn-field-set-10"))?;
        let locations = Fields::parse(required_bytes(&response, 1)?)?;
        locations
            .only(&[1, 2, 3, 4, 5, 6, 7])
            .map_err(|_| Error("nn-field-set-11"))?;
        if required_uint(&locations, 1)? != length
            || required_uint(&locations, 3)? != 0
            || required_uint(&locations, 5)? != 1
            || locations.has(6)
            || locations.has(7)
        {
            return Err(Error("nn-locations-cohort"));
        }
        let raw_blocks = locations.repeated_bytes(2)?;
        if raw_blocks.is_empty() || raw_blocks.len() > MAX_BLOCKS {
            return Err(Error("nn-block-count"));
        }
        let mut blocks: Vec<Block> = Vec::with_capacity(raw_blocks.len());
        let mut next_offset = 0u64;
        for raw in raw_blocks {
            let block = parse_block(raw)?;
            if block.offset != next_offset || block.length == 0 || block.length > block_size {
                return Err(Error("nn-block-coverage"));
            }
            if let Some(previous) = blocks.first()
                && (block.pool != previous.pool || block.dn_uuid != previous.dn_uuid)
            {
                return Err(Error("nn-single-dn-cohort"));
            }
            if blocks
                .iter()
                .any(|existing: &Block| existing.id == block.id)
            {
                return Err(Error("nn-duplicate-block"));
            }
            next_offset = next_offset
                .checked_add(block.length)
                .ok_or(Error("nn-block-coverage"))?;
            if next_offset > length {
                return Err(Error("nn-block-coverage"));
            }
            blocks.push(block);
        }
        if next_offset != length {
            return Err(Error("nn-block-coverage"));
        }
        if let Some(last) = locations.bytes(4)? {
            let last = parse_block(last)?;
            let observed = blocks.last().ok_or(Error("nn-block-count"))?;
            if last.pool != observed.pool
                || last.id != observed.id
                || last.generation != observed.generation
                || last.offset != observed.offset
                || last.length != observed.length
                || last.dn_uuid != observed.dn_uuid
            {
                return Err(Error("nn-last-block-coherence"));
            }
        }
        Ok(LocatedFile {
            length,
            file_id,
            block_size,
            replication,
            blocks,
        })
    }

    pub fn privacy_records(&self) -> usize {
        self.privacy_records
    }

    pub fn metadata_wire_bytes(&self) -> usize {
        self.metadata_wire_bytes
    }

    pub fn observation(&self) -> Result<ContextObservation> {
        self.mechanism
            .context_observation()
            .ok_or(Error("nn-context-observation"))
    }

    pub fn close(mut self) -> Result<()> {
        self.mechanism.close();
        self.pending.clear();
        self.stream
            .shutdown(Shutdown::Both)
            .map_err(|_| Error("nn-close"))
    }
}

fn parse_block(input: &[u8]) -> Result<Block> {
    let fields = Fields::parse(input)?;
    fields
        .only(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10])
        .map_err(|_| Error("nn-field-set-12"))?;
    if required_uint(&fields, 4)? != 0 || fields.has(9) || fields.has(10) {
        return Err(Error("nn-replicated-block-required"));
    }
    let block = Fields::parse(required_bytes(&fields, 1)?)?;
    block
        .only(&[1, 2, 3, 4])
        .map_err(|_| Error("nn-field-set-13"))?;
    let pool = public_text(required_bytes(&block, 1)?, 255, false)?;
    let id = required_uint(&block, 2)?;
    let generation = required_uint(&block, 3)?;
    let length = required_uint(&block, 4)?;
    let offset = required_uint(&fields, 2)?;
    let nodes = fields.repeated_bytes(3)?;
    if nodes.len() != 1 {
        return Err(Error("nn-single-dn-required"));
    }
    let node = Fields::parse(nodes[0])?;
    node.only(&[
        1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18,
    ])
    .map_err(|_| Error("nn-field-set-14"))?;
    for tag in [2, 3, 4, 5, 6, 7, 9, 11, 12, 13, 15, 16, 17] {
        let _ = node.uint(tag)?;
    }
    for tag in [8, 14] {
        if let Some(value) = node.bytes(tag)? {
            let _ = public_text(value, 1024, true)?;
        }
    }
    // Hadoop 3.5 adds optional softwareVersion; it conveys no source authority.
    if let Some(version) = node.bytes(18)? {
        let _ = public_text(version, 255, false)?;
    }
    if node.uint(10)?.unwrap_or(0) != 0 {
        return Err(Error("nn-dn-admin-state"));
    }
    if let Some(cached) = fields.bytes(6)?
        && (cached.len() != 1 || cached[0] > 1)
    {
        return Err(Error("nn-block-cache-shape"));
    }
    let _ = fields.uint(7)?;
    if let Some(storage) = fields.bytes(8)? {
        let _ = public_text(storage, 255, false)?;
    }
    let identity = Fields::parse(required_bytes(&node, 1)?)?;
    identity
        .only(&[1, 2, 3, 4, 5, 6, 7])
        .map_err(|_| Error("nn-field-set-15"))?;
    let dn_ip = public_text(required_bytes(&identity, 1)?, 64, false)?;
    let host = public_text(required_bytes(&identity, 2)?, 255, false)?;
    let dn_uuid = public_text(required_bytes(&identity, 3)?, 128, false)?;
    let dn_port = u16::try_from(required_uint(&identity, 4)?).map_err(|_| Error("nn-dn-port"))?;
    let _ = required_uint(&identity, 5)?;
    let _ = required_uint(&identity, 6)?;
    let _ = identity.uint(7)?;
    if dn_ip != "127.0.0.1" || host != "localhost" || dn_port != 19966 {
        return Err(Error("nn-dn-endpoint"));
    }
    let token = Fields::parse(required_bytes(&fields, 5)?)?;
    token
        .only(&[1, 2, 3, 4])
        .map_err(|_| Error("nn-field-set-16"))?;
    let identifier = required_bytes(&token, 1)?;
    let password = required_bytes(&token, 2)?;
    if identifier.is_empty()
        || identifier.len() > 16_384
        || password.is_empty()
        || password.len() > 16_384
    {
        return Err(Error("nn-block-token-bound"));
    }
    let kind = public_text(required_bytes(&token, 3)?, 255, false)?;
    let service = public_text(required_bytes(&token, 4)?, 1024, true)?;
    if kind != "HDFS_BLOCK_TOKEN" {
        return Err(Error("nn-block-token-kind"));
    }
    Ok(Block {
        pool,
        id,
        generation,
        length,
        offset,
        token: Token {
            identifier: identifier.to_vec(),
            password: password.to_vec(),
            kind,
            service,
        },
        dn_ip,
        dn_port,
        dn_uuid,
    })
}
