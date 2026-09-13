use std::fs::File;
use std::io::Read;
use std::ops::Range;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use format_worker_protocol::{
    HostMessage, MAX_RANGE, Reads, Result, Revision, WorkerMessage, read_bound, receive, send,
};
use prisena_parquet::{ParquetRandomAccess, ParquetRangeFuture};

enum Transport {
    Descriptor(File),
    Proxy(UnixStream),
}
struct Inner {
    transport: Transport,
    reads: Reads,
}

#[derive(Clone)]
pub struct Source {
    bound: Revision,
    inner: Arc<Mutex<Inner>>,
}

impl Source {
    pub fn descriptor(bound: Revision, file: File) -> Self {
        Self {
            bound,
            inner: Arc::new(Mutex::new(Inner {
                transport: Transport::Descriptor(file),
                reads: Reads::default(),
            })),
        }
    }
    pub fn proxy(bound: Revision, stream: UnixStream) -> Self {
        Self {
            bound,
            inner: Arc::new(Mutex::new(Inner {
                transport: Transport::Proxy(stream),
                reads: Reads::default(),
            })),
        }
    }
    pub fn reads(&self) -> Result<Reads> {
        Ok(self.inner.lock().map_err(|_| "source lock poisoned")?.reads)
    }
    fn read(&self, range: Range<u64>) -> Result<Bytes> {
        if range.start > range.end || range.end > self.bound.bytes {
            return Err("source range outside bound file".into());
        }
        // The whole result is bounded by the 128 MiB source limit; transport
        // chunks are capped separately. No eager whole-file preload is used.
        let mut output = Vec::with_capacity((range.end - range.start) as usize);
        let mut inner = self.inner.lock().map_err(|_| "source lock poisoned")?;
        let mut offset = range.start;
        while offset < range.end {
            let length = (range.end - offset).min(MAX_RANGE);
            inner.reads.check(length)?;
            let bytes = match &mut inner.transport {
                Transport::Descriptor(file) => read_bound(file, &self.bound, offset, length)?,
                Transport::Proxy(stream) => {
                    send(stream, &WorkerMessage::Read { offset, length })?;
                    match receive::<HostMessage>(stream)? {
                        HostMessage::Range { length: returned } if returned == length => {
                            let mut bytes = vec![0; length as usize];
                            stream.read_exact(&mut bytes)?;
                            bytes
                        }
                        _ => return Err("unexpected range reply".into()),
                    }
                }
            };
            inner.reads.delivered(length)?;
            output.extend_from_slice(&bytes);
            offset += length;
        }
        Ok(Bytes::from(output))
    }
}

impl ParquetRandomAccess for Source {
    fn len(&self) -> u64 {
        self.bound.bytes
    }
    fn read_range(&self, range: Range<u64>) -> ParquetRangeFuture<'_> {
        let source = self.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || source.read(range))
                .await
                .map_err(|e| format!("source task failed: {e}"))?
                .map_err(|e| e.to_string())
        })
    }
}
