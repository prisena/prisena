mod allocations;
use krb5::token::{ContextKey, PerMessageTokens, Role};
fn main() {
    const P: usize = 1024 * 1024;
    for (rrc, tamper) in [(0, false), (37, false), (37, true)] {
        let sender = PerMessageTokens::new(
            ContextKey::new(20, &[0x53; 32]).unwrap(),
            Role::Acceptor,
            true,
        );
        let receiver = PerMessageTokens::new(
            ContextKey::new(20, &[0x53; 32]).unwrap(),
            Role::Initiator,
            true,
        );
        let input = vec![0x39; P];
        let mut token = sender
            .emit_wrap_full(42, &input, 0, rrc, Some(&[0x29; 16]))
            .unwrap();
        assert_eq!(token.len(), P + 72);
        if tamper {
            *token.last_mut().unwrap() ^= 1;
        }
        let ((length, capacity), stats) =
            allocations::count_allocations(|| match receiver.unwrap(&token) {
                Ok(value) => {
                    assert!(!tamper);
                    let shape = (value.message.len(), value.message.capacity());
                    drop(value);
                    shape
                }
                Err(_) => {
                    assert!(tamper);
                    (0, 0)
                }
            });
        assert_eq!(length, if tamper { 0 } else { P });
        assert!(capacity <= P + 32);
        assert_eq!(stats.live_requested_bytes, 0);
        assert_eq!(stats.unmatched_deallocation_bytes, 0);
        assert!(stats.peak_requested_bytes <= 2 * P + 136);
        println!(
            "NN_RECEIVE_CANDIDATE plain={P} token={} rrc={rrc} tampered={tamper} requested_peak={} output_capacity={capacity} calls={}",
            token.len(),
            stats.peak_requested_bytes,
            stats.calls
        );
    }
    println!(
        "NN_LAYOUT mechanism={} message_tokens={} context_key={} verified={} plaintext={} aes256={} hmac_sha384={} sha384={}",
        std::mem::size_of::<prisena_hdfs_nn::sasl::Mechanism>(),
        std::mem::size_of::<PerMessageTokens<ContextKey>>(),
        std::mem::size_of::<ContextKey>(),
        std::mem::size_of::<krb5::token::Verified>(),
        std::mem::size_of::<prisena_hdfs_nn::sasl::Plaintext>(),
        std::mem::size_of::<aes::Aes256>(),
        std::mem::size_of::<hmac::Hmac<sha2::Sha384>>(),
        std::mem::size_of::<sha2::Sha384>()
    );
}
