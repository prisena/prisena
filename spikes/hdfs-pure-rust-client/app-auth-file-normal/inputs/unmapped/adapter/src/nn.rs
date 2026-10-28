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
const SASL_CALL: u64 = (-33i32) as u32 as u64;

/// Borrowed finite-fixture view only. Its backing remains in the actual paid
/// application file-observation owner through the complete DN operation.
pub struct Token<'a> {
    pub identifier: &'a [u8],
    pub password: &'a [u8],
    pub kind: &'a str,
    pub service: &'a str,
}
pub struct Block<'a> {
    pub pool: &'a str,
    pub id: u64,
    pub generation: u64,
    pub length: u64,
    pub token: Token<'a>,
    pub dn_ip: &'a str,
    pub dn_port: u16,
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

    fn call(&mut self, method: &str, request: &[u8]) -> Result<zeroize::Zeroizing<Vec<u8>>> {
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
        // The application observer requires checking the complete logical length
        // before assembling the protected header+body response. The existing
        // finite transport enclosure pays this retained bounded response.
        prisena_hdfs_file_observation::LogicalLength::check(length as u32)
            .map_err(|_| Error("nn-observation-logical-length"))?;
        let mut response = zeroize::Zeroizing::new(vec![0u8; length]);
        self.read_plain(&mut response)?;
        let mut position = 0;
        check_response_header(
            length_delimited(&response, &mut position)?,
            call as u32 as u64,
            Some(&self.client_id),
        )?;
        let _ = length_delimited(&response, &mut position)?;
        if position != response.len() || self.pending_position != self.pending.len() {
            return Err(Error("nn-rpc-trailing"));
        }
        Ok(response)
    }

    /// Exactly one getLocatedFileInfo(true) call. No second status/location RPC.
    /// Source authorization remains outside this finite fixture.
    pub fn locate<'config>(
        &mut self,
        path: &prisena_hdfs_contract::HdfsAbsolutePath,
        root: &prisena_hdfs_contract::HdfsMountedRootV1,
        config: &'config prisena_hdfs_contract::HdfsConnectionConfigV1,
        funding: &crate::file::FileFunding,
    ) -> Result<prisena_hdfs_file_observation::ClosedObservation<'config, crate::file::FileFunding>>
    {
        let result = self.locate_inner(path, root, config, funding);
        if result.is_err() {
            self.poison();
        }
        result
    }

    fn locate_inner<'config>(
        &mut self,
        path: &prisena_hdfs_contract::HdfsAbsolutePath,
        root: &prisena_hdfs_contract::HdfsMountedRootV1,
        config: &'config prisena_hdfs_contract::HdfsConnectionConfigV1,
        funding: &crate::file::FileFunding,
    ) -> Result<prisena_hdfs_file_observation::ClosedObservation<'config, crate::file::FileFunding>>
    {
        use prisena_hdfs_file_observation::{
            LocatedObservation, LogicalLength, ObservationRequest,
        };
        let call = u32::try_from(self.next_call).map_err(|_| Error("nn-observation-call"))?;
        let client_id = self.client_id;
        let request = ObservationRequest::new(root, path, call, &client_id)
            .map_err(|_| Error("nn-observation-request"))?;
        let mut body = [0u8; 4110];
        let encoded = request
            .encode_body(&mut body)
            .map_err(|_| Error("nn-observation-request"))?;
        let logical = self.call(request.method(), encoded)?;
        let length = LogicalLength::check(
            u32::try_from(logical.len()).map_err(|_| Error("nn-observation-logical-length"))?,
        )
        .map_err(|_| Error("nn-observation-logical-length"))?;
        let control = crate::file::FileControl {
            deadline: self.deadline,
        };
        let observation = prisena_hdfs_file_observation::observe(
            &request, length, &logical, config, funding, &control,
        )
        .map_err(|_| Error("nn-observation-admission"))?;
        // Complete borrowed preflight + native paid copy finished before the
        // raw Zeroizing protected logical reply is released (including errors).
        match observation {
            LocatedObservation::Closed(file) => Ok(file),
            LocatedObservation::Absent => Err(Error("nn-observation-absent")),
        }
    }

    pub fn located_rpc_calls(&self) -> i32 {
        self.next_call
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
