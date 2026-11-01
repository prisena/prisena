//! Socket-layer accounting: TLS records/handshakes and automatic traffic count.
use std::{
    io,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::TcpStream,
};

#[derive(Default)]
struct State {
    received: u64,
    sent: u64,
    input_limit: u64,
    traffic_limit: u64,
}
#[derive(Clone)]
pub(super) struct Network(Arc<Mutex<State>>);
impl Network {
    pub fn new(input_limit: u64) -> Self {
        Self(Arc::new(Mutex::new(State {
            input_limit,
            traffic_limit: u64::MAX,
            ..State::default()
        })))
    }
    pub fn received(&self) -> u64 {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).received
    }
    pub fn total(&self) -> u64 {
        let s = self.0.lock().unwrap_or_else(|p| p.into_inner());
        s.received.saturating_add(s.sent)
    }
    pub fn input_limit(&self, limit: u64) {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).input_limit = limit;
    }
    pub fn cleanup_budget(&self, budget: u64) {
        let mut s = self.0.lock().unwrap_or_else(|p| p.into_inner());
        s.input_limit = u64::MAX;
        s.traffic_limit = s.received.saturating_add(s.sent).saturating_add(budget);
    }
    pub fn cleanup_left(&self) -> u64 {
        let s = self.0.lock().unwrap_or_else(|p| p.into_inner());
        s.traffic_limit
            .saturating_sub(s.received.saturating_add(s.sent))
    }
}
#[derive(Debug)]
pub(super) struct NetworkLimit;
impl std::fmt::Display for NetworkLimit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("browser network budget exhausted")
    }
}
impl std::error::Error for NetworkLimit {}
fn exhausted() -> io::Error {
    io::Error::other(NetworkLimit)
}
pub(super) struct MeteredTcp {
    tcp: TcpStream,
    pub network: Network,
}
impl MeteredTcp {
    pub fn new(tcp: TcpStream, network: Network) -> Self {
        Self { tcp, network }
    }
}
impl AsyncRead for MeteredTcp {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let mut state = this.network.0.lock().unwrap_or_else(|p| p.into_inner());
        let left = state.input_limit.saturating_sub(state.received).min(
            state
                .traffic_limit
                .saturating_sub(state.received.saturating_add(state.sent)),
        );
        let take = buf
            .remaining()
            .min(usize::try_from(left).unwrap_or(usize::MAX));
        if buf.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        if take == 0 {
            return Poll::Ready(Err(exhausted()));
        }
        let mut limited = ReadBuf::new(buf.initialize_unfilled_to(take));
        match Pin::new(&mut this.tcp).poll_read(cx, &mut limited) {
            Poll::Ready(Ok(())) => {
                let n = limited.filled().len();
                buf.advance(n);
                state.received = state.received.saturating_add(n as u64);
                Poll::Ready(Ok(()))
            }
            other => other,
        }
    }
}
impl AsyncWrite for MeteredTcp {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let mut state = this.network.0.lock().unwrap_or_else(|p| p.into_inner());
        let left = state
            .traffic_limit
            .saturating_sub(state.received.saturating_add(state.sent));
        let take = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        if !buf.is_empty() && take == 0 {
            return Poll::Ready(Err(exhausted()));
        }
        match Pin::new(&mut this.tcp).poll_write(cx, &buf[..take]) {
            Poll::Ready(Ok(n)) => {
                state.sent = state.sent.saturating_add(n as u64);
                Poll::Ready(Ok(n))
            }
            other => other,
        }
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().tcp).poll_flush(cx)
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().tcp).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    #[tokio::test]
    async fn capture_ciphertext_allowance_starts_after_actual_handshake_input() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let tcp = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (mut peer, _) = listener.accept().await.unwrap();
        let network = Network::new(3);
        let mut stream = MeteredTcp::new(tcp, network.clone());
        peer.write_all(b"abc12345!").await.unwrap();
        let mut bytes = [0; 16];
        assert_eq!(stream.read(&mut bytes).await.unwrap(), 3);
        let handshake = network.received();
        network.input_limit(super::super::limits::capture_ciphertext_limit(
            handshake, 2, 1,
        ));
        assert_eq!(stream.read(&mut bytes).await.unwrap(), 5);
        assert_eq!(network.received() - handshake, 5);
        assert!(
            stream
                .read(&mut bytes)
                .await
                .unwrap_err()
                .get_ref()
                .unwrap()
                .is::<NetworkLimit>()
        );
    }
    #[tokio::test]
    async fn handshake_input_and_bidirectional_cleanup_limits_are_socket_bounds() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let tcp = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (mut peer, _) = listener.accept().await.unwrap();
        let network = Network::new(3);
        let mut stream = MeteredTcp::new(tcp, network.clone());
        peer.write_all(b"abcdef").await.unwrap();
        let mut input = [0; 16];
        assert_eq!(stream.read(&mut input).await.unwrap(), 3);
        assert_eq!(network.received(), 3);
        assert!(stream.read(&mut input).await.is_err());
        let before = network.total();
        network.cleanup_budget(5);
        stream.write_all(b"hi").await.unwrap();
        assert_eq!(stream.read(&mut input).await.unwrap(), 3);
        assert_eq!(network.total() - before, 5);
        assert_eq!(network.cleanup_left(), 0);
        assert!(stream.write_all(b"!").await.is_err());
    }
}
