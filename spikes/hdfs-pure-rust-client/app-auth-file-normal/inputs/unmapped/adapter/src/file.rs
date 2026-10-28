//! Actual application observation + mapped-storage seams in the one finite run.
//! This local ledger and synchronous owner do not create application authority.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use prisena_hdfs_file_observation::{
    AllocationClaim, ClosedObservation, Control, Failure, Funding, OwnerClaim, Spending,
};
use prisena_hdfs_mapped_storage::MappedStorage;

use crate::auth::Auth;
use crate::dn;
use crate::error::{Error, Result};
use crate::host_io::{Funding as Ledger, Permit};
use crate::nn::{Block, Token};

pub struct FileFunding {
    ledger: Ledger,
    observations: AtomicUsize,
    logical_bytes: AtomicUsize,
    inspected_blocks: AtomicUsize,
    copied_blocks: AtomicUsize,
    preflight_fields: AtomicUsize,
    wire_blocks: AtomicUsize,
    redundant_tails: AtomicUsize,
    private_bytes: AtomicUsize,
}
impl FileFunding {
    pub fn new(ledger: Ledger) -> Self {
        Self {
            ledger,
            observations: AtomicUsize::new(0),
            logical_bytes: AtomicUsize::new(0),
            inspected_blocks: AtomicUsize::new(0),
            copied_blocks: AtomicUsize::new(0),
            preflight_fields: AtomicUsize::new(0),
            wire_blocks: AtomicUsize::new(0),
            redundant_tails: AtomicUsize::new(0),
            private_bytes: AtomicUsize::new(0),
        }
    }
    pub fn counts(&self) -> (usize, usize, usize, usize) {
        (
            self.observations.load(Ordering::Acquire),
            self.logical_bytes.load(Ordering::Acquire),
            self.inspected_blocks.load(Ordering::Acquire),
            self.copied_blocks.load(Ordering::Acquire),
        )
    }
}
impl Funding for FileFunding {
    type Permit = Permit;
    type Buffer<T: Copy + Send + 'static> = MappedStorage<T, Permit>;

    fn reserve_owner(&self, claim: OwnerClaim) -> prisena_hdfs_file_observation::Result<Permit> {
        self.ledger
            .reserve_bytes(claim.inline_bytes)
            .map_err(|_| Failure::Funding)
    }
    fn allocate<T: Copy + Send + 'static>(
        &self,
        claim: AllocationClaim,
        initial: T,
    ) -> prisena_hdfs_file_observation::Result<Self::Buffer<T>> {
        prisena_hdfs_mapped_storage::allocate(claim, initial, |bytes| {
            self.ledger
                .reserve_bytes(bytes)
                .map_err(|_| prisena_hdfs_mapped_storage::Failure::Funding)
        })
        .map_err(|_| Failure::Storage)
    }
    fn record(&self, event: Spending) {
        match event {
            Spending::ObservationAdmitted { logical_bytes } => {
                self.observations.fetch_add(1, Ordering::AcqRel);
                self.logical_bytes
                    .fetch_add(logical_bytes, Ordering::AcqRel);
            }
            Spending::ContentBlockInspected => {
                self.inspected_blocks.fetch_add(1, Ordering::AcqRel);
            }
            Spending::ObservationCopied {
                blocks,
                private_bytes,
            } => {
                self.copied_blocks.fetch_add(blocks, Ordering::AcqRel);
                self.private_bytes
                    .fetch_add(private_bytes, Ordering::AcqRel);
            }
            Spending::WirePreflightCompleted {
                fields,
                wire_blocks,
            } => {
                self.preflight_fields.fetch_add(fields, Ordering::AcqRel);
                self.wire_blocks.fetch_add(wire_blocks, Ordering::AcqRel);
            }
            Spending::RedundantTailInspected => {
                self.redundant_tails.fetch_add(1, Ordering::AcqRel);
            }
        }
    }
}

/// The same original NN-connection deadline covers each complete observation.
/// No replacement duration is created by parsing or paying native mapped storage.
pub struct FileControl {
    pub deadline: Instant,
}
impl Control for FileControl {
    fn checkpoint(&self) -> prisena_hdfs_file_observation::Result<()> {
        if Instant::now() >= self.deadline {
            Err(Failure::Deadline)
        } else {
            Ok(())
        }
    }
}

/// Borrow the paid private token/replica and immutable content without copying
/// either into a Vec/String. The actual observation stays live throughout the
/// old finite DN wire helper. This explicit loopback mapping matches that helper's
/// only accepted endpoint; it grants no endpoint supplied by the server.
pub fn read_block(
    observation: &ClosedObservation<'_, FileFunding>,
    ordinal: usize,
    offset: u64,
    length: u64,
    credentials: &Auth<'_>,
    stats: &mut dn::Stats,
) -> Result<Vec<u8>> {
    let content = observation
        .content()
        .block(ordinal)
        .ok_or(Error("file-content-block"))?;
    let access = observation
        .private_access()
        .block(ordinal)
        .ok_or(Error("file-access-block"))?;
    if access.replica_count() != 1 {
        return Err(Error("file-single-replica-cohort"));
    }
    let replica = access.replica(0).ok_or(Error("file-replica"))?;
    let mapping = replica.configured_mapping();
    if replica.configured_mapping_ordinal() != 0
        || replica.advertised_ip() != "127.0.0.1"
        || replica.advertised_host() != "localhost"
        || replica.advertised_transfer_port() != 19966
        || replica.uuid().is_empty()
        || mapping.advertised_endpoint().host() != "127.0.0.1"
        || mapping.advertised_endpoint().port() != 19966
        || mapping.service().endpoint().host() != "127.0.0.1"
        || mapping.service().endpoint().port() != 19968
        || mapping.service().principal().as_str() != "dn/localhost@PRISENA.DUAL.NORMAL"
    {
        return Err(Error("file-configured-dn-cohort"));
    }
    let token = access.token();
    let block = Block {
        pool: content.pool_id,
        id: content.block_id,
        generation: content.generation_stamp,
        length: content.length,
        token: Token {
            identifier: token.identifier(),
            password: token.password(),
            kind: token.kind(),
            service: token.service(),
        },
        dn_ip: replica.advertised_ip(),
        dn_port: replica.advertised_transfer_port(),
    };
    dn::read(
        &block,
        offset,
        length,
        credentials.dn()?,
        stats,
        credentials.connection_payment()?,
    )
}
