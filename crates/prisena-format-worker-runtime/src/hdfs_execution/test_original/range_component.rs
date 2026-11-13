//! Finite actual serial range/Gate component. Real FD EOF, ReaderDone and the
//! consumed private receipt are exercised. The peer is an ordinary test role;
//! it proves no HDFS/Host process reap, application source or native acceptance.
use super::*;
use crate::source_range::{AwaitHostCompletion, Client, PendingDescriptorLease, RangeAuthority};
use prisena_format_plugin_contract::{
    grpc_wire::SupplyReaderRangeRequest,
    hdfs_reader::Correlation,
    reader_grant::{DescriptorTicket, GRANT_BYTES, Grant},
    reader_partition::{COMPLETION_RECEIPT_BYTES, HostCompletionReceipt},
    reader_range::{HEADER_BYTES, Header, Kind},
};
use std::{
    io::{Read, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
};
struct Authority {
    execution: HdfsExecutionHandle,
    gate: crate::reader_job::ReaderGateRef,
    _work: crate::HdfsControlLoan,
}
impl RangeAuthority for Authority {
    fn check_current(&self, c: &Correlation, deadline: u64) -> crate::source_range::Result<()> {
        self.execution
            .check_source_current()
            .map_err(|_| crate::source_range::Error::Authority)?;
        if self.execution.imported_correlation().ok() != Some(c)
            || deadline > self.execution.account.deadline_ns
        {
            return Err(crate::source_range::Error::Authority);
        }
        Ok(())
    }
    fn admit_request(&mut self, header: &Header, maximum: u64) -> crate::source_range::Result<()> {
        self.execution
            .admit_range(header, maximum)
            .map_err(|_| crate::source_range::Error::Limit)
    }
    fn record_ipc(&mut self, sent: u64, received: u64) -> crate::source_range::Result<()> {
        self.execution
            .record_range_ipc(sent, received)
            .map_err(|_| crate::source_range::Error::Limit)
    }
    fn reader_done(&mut self) -> crate::source_range::Result<()> {
        self.execution
            .await_host_completion()
            .map_err(|_| crate::source_range::Error::Authority)?;
        self.gate
            .reader_done()
            .map_err(|_| crate::source_range::Error::Authority)
    }
}
pub(super) fn working_layout() -> Result<Layout, HdfsExecutionError> {
    let mut layout = Layout::new::<Authority>();
    for part in [
        Layout::new::<Client<Authority>>(),
        Layout::new::<AwaitHostCompletion<Authority>>(),
        Layout::new::<[u8; HEADER_BYTES]>(),
        Layout::new::<[u8; GRANT_BYTES]>(),
        Layout::new::<[u8; GRANT_BYTES]>(),
        Layout::new::<[u8; COMPLETION_RECEIPT_BYTES]>(),
        Layout::new::<Grant>(),
        Layout::new::<HostCompletionReceipt>(),
        Layout::new::<SupplyReaderRangeRequest>(),
        Layout::new::<[u8; 32]>(),
    ] {
        layout = layout
            .extend(part)
            .map_err(|_| HdfsExecutionError::Capacity)?
            .0
            .pad_to_align();
    }
    Ok(layout)
}
pub(super) fn complete(
    owner: &HdfsExecutionOwner,
    execution: &HdfsExecutionHandle,
) -> Result<crate::source_range::HdfsCompletionFence, HdfsExecutionError> {
    let _working = execution.reserve_working(working_layout()?)?;
    let actual = owner
        .account
        .update(|state| state.partition.ok_or(HdfsExecutionError::Invariant))?;
    let control =
        execution.reserve_open_control(crate::reader_job::ReaderGate::control_layout()?)?;
    let gate = crate::reader_job::ReaderGateRef::new(execution, control)?;
    gate.install_partition(actual)?;
    let (client, mut peer) = UnixStream::pair().map_err(|_| HdfsExecutionError::Invariant)?;
    peer.set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .map_err(|_| HdfsExecutionError::Invariant)?;
    peer.set_write_timeout(Some(std::time::Duration::from_secs(2)))
        .map_err(|_| HdfsExecutionError::Invariant)?;
    let ticket = "77777777777777777777777777777777";
    let grant = Grant {
        source: actual.source,
        ticket: DescriptorTicket::parse(ticket).map_err(|_| HdfsExecutionError::Invariant)?,
    };
    let mut frame = [0; GRANT_BYTES];
    grant
        .encode(&mut frame)
        .map_err(|_| HdfsExecutionError::Invariant)?;
    let request = SupplyReaderRangeRequest {
        context: None,
        job: None,
        readiness_nonce: Vec::new(),
        descriptor_ticket: Some(ticket.into()),
        grant_frame: frame.to_vec(),
    };
    let pending = PendingDescriptorLease::decode_claimed(OwnedFd::from(client), &request)
        .map_err(|_| HdfsExecutionError::Authority)?;
    pending
        .verify_actual_job(
            owner.account.bound_job()?,
            &owner.account.worker_epoch,
            &owner.account.source,
        )
        .map_err(|_| HdfsExecutionError::Authority)?;
    pending
        .verify_source(&actual.source)
        .map_err(|_| HdfsExecutionError::Authority)?;
    gate.install_descriptor(pending)?;
    let (pending, partition) = gate.take_descriptor(execution)?;
    if partition != actual {
        return Err(HdfsExecutionError::Invariant);
    }
    let work = execution.start_driver_control(Layout::new::<Authority>())?;
    let descriptor = pending
        .bind(
            actual.source,
            Authority {
                execution: execution.clone(),
                gate: gate.clone(),
                _work: work,
            },
        )
        .map_err(|_| HdfsExecutionError::Authority)?;
    let peer_task = std::thread::spawn(move || -> std::io::Result<()> {
        let mut bytes = [0; HEADER_BYTES];
        peer.read_exact(&mut bytes)?;
        let mut header = Header::decode(&bytes).map_err(|_| std::io::ErrorKind::InvalidData)?;
        if header.kind != Kind::Finish {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        header.kind = Kind::ReaderDone;
        header
            .encode(&mut bytes)
            .map_err(|_| std::io::ErrorKind::InvalidData)?;
        peer.write_all(&bytes)?;
        let mut end = [0; 1];
        if peer.read(&mut end)? != 0 {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        Ok(())
    });
    let client = Client::attach(descriptor).map_err(|_| HdfsExecutionError::Authority)?;
    let mut header = [0; HEADER_BYTES];
    let await_host = client
        .finish(&mut header)
        .map_err(|_| HdfsExecutionError::Authority)?;
    peer_task
        .join()
        .map_err(|_| HdfsExecutionError::Invariant)?
        .map_err(|_| HdfsExecutionError::Invariant)?;
    let receipt = HostCompletionReceipt {
        correlation: actual.source.correlation,
        partition_nonce: actual.partition_nonce,
        partition_digest: actual.digest().map_err(|_| HdfsExecutionError::Invariant)?,
        receipt_nonce: [63; 32],
        failure: None,
    };
    let mut encoded = [0; COMPLETION_RECEIPT_BYTES];
    receipt
        .encode(&mut encoded, &actual)
        .map_err(|_| HdfsExecutionError::Invariant)?;
    gate.install_completion(execution, &encoded)?;
    gate.require_completion(execution)?;
    drop(await_host);
    drop(gate);
    if execution.usage().work_bytes != 0 {
        return Err(HdfsExecutionError::Invariant);
    }
    crate::source_range::HdfsCompletionFence::from_actual_component_gate(execution.clone())
}
