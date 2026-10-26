pub fn each_case(mut visit: impl FnMut(&[u8])) {
    for b in [
        r#"{"a":1,"\u0061":2}"#,
        r#"{"":1,"":2}"#,
        r#"{"a":{"k":1},"b":{"k":2}}"#,
        r#"{"𝄞":1,"\ud834\udd1e":2}"#,
        r#"["\ud800",-1e9999]"#,
        r#"{"a":"\\\"","b":[{"a":[1,2,3]},null]}"#,
    ] {
        visit(b.as_bytes());
    }
    let alphabet = b"{}[]\"\\,:01-+.eEtruefalsn \r\t\n\x00\xff";
    let mut state = 0x4855_4449u64;
    for _ in 0..10_000 {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let len = (state >> 32) as usize % 96;
        let mut bytes = Vec::with_capacity(len);
        for _ in 0..len {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            bytes.push(alphabet[(state >> 32) as usize % alphabet.len()]);
        }
        visit(&bytes);
    }
    for width in 0..64 {
        let mut b = String::from("{");
        for i in 0..width {
            if i > 0 {
                b.push(',');
            }
            b.push_str(&format!("\"k{i}\":[\"\\u0061\",{{\"nested\":{i}}}]"));
        }
        b.push('}');
        visit(b.as_bytes());
    }
}
pub fn fingerprint(hash: &mut u64, bytes: &[u8]) {
    for b in (bytes.len() as u64).to_le_bytes().iter().chain(bytes) {
        *hash = (*hash ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3);
    }
}
