//! Raw control IO staging before the transport's existing decoder backing.
//! This kernel owns no account/Source and supplies no Ready/retirement fact.
//! The actual Host must prepay/adopt its fixed stack overlap before HDFS IO;
//! destination backing and all codec aliases require independent original fees.
use std::{
    io,
    pin::Pin,
    task::{Context, Poll},
};
use tokio::io::{AsyncRead, ReadBuf};

/// One actual existing task polls the socket. No new FD, task, lane, heap
/// buffer or HTTP request is introduced by this stack staging kernel.
pub(crate) fn poll_before_copy<T: AsyncRead + Unpin>(
    stream: &mut T,
    cx: &mut Context<'_>,
    destination: &mut ReadBuf<'_>,
    mut before_native_copy: impl FnMut() -> io::Result<()>,
) -> Poll<io::Result<()>> {
    if destination.remaining() == 0 {
        return Poll::Ready(Ok(()));
    }
    // First check handles a descriptor already queued before polling IO.
    before_native_copy()?;
    let mut scratch = prisena_format_plugin_contract::reader_preaccount::ControlReadStorage::new();
    let extent = scratch.len().min(destination.remaining());
    let mut raw = ReadBuf::new(&mut scratch[..extent]);
    match Pin::new(stream).poll_read(cx, &mut raw) {
        Poll::Ready(Ok(())) => {
            // A descriptor can arrive while the socket poll is already running.
            // Keep every byte private on this stack until the second original
            // import/admission fence succeeds; no codec buffer changed yet.
            before_native_copy()?;
            destination.put_slice(raw.filled());
            Poll::Ready(Ok(()))
        }
        Poll::Ready(Err(error)) => Poll::Ready(Err(error)),
        Poll::Pending => Poll::Pending,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Arriving<'a> {
        descriptor: &'a Cell<bool>,
        reads: &'a Cell<usize>,
    }
    impl AsyncRead for Arriving<'_> {
        fn poll_read(
            self: Pin<&mut Self>,
            _: &mut Context<'_>,
            out: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            self.reads.set(self.reads.get() + 1);
            // Deterministically pin the hard ordering: the first admission
            // check completed and read began BEFORE descriptor arrival.
            assert!(!self.descriptor.replace(true));
            out.put_slice(b"native-control");
            Poll::Ready(Ok(()))
        }
    }
    #[test]
    fn descriptor_arriving_inside_actual_poll_is_checked_before_destination_copy() {
        let descriptor = Cell::new(false);
        let reads = Cell::new(0);
        let checks = Cell::new(0);
        let mut stream = Arriving {
            descriptor: &descriptor,
            reads: &reads,
        };
        let mut backing = [0xa5; 32];
        let mut out = ReadBuf::new(&mut backing);
        out.put_slice(b"prefix:");
        let mut cx = Context::from_waker(std::task::Waker::noop());
        let result = poll_before_copy(&mut stream, &mut cx, &mut out, || {
            let n = checks.get();
            checks.set(n + 1);
            if n == 0 {
                assert!(!descriptor.get());
                Ok(())
            } else {
                assert!(descriptor.get());
                Err(io::Error::from(io::ErrorKind::PermissionDenied))
            }
        });
        assert!(
            matches!(result, Poll::Ready(Err(ref e)) if e.kind() == io::ErrorKind::PermissionDenied)
        );
        assert_eq!(checks.get(), 2);
        assert_eq!(reads.get(), 1);
        assert_eq!(out.filled(), b"prefix:");
        assert!(
            backing[7..].iter().all(|b| *b == 0xa5),
            "unadmitted raw bytes never touched codec backing"
        );
    }
    #[test]
    fn successful_second_check_preserves_prior_prefix_and_copies_once() {
        let descriptor = Cell::new(false);
        let reads = Cell::new(0);
        let checks = Cell::new(0);
        let mut stream = Arriving {
            descriptor: &descriptor,
            reads: &reads,
        };
        let mut bytes = [0; 32];
        let mut out = ReadBuf::new(&mut bytes);
        out.put_slice(b"prefix:");
        let mut cx = Context::from_waker(std::task::Waker::noop());
        assert!(matches!(
            poll_before_copy(&mut stream, &mut cx, &mut out, || {
                checks.set(checks.get() + 1);
                Ok(())
            }),
            Poll::Ready(Ok(()))
        ));
        assert_eq!(out.filled(), b"prefix:native-control");
        assert_eq!(checks.get(), 2);
        assert_eq!(reads.get(), 1);
    }
    #[test]
    fn pre_read_refusal_does_not_poll_socket_or_change_destination() {
        let descriptor = Cell::new(false);
        let reads = Cell::new(0);
        let mut stream = Arriving {
            descriptor: &descriptor,
            reads: &reads,
        };
        let mut bytes = [0xa5; 32];
        let mut out = ReadBuf::new(&mut bytes);
        let mut cx = Context::from_waker(std::task::Waker::noop());
        assert!(matches!(
            poll_before_copy(&mut stream, &mut cx, &mut out, || Err(io::Error::from(
                io::ErrorKind::PermissionDenied
            ))),
            Poll::Ready(Err(_))
        ));
        assert_eq!(reads.get(), 0);
        assert!(out.filled().is_empty());
        assert_eq!(bytes, [0xa5; 32]);
    }
    #[test]
    fn pending_performs_no_after_read_fence_and_never_touches_destination() {
        struct Pending;
        impl AsyncRead for Pending {
            fn poll_read(
                self: Pin<&mut Self>,
                _: &mut Context<'_>,
                _: &mut ReadBuf<'_>,
            ) -> Poll<io::Result<()>> {
                Poll::Pending
            }
        }
        let calls = Cell::new(0);
        let mut bytes = [0xa5; 32];
        let mut out = ReadBuf::new(&mut bytes);
        let mut cx = Context::from_waker(std::task::Waker::noop());
        assert!(
            poll_before_copy(&mut Pending, &mut cx, &mut out, || {
                calls.set(calls.get() + 1);
                Ok(())
            })
            .is_pending()
        );
        assert_eq!(calls.get(), 1);
        assert!(out.filled().is_empty());
        assert_eq!(bytes, [0xa5; 32]);
    }
}
