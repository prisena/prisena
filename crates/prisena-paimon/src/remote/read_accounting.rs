//! Count bytes delivered by the caller's Operator during one Paimon Open.
//! Object lengths belong to revision witnesses, not to this cumulative ledger.
//! The layer forwards every operation and capability to the contained source;
//! it adds no transport, credentials, retries, or storage authority.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use opendal::raw::{
    Layer, OpCopier, OpCopy, OpCreateDir, OpList, OpPresign, OpRead, OpRename, OpStat, OpWrite,
    RpCreateDir, RpPresign, RpRead, RpRename, RpStat, Service, ServiceInfo, Servicer, oio,
};
use opendal::{Buffer, BytesRange, Capability, OperationContext, Result};

#[derive(Clone, Debug, Default)]
pub(super) struct ReadAccounting(Arc<AtomicU64>);

impl ReadAccounting {
    fn record(&self, bytes: usize) {
        // Saturation is terminal when the independently observed total is read.
        // Never let an overflow wrap into a publishable small observation.
        let _ = self
            .0
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |total| {
                Some(total.saturating_add(bytes as u64))
            });
    }

    pub(super) fn bytes(&self) -> prisena_model::CommandResult<u64> {
        match self.0.load(Ordering::Relaxed) {
            u64::MAX => Err("Paimon metadata source-read accounting overflowed".to_owned()),
            bytes => Ok(bytes),
        }
    }
}

impl Layer for ReadAccounting {
    fn apply_service(&self, inner: Servicer) -> Servicer {
        Arc::new(CountingService {
            inner,
            accounting: self.clone(),
        })
    }
}

#[derive(Debug)]
struct CountingService {
    inner: Servicer,
    accounting: ReadAccounting,
}

impl Service for CountingService {
    type Reader = CountingReader;
    type Writer = oio::Writer;
    type Lister = oio::Lister;
    type Deleter = oio::Deleter;
    type Copier = oio::Copier;

    fn info(&self) -> ServiceInfo {
        self.inner.info()
    }
    fn capability(&self) -> Capability {
        self.inner.capability()
    }

    async fn create_dir(
        &self,
        ctx: &OperationContext,
        path: &str,
        args: OpCreateDir,
    ) -> Result<RpCreateDir> {
        self.inner.create_dir(ctx, path, args).await
    }

    async fn stat(&self, ctx: &OperationContext, path: &str, args: OpStat) -> Result<RpStat> {
        self.inner.stat(ctx, path, args).await
    }

    fn read(&self, ctx: &OperationContext, path: &str, args: OpRead) -> Result<Self::Reader> {
        Ok(CountingReader {
            inner: self.inner.read(ctx, path, args)?,
            accounting: self.accounting.clone(),
        })
    }

    fn write(&self, ctx: &OperationContext, path: &str, args: OpWrite) -> Result<Self::Writer> {
        self.inner.write(ctx, path, args)
    }

    fn delete(&self, ctx: &OperationContext) -> Result<Self::Deleter> {
        self.inner.delete(ctx)
    }

    fn list(&self, ctx: &OperationContext, path: &str, args: OpList) -> Result<Self::Lister> {
        self.inner.list(ctx, path, args)
    }

    fn copy(
        &self,
        ctx: &OperationContext,
        from: &str,
        to: &str,
        args: OpCopy,
        opts: OpCopier,
    ) -> Result<Self::Copier> {
        self.inner.copy(ctx, from, to, args, opts)
    }

    async fn rename(
        &self,
        ctx: &OperationContext,
        from: &str,
        to: &str,
        args: OpRename,
    ) -> Result<RpRename> {
        self.inner.rename(ctx, from, to, args).await
    }

    async fn presign(
        &self,
        ctx: &OperationContext,
        path: &str,
        args: OpPresign,
    ) -> Result<RpPresign> {
        self.inner.presign(ctx, path, args).await
    }
}

struct CountingReader {
    inner: oio::Reader,
    accounting: ReadAccounting,
}

impl oio::Read for CountingReader {
    async fn open(&self, range: BytesRange) -> Result<(RpRead, Box<dyn oio::ReadStreamDyn>)> {
        let (reply, inner) = self.inner.open(range).await?;
        Ok((
            reply,
            Box::new(CountingStream {
                inner,
                accounting: self.accounting.clone(),
            }),
        ))
    }

    async fn read(&self, range: BytesRange) -> Result<(RpRead, Buffer)> {
        let (reply, buffer) = self.inner.read(range).await?;
        self.accounting.record(buffer.len());
        Ok((reply, buffer))
    }
}

struct CountingStream {
    inner: Box<dyn oio::ReadStreamDyn>,
    accounting: ReadAccounting,
}

impl oio::ReadStream for CountingStream {
    async fn read(&mut self) -> Result<Buffer> {
        let buffer = self.inner.read().await?;
        self.accounting.record(buffer.len());
        Ok(buffer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::TryStreamExt;
    use opendal::Operator;

    #[tokio::test]
    async fn counts_delivered_ranges_and_streams_across_clones_without_stat_lengths() {
        let accounting = ReadAccounting::default();
        let operator = Operator::new(opendal::services::Memory::default())
            .unwrap()
            .layer(accounting.clone());
        operator.write("object", vec![0_u8; 1024]).await.unwrap();
        assert_eq!(
            operator.stat("object").await.unwrap().content_length(),
            1024
        );
        assert_eq!(accounting.bytes().unwrap(), 0);
        assert_eq!(
            operator
                .read_with("object")
                .range(2..5)
                .await
                .unwrap()
                .len(),
            3
        );
        let reader = operator.clone().reader("object").await.unwrap();
        let mut stream = reader.into_bytes_stream(7..11).await.unwrap();
        let mut streamed = 0;
        while let Some(bytes) = stream.try_next().await.unwrap() {
            streamed += bytes.len();
        }
        assert_eq!(streamed, 4);
        assert_eq!(accounting.bytes().unwrap(), 7);
        assert!(operator.read("missing").await.is_err());
        assert_eq!(accounting.bytes().unwrap(), 7);
        accounting.0.store(u64::MAX - 1, Ordering::Relaxed);
        operator.read_with("object").range(0..2).await.unwrap();
        assert!(accounting.bytes().is_err());
    }
}
