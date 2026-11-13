//! Reader-private non-secret source encoding from an actually owned HD-10
//! observation. These bytes are not the Format Worker's source-neutral witness
//! stream and are never sent to WebView or used as source authority themselves.
use super::Failure;
use crate::connection_registry::hdfs_access::{HdfsContentWitness, HdfsFileObservation};
use crate::hdfs_account::{OperationAccount, Permit};
use prisena_format_plugin_contract::hdfs_reader::Bootstrap;
use prisena_format_plugin_contract::hdfs_reader_source::{
    Block, Mapping, SourceSpec, content_fingerprint,
};

struct Blocks<'a> {
    values: Vec<Block<'a>>,
    _payment: Permit,
}
impl<'a> Blocks<'a> {
    fn new(account: &OperationAccount, content: &'a HdfsContentWitness) -> Result<Self, Failure> {
        let count = content.block_count();
        if count > prisena_format_plugin_contract::hdfs_reader_source::MAX_BLOCKS {
            return Err(Failure::Encoding);
        }
        let bytes = count
            .checked_mul(std::mem::size_of::<Block<'a>>())
            .and_then(|n| n.checked_add(std::mem::size_of::<Self>()))
            .ok_or(Failure::Funding)?;
        let payment = account.reserve_owned(bytes).map_err(|_| Failure::Funding)?;
        let mut values = Vec::new();
        values
            .try_reserve_exact(count)
            .map_err(|_| Failure::Allocation)?;
        if values.capacity() != count {
            return Err(Failure::Allocation);
        }
        for ordinal in 0..count {
            let block = content.block(ordinal).ok_or(Failure::Identity)?;
            values.push(Block {
                pool: block.pool_id,
                id: block.block_id,
                generation: block.generation_stamp,
                offset: block.offset,
                length: block.length,
            });
        }
        Ok(Self {
            values,
            _payment: payment,
        })
    }
}

/// Correlation only; the actual full original witness remains held separately.
/// Temporary descriptor storage is admitted before construction and carries
/// the same original account even during refused startup/preparation.
pub fn observed_content_fingerprint(
    account: &OperationAccount,
    observation: &HdfsFileObservation,
) -> Result<[u8; 32], Failure> {
    account.checkpoint().map_err(|_| Failure::Funding)?;
    let content = observation
        .content()
        .map_err(|_| Failure::Identity)?
        .ok_or(Failure::Identity)?;
    let blocks = Blocks::new(account, content)?;
    content_fingerprint(
        content.file_id(),
        content.length(),
        content.modification_time(),
        &blocks.values,
    )
    .map_err(|_| Failure::Encoding)
}

pub struct HostSourceFrame {
    bytes: Vec<u8>,
    _payment: Permit,
}
impl HostSourceFrame {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Encode the original full baseline, never the fresh preparation response.
/// Name types come from the independent authenticated Host service selection,
/// in the exact NN/observed-DN order; capsule text cannot supply them. Current
/// Root/source/Job/Generation and the original debit remain caller obligations.
pub fn encode_source(
    account: &OperationAccount,
    observation: &HdfsFileObservation,
    bootstrap: &Bootstrap,
    service_name_types: &[u8],
) -> Result<HostSourceFrame, Failure> {
    account.checkpoint().map_err(|_| Failure::Funding)?;
    let content = observation
        .content()
        .map_err(|_| Failure::Identity)?
        .ok_or(Failure::Identity)?;
    let config = observation.configuration().config();
    let count = observation.datanodes().count();
    if service_name_types.len() != count + 1
        || service_name_types.iter().any(|n| !(1..=3).contains(n))
    {
        return Err(Failure::Identity);
    }
    let blocks = Blocks::new(account, content)?;
    let scratch_bytes = count
        .checked_mul(std::mem::size_of::<Mapping<'_>>())
        .and_then(|n| n.checked_add(std::mem::size_of::<Vec<Mapping<'_>>>()))
        .and_then(|n| n.checked_add(std::mem::size_of::<SourceSpec<'_>>()))
        .ok_or(Failure::Funding)?;
    let _scratch = account
        .reserve_owned(scratch_bytes)
        .map_err(|_| Failure::Funding)?;
    let mut mappings = Vec::new();
    mappings
        .try_reserve_exact(count)
        .map_err(|_| Failure::Allocation)?;
    if mappings.capacity() != count {
        return Err(Failure::Allocation);
    }
    for (ordinal, (index, _, service)) in observation.datanodes().enumerate() {
        let mapping = config
            .datanode_mappings()
            .get(index)
            .ok_or(Failure::Identity)?;
        mappings.push(Mapping {
            advertised_host: mapping.advertised_endpoint().host(),
            advertised_port: mapping.advertised_endpoint().port(),
            service: service.principal().as_str(),
            service_name_type: service_name_types[ordinal + 1],
        });
    }
    let spec = SourceSpec {
        realm: config.realm(),
        client: config.client_principal().as_str(),
        namenode_service: config.namenode().principal().as_str(),
        namenode_name_type: service_name_types[0],
        root: observation.root().absolute_path().as_str(),
        path: observation.path().as_str(),
        mappings: &mappings,
        file_id: content.file_id(),
        length: content.length(),
        modified: content.modification_time(),
        blocks: &blocks.values,
    };
    let length = spec.encoded_len().map_err(|_| Failure::Encoding)?;
    let payment = account
        .reserve_ipc_owned(
            length
                .checked_add(std::mem::size_of::<HostSourceFrame>())
                .ok_or(Failure::Funding)?,
        )
        .map_err(|_| Failure::Funding)?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length)
        .map_err(|_| Failure::Allocation)?;
    if bytes.capacity() != length {
        return Err(Failure::Allocation);
    }
    bytes.resize(length, 0);
    let mut output = HostSourceFrame {
        bytes,
        _payment: payment,
    };
    if spec
        .encode(&mut output.bytes, bootstrap)
        .map_err(|_| Failure::Encoding)?
        .len()
        != length
    {
        return Err(Failure::Encoding);
    }
    account.checkpoint().map_err(|_| Failure::Funding)?;
    Ok(output)
}
