//! Private framing owner: a failed transaction permanently fences its stream.
use format_worker_protocol::{ObjectErrorCode, Result};
use std::fmt;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;

pub struct BrokerChannel {
    stream: UnixStream,
    poisoned: bool,
}
impl BrokerChannel {
    pub fn new(stream: UnixStream) -> Self {
        Self {
            stream,
            poisoned: false,
        }
    }
    pub fn check_live(&self) -> Result<()> {
        if self.poisoned {
            return Err("broker channel is permanently fenced".into());
        }
        Ok(())
    }
    pub fn transaction<T>(
        &mut self,
        operation: impl FnOnce(&mut UnixStream) -> Result<T>,
    ) -> Result<T> {
        self.check_live()?;
        let result = operation(&mut self.stream);
        if result
            .as_ref()
            .err()
            .is_some_and(|error| error.downcast_ref::<Rejected>().is_none())
        {
            self.poisoned = true;
            let _ = self.stream.shutdown(Shutdown::Both);
        }
        result
    }
}
#[derive(Debug)]
struct Rejected(ObjectErrorCode);
impl fmt::Display for Rejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "bound source rejected request: {:?}", self.0)
    }
}
impl std::error::Error for Rejected {}
pub fn rejected(code: ObjectErrorCode) -> Box<dyn std::error::Error + Send + Sync> {
    Box::new(Rejected(code))
}

#[cfg(test)]
mod tests {
    use super::*;
    use format_worker_protocol::{HostMessage, receive};
    use std::io::Write;
    #[test]
    fn residual_body_that_looks_like_a_frame_cannot_be_reparsed_after_poison() {
        let (worker, mut host) = UnixStream::pair().unwrap();
        let mut queued = Vec::new();
        for value in [
            HostMessage::ObjectRange {
                object_id: "wrong-object".into(),
                offset: 0,
                length: 4,
            },
            HostMessage::Range { length: 4 },
        ] {
            let frame = serde_json::to_vec(&value).unwrap();
            queued.extend_from_slice(&(frame.len() as u32).to_be_bytes());
            queued.extend_from_slice(&frame);
        }
        host.write_all(&queued).unwrap();
        let mut broker = BrokerChannel::new(worker);
        let result:Result<()> = broker.transaction(|channel| { let reply = receive::<HostMessage>(channel)?; if !matches!(reply, HostMessage::ObjectRange { object_id, .. } if object_id == "expected") { return Err("echo mismatch".into()); } Ok(()) });
        assert!(result.is_err());
        let mut parsed = false;
        let retry: Result<HostMessage> = broker.transaction(|channel| {
            parsed = true;
            receive(channel)
        });
        assert!(retry.is_err());
        assert!(!parsed);
    }
    #[test]
    fn only_complete_typed_rejection_leaves_a_channel_reusable() {
        let (worker, _host) = UnixStream::pair().unwrap();
        let mut broker = BrokerChannel::new(worker);
        let result: Result<()> =
            broker.transaction(|_| Err(rejected(ObjectErrorCode::BudgetExceeded)));
        assert!(result.is_err());
        assert!(broker.check_live().is_ok());
        let result: Result<()> = broker
            .transaction(|_| Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into()));
        assert!(result.is_err());
        assert!(broker.check_live().is_err());
    }
}
