//! Bounded DIGEST-MD5 integrity and two-key 3DES record protection.
use des::{
    TdesEde2,
    cipher::{Block, BlockCipherDecrypt, BlockCipherEncrypt, KeyInit},
};
use hmac::{Mac, SimpleHmac};
use md5::Md5;
use prisena_hdfs_nn::{Operation, VerifiedSourceAllowance};
use subtle::ConstantTimeEq;
use tokio::net::TcpStream;
use zeroize::{Zeroize, Zeroizing};

use crate::{Failure, LimitReason, Result};

use super::{MAX_RECORD_BYTES, Protection, digest::hash};

const MAC_BYTES: usize = 10;
const TRAILER_BYTES: usize = 6;
const BLOCK_BYTES: usize = 8;
const TYPE: [u8; 2] = [0, 1];
const CLIENT_SIGN: &[u8] = b"Digest session key to client-to-server signing key magic constant";
const SERVER_SIGN: &[u8] = b"Digest session key to server-to-client signing key magic constant";
const CLIENT_SEAL: &[u8] = b"Digest H(A1) to client-to-server sealing key magic constant";
const SERVER_SEAL: &[u8] = b"Digest H(A1) to server-to-client sealing key magic constant";

pub(crate) struct Records {
    receive: Direction,
    send: Direction,
    send_chunk: usize,
    buffered: Zeroizing<Vec<u8>>,
    position: usize,
}

impl Records {
    pub(super) fn new(
        session_key: &[u8; 16],
        protection: Protection,
        send_limit: usize,
    ) -> Result<Option<Self>> {
        let privacy = match protection {
            Protection::Authentication => return Ok(None),
            Protection::Integrity => false,
            Protection::Privacy => true,
        };
        let overhead = MAC_BYTES + TRAILER_BYTES + if privacy { BLOCK_BYTES } else { 0 };
        let send_chunk = send_limit
            .checked_sub(overhead)
            .filter(|limit| *limit > 0)
            .ok_or(Failure::Protocol)?;
        Ok(Some(Self {
            receive: Direction::new(session_key, SERVER_SIGN, privacy.then_some(SERVER_SEAL)),
            send: Direction::new(session_key, CLIENT_SIGN, privacy.then_some(CLIENT_SEAL)),
            send_chunk,
            buffered: Zeroizing::new(Vec::new()),
            position: 0,
        }))
    }

    pub async fn read_exact(
        &mut self,
        operation: &mut Operation,
        stream: &TcpStream,
        output: &mut [u8],
        source_start: usize,
        source: &mut VerifiedSourceAllowance,
    ) -> Result<()> {
        let mut written = 0;
        while written < output.len() {
            if self.position == self.buffered.len() {
                self.read_record(operation, stream).await?;
            }
            let count = (output.len() - written).min(self.buffered.len() - self.position);
            let end = written + count;
            let source_bytes = end.saturating_sub(source_start.max(written));
            operation.consume_verified_source(source, source_bytes as u64)?;
            output[written..end]
                .copy_from_slice(&self.buffered[self.position..self.position + count]);
            self.position += count;
            written = end;
        }
        operation.checkpoint()
    }

    async fn read_record(&mut self, operation: &mut Operation, stream: &TcpStream) -> Result<()> {
        let mut prefix = [0; 4];
        operation.read_exact(stream, &mut prefix).await?;
        let length = u32::from_be_bytes(prefix) as usize;
        if length <= MAC_BYTES + TRAILER_BYTES {
            return Err(Failure::Protocol);
        }
        if length > MAX_RECORD_BYTES {
            return Err(Failure::Limit(LimitReason::ProtocolInput));
        }
        operation.check_wire_bytes(length)?;
        self.buffered.zeroize();
        self.buffered
            .try_reserve_exact(length)
            .map_err(|_| Failure::Allocation)?;
        self.buffered.resize(length, 0);
        operation.read_exact(stream, &mut self.buffered).await?;
        let plaintext = self.receive.open(&mut self.buffered)?;
        self.buffered[plaintext..].zeroize();
        self.buffered.truncate(plaintext);
        self.position = 0;
        Ok(())
    }

    pub async fn write_all(
        &mut self,
        operation: &mut Operation,
        stream: &TcpStream,
        input: &[u8],
    ) -> Result<()> {
        for part in input.chunks(self.send_chunk) {
            let frame = self.send.seal(part)?;
            operation.write_all(stream, &frame).await?;
        }
        Ok(())
    }

    pub fn unbuffered(&self, bytes: usize) -> usize {
        bytes.saturating_sub(self.buffered.len() - self.position)
    }

    pub(super) fn unwrap_cipher_key(&mut self, bytes: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        // The ciphertext contains one AES key and the 3DES record overhead.
        if bytes.len() > 32 + MAC_BYTES + BLOCK_BYTES + TRAILER_BYTES {
            return Err(Failure::Limit(LimitReason::ProtocolInput));
        }
        let mut key = Zeroizing::new(bytes.to_vec());
        let length = self.receive.open(&mut key)?;
        key[length..].zeroize();
        key.truncate(length);
        Ok(key)
    }
}

struct Direction {
    signing: Zeroizing<[u8; 16]>,
    sealing: Option<Cbc>,
    sequence: u32,
}

impl Direction {
    fn new(key: &[u8; 16], signing: &[u8], sealing: Option<&[u8]>) -> Self {
        Self {
            signing: Zeroizing::new(hash(&[key, signing])),
            sealing: sealing.map(|magic| Cbc::new(&Zeroizing::new(hash(&[key, magic])))),
            sequence: 0,
        }
    }

    fn mac(&self, bytes: &[u8]) -> Result<[u8; MAC_BYTES]> {
        let mut mac = <SimpleHmac<Md5> as hmac::KeyInit>::new_from_slice(self.signing.as_ref())
            .map_err(|_| Failure::Protocol)?;
        mac.update(&self.sequence.to_be_bytes());
        mac.update(bytes);
        let tag = mac.finalize().into_bytes();
        tag[..MAC_BYTES].try_into().map_err(|_| Failure::Protocol)
    }

    fn seal(&mut self, bytes: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let next = self.sequence.checked_add(1).ok_or(Failure::Protocol)?;
        let mac = self.mac(bytes)?;
        let padding = self
            .sealing
            .as_ref()
            .map_or(0, |_| BLOCK_BYTES - (bytes.len() + MAC_BYTES) % BLOCK_BYTES);
        let length = bytes.len() + padding + MAC_BYTES + TRAILER_BYTES;
        let mut frame = Zeroizing::new(Vec::new());
        frame
            .try_reserve_exact(length + 4)
            .map_err(|_| Failure::Allocation)?;
        frame.extend_from_slice(&(length as u32).to_be_bytes());
        frame.extend_from_slice(bytes);
        frame.resize(4 + bytes.len() + padding, padding as u8);
        frame.extend_from_slice(&mac);
        if let Some(cipher) = &mut self.sealing {
            cipher.encrypt(&mut frame[4..]);
        }
        frame.extend_from_slice(&TYPE);
        frame.extend_from_slice(&self.sequence.to_be_bytes());
        self.sequence = next;
        Ok(frame)
    }

    fn open(&mut self, record: &mut [u8]) -> Result<usize> {
        let next = self.sequence.checked_add(1).ok_or(Failure::Protocol)?;
        let protected_len = record
            .len()
            .checked_sub(TRAILER_BYTES)
            .filter(|len| *len > MAC_BYTES)
            .ok_or(Failure::Protocol)?;
        let (protected, trailer) = record.split_at_mut(protected_len);
        if trailer[..2] != TYPE || trailer[2..] != self.sequence.to_be_bytes() {
            return Err(Failure::Protocol);
        }
        let mut plain_len = protected_len - MAC_BYTES;
        if let Some(cipher) = &mut self.sealing {
            if !protected_len.is_multiple_of(BLOCK_BYTES) {
                return Err(Failure::Protocol);
            }
            cipher.decrypt(protected);
            let padding = usize::from(protected[plain_len - 1]);
            let end = plain_len;
            plain_len = plain_len
                .checked_sub(padding)
                .filter(|len| *len > 0 && (1..=BLOCK_BYTES).contains(&padding))
                .ok_or(Failure::Protocol)?;
            if protected[plain_len..end]
                .iter()
                .any(|&byte| usize::from(byte) != padding)
            {
                return Err(Failure::Protocol);
            }
        }
        let expected = self.mac(&protected[..plain_len])?;
        if !bool::from(expected.ct_eq(&protected[protected_len - MAC_BYTES..])) {
            return Err(Failure::Protocol);
        }
        self.sequence = next;
        Ok(plain_len)
    }
}

struct Cbc {
    cipher: TdesEde2,
    chain: Zeroizing<[u8; BLOCK_BYTES]>,
}

impl Cbc {
    fn new(seal: &[u8; 16]) -> Self {
        let mut key = Zeroizing::new([0; 16]);
        for (i, output) in key.as_chunks_mut::<8>().0.iter_mut().enumerate() {
            let mut packed = Zeroizing::new([0; 8]);
            packed[1..].copy_from_slice(&seal[i * 7..i * 7 + 7]);
            let bits = u64::from_be_bytes(*packed);
            for (j, byte) in output.iter_mut().enumerate() {
                let seven = ((bits >> (49 - 7 * j)) & 127) as u8;
                *byte = (seven << 1) | (1 ^ (seven.count_ones() as u8 & 1));
            }
        }
        let mut chain = Zeroizing::new([0; BLOCK_BYTES]);
        chain.copy_from_slice(&seal[8..]);
        Self {
            cipher: TdesEde2::new((&*key).into()),
            chain,
        }
    }

    fn encrypt(&mut self, bytes: &mut [u8]) {
        for bytes in bytes.as_chunks_mut::<BLOCK_BYTES>().0 {
            for (byte, previous) in bytes.iter_mut().zip(self.chain.iter()) {
                *byte ^= previous;
            }
            let mut block = Block::<TdesEde2>::from(*bytes);
            self.cipher.encrypt_block(&mut block);
            bytes.copy_from_slice(&block);
            self.chain.copy_from_slice(bytes);
        }
    }

    fn decrypt(&mut self, bytes: &mut [u8]) {
        for bytes in bytes.as_chunks_mut::<BLOCK_BYTES>().0 {
            let mut block = Block::<TdesEde2>::from(*bytes);
            self.cipher.decrypt_block(&mut block);
            for (byte, previous) in block.iter_mut().zip(self.chain.iter()) {
                *byte ^= previous;
            }
            self.chain.copy_from_slice(bytes);
            bytes.copy_from_slice(&block);
            block.zeroize();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use prisena_hdfs_contract::Endpoint;
    use prisena_hdfs_nn::{Cancellation, OperationLimits};
    use tokio::{io::AsyncWriteExt, net::TcpListener};

    use super::*;

    #[test]
    fn protected_records_reject_tampering_and_replay() {
        for sealing in [None, Some(SERVER_SEAL)] {
            let session_key = [0xaf; 16];
            let mut sender = Direction::new(&session_key, SERVER_SIGN, sealing);
            let mut receiver = Direction::new(&session_key, SERVER_SIGN, sealing);
            let mut other_receiver = Direction::new(&session_key, SERVER_SIGN, sealing);
            let first = sender.seal(b"the first record").unwrap();
            let second = sender.seal(b"the following record").unwrap();
            let mut tampered = first[4..].to_vec();
            tampered[0] ^= 1;
            assert_eq!(other_receiver.open(&mut tampered), Err(Failure::Protocol));
            for (frame, expected) in [
                (&first, b"the first record".as_slice()),
                (&second, b"the following record".as_slice()),
            ] {
                let mut record = frame[4..].to_vec();
                let len = receiver.open(&mut record).unwrap();
                assert_eq!(&record[..len], expected);
            }
            assert_eq!(
                receiver.open(&mut first[4..].to_vec()),
                Err(Failure::Protocol)
            );
        }
    }

    async fn connection(cancellation: Cancellation) -> (Operation, TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let mut operation = Operation::new(
            OperationLimits {
                deadline: Instant::now() + Duration::from_secs(5),
                logical_requests: 1,
                physical_attempts: 1,
                source_bytes: 1024,
                wire_bytes: 1 << 20,
            },
            cancellation,
        );
        operation.begin_logical_request().unwrap();
        let endpoint = Endpoint::new("127.0.0.1", address.port()).unwrap();
        operation.freeze_endpoint(&endpoint).await.unwrap();
        let stream = operation.connect(address).await.unwrap();
        let (peer, _) = listener.accept().await.unwrap();
        (operation, stream, peer)
    }

    #[tokio::test]
    async fn incomplete_or_oversized_records_do_not_release_source_bytes() {
        let cancellation = Cancellation::default();
        let (mut operation, stream, mut peer) = connection(cancellation.clone()).await;
        let mut source = operation.reserve_verified_source(1024).unwrap();
        let mut records = Records::new(&[1; 16], Protection::Integrity, MAX_RECORD_BYTES)
            .unwrap()
            .unwrap();
        peer.write_all(&[0, 0, 0, 64, 0, 0]).await.unwrap();
        let mut output = [0xbb; 8];
        {
            let pending = records.read_exact(&mut operation, &stream, &mut output, 0, &mut source);
            tokio::pin!(pending);
            assert!(
                tokio::time::timeout(Duration::from_millis(10), &mut pending)
                    .await
                    .is_err()
            );
            cancellation.cancel();
            assert_eq!(pending.await, Err(Failure::Canceled));
        }
        assert_eq!(operation.usage().source_bytes, 0);
        assert_eq!(output, [0xbb; 8]);

        let (mut operation, stream, mut peer) = connection(Cancellation::default()).await;
        let mut source = operation.reserve_verified_source(1024).unwrap();
        let mut records = Records::new(&[1; 16], Protection::Privacy, MAX_RECORD_BYTES)
            .unwrap()
            .unwrap();
        peer.write_all(&((MAX_RECORD_BYTES + 1) as u32).to_be_bytes())
            .await
            .unwrap();
        assert_eq!(
            records
                .read_exact(&mut operation, &stream, &mut output, 0, &mut source)
                .await,
            Err(Failure::Limit(LimitReason::ProtocolInput))
        );
        assert_eq!(operation.usage().wire_bytes_received, 4);
        assert_eq!(operation.usage().source_bytes, 0);
        assert_eq!(output, [0xbb; 8]);
    }
}
