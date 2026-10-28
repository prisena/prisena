use crate::{Failure, MAX_REQUEST_BYTES, Result};
use prisena_hdfs_contract::{HdfsAbsolutePath, HdfsMountedRootV1};

/// Borrowed exact request parameters. This binds parser correlation/containment,
/// not native Connection Revision, Binding, Generation or source authorization.
/// Both Host preparation and Reader fences request actual block tokens: the
/// selected complete-observation contract does not admit `needBlockToken=false`.
pub struct ObservationRequest<'a> {
    path: &'a HdfsAbsolutePath,
    call_id: u32,
    client_id: &'a [u8; 16],
}
impl<'a> ObservationRequest<'a> {
    pub fn new(
        root: &'a HdfsMountedRootV1,
        path: &'a HdfsAbsolutePath,
        call_id: u32,
        client_id: &'a [u8; 16],
    ) -> Result<Self> {
        if call_id > i32::MAX as u32 || !root.absolute_path().contains(path) {
            return Err(Failure::Request);
        }
        Ok(Self {
            path,
            call_id,
            client_id,
        })
    }
    pub fn method(&self) -> &'static str {
        "getLocatedFileInfo"
    }
    pub fn path(&self) -> &HdfsAbsolutePath {
        self.path
    }
    pub fn call_id(&self) -> u32 {
        self.call_id
    }
    pub(crate) fn client_id(&self) -> &[u8; 16] {
        self.client_id
    }
    pub fn encoded_body_bytes(&self) -> usize {
        // A valid absolute path is at most4096 UTF-8 bytes; its varint uses <=2.
        let n = self.path.as_str().len();
        1 + if n < 128 { 1 } else { 2 } + n + 2
    }
    /// Write only the protobuf application body into already paid caller storage.
    /// The checked transport owns bounded RPC/GSS framing, the method association
    /// and original call/stream spending. No hidden second RPC is performed.
    pub fn encode_body<'b>(&self, target: &'b mut [u8]) -> Result<&'b [u8]> {
        let n = self.encoded_body_bytes();
        if n > MAX_REQUEST_BYTES || target.len() < n {
            return Err(Failure::Limit);
        }
        let out = &mut target[..n];
        let path = self.path.as_str().as_bytes();
        out[0] = 10;
        let mut pos = 1;
        let mut size = path.len();
        while size >= 128 {
            out[pos] = (size as u8 & 127) | 128;
            size >>= 7;
            pos += 1;
        }
        out[pos] = size as u8;
        pos += 1;
        out[pos..pos + path.len()].copy_from_slice(path);
        pos += path.len();
        out[pos] = 16;
        out[pos + 1] = 1;
        Ok(out)
    }
}
