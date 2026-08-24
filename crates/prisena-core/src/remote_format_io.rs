//! Private format adapters over one revision-bound remote read operation.

use std::io::{self, BufRead, Read};

use async_trait::async_trait;
use bytes::Bytes;

use prisena_avro::AvroInput;
use prisena_orc::OrcInput;

use crate::remote_access::{BoundS3Object, RemoteReadOperation};

#[derive(Clone)]
pub(crate) struct RemoteRangeInput {
    object: BoundS3Object,
    operation: RemoteReadOperation,
}

impl RemoteRangeInput {
    pub(crate) fn new(object: BoundS3Object, operation: RemoteReadOperation) -> Self {
        Self { object, operation }
    }
}

#[async_trait]
impl OrcInput for RemoteRangeInput {
    async fn len(&mut self) -> io::Result<u64> {
        Ok(self.object.len())
    }

    async fn read_exact(&mut self, offset: u64, length: usize) -> io::Result<Bytes> {
        let end = offset
            .checked_add(u64::try_from(length).map_err(|_| io::ErrorKind::InvalidInput)?)
            .ok_or(io::ErrorKind::InvalidInput)?;
        self.operation
            .read_range(&self.object, offset..end)
            .await
            .map_err(|error| io::Error::other(error.to_string()))
    }
}

#[async_trait]
impl AvroInput for RemoteRangeInput {
    async fn len(&mut self) -> io::Result<u64> {
        Ok(self.object.len())
    }

    async fn read_exact(&mut self, offset: u64, length: usize) -> io::Result<Bytes> {
        OrcInput::read_exact(self, offset, length).await
    }
}

pub(crate) struct RemoteBlockingReader {
    object: BoundS3Object,
    operation: RemoteReadOperation,
    runtime: tokio::runtime::Handle,
    offset: u64,
    buffer: Bytes,
    position: usize,
    chunk_bytes: u64,
}

impl RemoteBlockingReader {
    pub(crate) fn new(
        object: BoundS3Object,
        operation: RemoteReadOperation,
        runtime: tokio::runtime::Handle,
    ) -> Self {
        Self {
            object,
            operation,
            runtime,
            offset: 0,
            buffer: Bytes::new(),
            position: 0,
            chunk_bytes: 1024 * 1024,
        }
    }

    pub(crate) fn with_offset(mut self, offset: u64) -> Self {
        self.offset = offset.min(self.object.len());
        self
    }

    fn refill(&mut self) -> io::Result<()> {
        if self.offset >= self.object.len() {
            self.buffer = Bytes::new();
            self.position = 0;
            return Ok(());
        }
        let end = self
            .offset
            .saturating_add(self.chunk_bytes)
            .min(self.object.len());
        self.buffer = self
            .runtime
            .block_on(self.operation.read_range(&self.object, self.offset..end))
            .map_err(|error| io::Error::other(error.to_string()))?;
        self.position = 0;
        Ok(())
    }
}

impl BufRead for RemoteBlockingReader {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.position == self.buffer.len() {
            self.refill()?;
        }
        Ok(&self.buffer[self.position..])
    }

    fn consume(&mut self, amount: usize) {
        let consumed = amount.min(self.buffer.len().saturating_sub(self.position));
        self.position += consumed;
        self.offset = self
            .offset
            .saturating_add(u64::try_from(consumed).unwrap_or(u64::MAX));
    }
}

impl Read for RemoteBlockingReader {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        let available = self.fill_buf()?;
        let length = available.len().min(output.len());
        output[..length].copy_from_slice(&available[..length]);
        self.consume(length);
        Ok(length)
    }
}
