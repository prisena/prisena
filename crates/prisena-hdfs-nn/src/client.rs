use prisena_hdfs_contract::{
    Endpoint, HdfsAbsolutePath, HdfsAuthenticationV2, HdfsConnectionConfigV2, MinimumProtectionV2,
};
use std::sync::Arc;
use tokio::net::TcpStream;

#[cfg(test)]
#[path = "client_tests.rs"]
mod tests;

use crate::{
    Failure, LimitReason, Operation, Result, UnsupportedSource,
    metadata::{self, DirectoryListing, Entry, LocatedFile, ObservationOrigin, ServerDefaults},
    proto::{self, Budget, Builder, Message},
};

const PROTOCOL: &str = "org.apache.hadoop.hdfs.protocol.ClientProtocol";
const SIMPLE_PREAMBLE: &[u8; 7] = b"hrpc\x09\x00\x00";
const CONNECTION_CONTEXT_ID: i32 = -3;
const AUTHORIZATION_FAILED_ID: u64 = u32::MAX as u64;
const CALL_ID: i32 = 1;
const MAX_SERVER_TEXT: usize = 4096;

/// A SIMPLE single-NameNode access context. Sockets and DNS results live under
/// the caller's operation. The Connection configuration grants no path scope.
pub struct NameNodeClient {
    configuration: Arc<HdfsConnectionConfigV2>,
}

impl NameNodeClient {
    pub fn new(config: &HdfsConnectionConfigV2) -> Result<Self> {
        simple_identity(config)?;
        Ok(Self {
            configuration: Arc::new(config.clone()),
        })
    }

    pub async fn get_listing(
        &self,
        operation: &mut Operation,
        path: &HdfsAbsolutePath,
        after: Option<&str>,
    ) -> Result<DirectoryListing> {
        let after = after.unwrap_or_default();
        if !after.is_empty() && !metadata::valid_entry_name(after) {
            return Err(Failure::InvalidRequest);
        }
        let mut request = Builder::new();
        request.text(1, path.as_str())?;
        request.text(2, after)?;
        request.uint(3, 0)?;
        let response = self.call(operation, "getListing", request.finish()).await?;
        let result = metadata::directory_listing(response.body(), after)?;
        operation.checkpoint_request()?;
        Ok(result)
    }

    pub async fn get_file_info(
        &self,
        operation: &mut Operation,
        path: &HdfsAbsolutePath,
    ) -> Result<Entry> {
        let mut request = Builder::new();
        request.text(1, path.as_str())?;
        let response = self
            .call(operation, "getFileInfo", request.finish())
            .await?;
        let result = metadata::file_info(response.body())?;
        operation.checkpoint_request()?;
        Ok(result)
    }

    pub async fn get_located_file_info(
        &self,
        operation: &mut Operation,
        path: &HdfsAbsolutePath,
        need_block_token: bool,
    ) -> Result<LocatedFile> {
        let request = proto::located_file_info_request(path.as_str(), need_block_token)?;
        let response = self.call(operation, "getLocatedFileInfo", request).await?;
        let origin = ObservationOrigin::new(&self.configuration, operation);
        let result = metadata::located_file(response.body(), origin, need_block_token)?;
        operation.checkpoint_request()?;
        Ok(result)
    }

    pub async fn get_server_defaults(&self, operation: &mut Operation) -> Result<ServerDefaults> {
        let response = self
            .call(operation, "getServerDefaults", Vec::new())
            .await?;
        let origin = ObservationOrigin::new(&self.configuration, operation);
        let result = metadata::server_defaults(response.body(), origin)?;
        operation.checkpoint_request()?;
        Ok(result)
    }

    async fn call(
        &self,
        operation: &mut Operation,
        method: &str,
        request: Vec<u8>,
    ) -> Result<Response> {
        operation.begin_logical_request()?;
        let mut client_id = [0; 16];
        getrandom::fill(&mut client_id).map_err(|_| Failure::Io)?;
        let (user, endpoint) = simple_identity(&self.configuration)?;
        let outgoing = encode_call(user, &client_id, method, &request)?;
        let addresses = operation.freeze_endpoint(endpoint).await?;
        let mut last_failure = Failure::Connect;
        for address in addresses {
            operation.check_wire_bytes(outgoing.len())?;
            let stream = match operation.connect(address).await {
                Ok(stream) => stream,
                Err(error) if error.is_transport_failure() => {
                    last_failure = error;
                    continue;
                }
                Err(error) => return Err(error),
            };
            // Hadoop's SIMPLE setup sends the preamble, context and first call
            // before waiting for a response. Use the same sequence on one socket.
            operation.write_all(&stream, &outgoing).await?;
            return read_response(operation, &stream, &client_id).await;
        }
        Err(last_failure)
    }
}

fn simple_identity(config: &HdfsConnectionConfigV2) -> Result<(&str, &Endpoint)> {
    let (HdfsAuthenticationV2::Simple { user_name }, [node]) =
        (config.authentication(), config.name_nodes())
    else {
        return Err(Failure::UnsupportedConfiguration);
    };
    if config.minimum_protection() != MinimumProtectionV2::FollowCluster {
        return Err(Failure::ProtectionInsufficient);
    }
    Ok((user_name, node.endpoint()))
}

fn encode_call(user: &str, client: &[u8; 16], method: &str, request: &[u8]) -> Result<Vec<u8>> {
    let mut identity = Builder::new();
    identity.text(1, user)?;
    let mut context = Builder::new();
    context.bytes(2, &identity.finish())?;
    context.text(3, PROTOCOL)?;
    let mut context_frame = Vec::new();
    proto::append_delimited(
        &mut context_frame,
        &request_header(CONNECTION_CONTEXT_ID, -1, client)?,
    )?;
    proto::append_delimited(&mut context_frame, &context.finish())?;

    let mut header = Builder::new();
    header.text(1, method)?;
    header.text(2, PROTOCOL)?;
    header.uint(3, 1)?;
    let mut call_frame = Vec::new();
    proto::append_delimited(&mut call_frame, &request_header(CALL_ID, 0, client)?)?;
    proto::append_delimited(&mut call_frame, &header.finish())?;
    proto::append_delimited(&mut call_frame, request)?;

    let bytes = SIMPLE_PREAMBLE.len() + 8 + context_frame.len() + call_frame.len();
    let mut outgoing = Vec::new();
    outgoing
        .try_reserve_exact(bytes)
        .map_err(|_| Failure::Allocation)?;
    outgoing.extend_from_slice(SIMPLE_PREAMBLE);
    for frame in [context_frame, call_frame] {
        outgoing.extend_from_slice(&(frame.len() as u32).to_be_bytes());
        outgoing.extend_from_slice(&frame);
    }
    Ok(outgoing)
}

fn request_header(call: i32, retry: i32, client: &[u8; 16]) -> Result<Vec<u8>> {
    let mut header = Builder::new();
    header.uint(1, 2)?;
    header.uint(2, 0)?;
    header.sint32(3, call)?;
    header.bytes(4, client)?;
    header.sint32(5, retry)?;
    Ok(header.finish())
}

struct Response {
    frame: Vec<u8>,
    body_start: usize,
}

impl Response {
    fn body(&self) -> &[u8] {
        &self.frame[self.body_start..]
    }
}

async fn read_response(
    operation: &mut Operation,
    stream: &TcpStream,
    client: &[u8; 16],
) -> Result<Response> {
    let mut prefix = [0; 4];
    operation.read_exact(stream, &mut prefix).await?;
    let length = u32::from_be_bytes(prefix) as usize;
    if length == 0 {
        return Err(Failure::Protocol);
    }
    if length > proto::MAX_LOGICAL {
        return Err(Failure::Limit(LimitReason::ProtocolInput));
    }
    operation.check_wire_bytes(length)?;
    let mut frame = Vec::new();
    frame
        .try_reserve_exact(length)
        .map_err(|_| Failure::Allocation)?;
    frame.resize(length, 0);
    operation.read_exact(stream, &mut frame).await?;
    let mut position = 0;
    let header = proto::delimited(&frame, &mut position)?;
    response_header(header, client, position == frame.len())?;
    let body = proto::delimited(&frame, &mut position)?;
    if position != frame.len() {
        return Err(Failure::Protocol);
    }
    let body_start = frame.len() - body.len();
    Ok(Response { frame, body_start })
}

fn response_header(raw: &[u8], client: &[u8; 16], header_only: bool) -> Result<()> {
    let header = Message(raw);
    let mut budget = Budget::default();
    header.verify(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10], &[], false, &mut budget)?;
    let call = header.need_uint(1)?;
    let status = header.need_uint(2)?;
    let detail = header.uint(6)?;
    if status > 2
        || header.bytes(10)?.is_some()
        || header.uint(3)?.is_some_and(|value| value > u32::MAX as u64)
        || header.uint(9)?.is_some_and(|value| value > i64::MAX as u64)
        || detail.is_some_and(|value| value > u32::MAX as u64)
    {
        return Err(Failure::Protocol);
    }
    let class = header
        .bytes(4)?
        .map(|bytes| proto::text(bytes, MAX_SERVER_TEXT, &mut budget))
        .transpose()?;
    let message = header
        .bytes(5)?
        .map(|bytes| proto::text(bytes, MAX_SERVER_TEXT, &mut budget))
        .transpose()?;
    let reply_client = header.bytes(7)?;
    let retry = header.uint(8)?;
    if call == AUTHORIZATION_FAILED_ID {
        if status != 2
            || detail != Some(15)
            || !header_only
            || reply_client.is_some_and(|id| !id.is_empty())
            || retry.is_some_and(|retry| retry != 1)
        {
            return Err(Failure::Protocol);
        }
        return Err(
            if class.is_some_and(|name| name.ends_with("AccessControlException"))
                && message
                    .is_some_and(|text| text.starts_with("SIMPLE authentication is not enabled."))
            {
                Failure::AuthenticationMethod
            } else {
                Failure::PermissionDenied
            },
        );
    }
    if call != CALL_ID as u64
        || reply_client.is_some_and(|id| id != client)
        || retry.is_some_and(|retry| retry != 0)
    {
        return Err(Failure::Protocol);
    }
    if status == 0 {
        return if header_only || class.is_some() || message.is_some() || detail.is_some() {
            Err(Failure::Protocol)
        } else {
            Ok(())
        };
    }
    if !header_only {
        return Err(Failure::Protocol);
    }
    let class = class.unwrap_or_default();
    Err(if class.ends_with("AccessControlException") {
        Failure::PermissionDenied
    } else if class.ends_with("FileNotFoundException") {
        Failure::NotFound
    } else if class.ends_with("UnresolvedPathException")
        || class.ends_with("UnresolvedLinkException")
    {
        Failure::UnsupportedSource(UnsupportedSource::Symlink)
    } else {
        Failure::Remote
    })
}
