// Trusted hand-built Avro fixture encoder, no production parsing/authority.
fn long(out: &mut Vec<u8>, value: i64) {
    let mut n = ((value as u64) << 1) ^ ((value >> 63) as u64);
    while n >= 128 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}
fn bytes(out: &mut Vec<u8>, data: &[u8]) {
    long(out, data.len() as i64);
    out.extend_from_slice(data);
}
pub(crate) const NESTED_METADATA: &str = r#"{"type":"record","name":"Entry","fields":[{"name":"status","type":"int","default":0},{"name":"data_file","type":{"type":"record","name":"DataFile","fields":[{"name":"partition","type":{"type":"record","name":"P","fields":[]}},{"name":"value_counts","type":["null",{"type":"array","logicalType":"map","items":{"type":"record","name":"K","fields":[{"name":"key","type":"int"},{"name":"value","type":"long"}]}}],"default":null},{"name":"tags","type":{"type":"map","values":["null","string"]}},{"name":"f1","type":{"type":"fixed","name":"F","size":4}},{"name":"f2","type":"F"},{"name":"d1","type":{"type":"fixed","name":"D","size":17,"logicalType":"decimal","precision":40,"scale":2}},{"name":"d2","type":"D"}]}}]}"#;
pub(crate) fn nested_payload(duplicate: bool, sized_bad: bool) -> Vec<u8> {
    let mut out = Vec::new();
    long(&mut out, 1);
    long(&mut out, 1); //status1,nonnull nullable metric
    if sized_bad {
        long(&mut out, -2);
        long(&mut out, 3);
    } else {
        long(&mut out, 2);
    }
    long(&mut out, 7);
    long(&mut out, 11);
    long(&mut out, if duplicate { 7 } else { 8 });
    long(&mut out, 0);
    long(&mut out, 0);
    long(&mut out, 2);
    bytes(&mut out, b"tag");
    long(&mut out, 1);
    bytes(&mut out, b"v");
    bytes(&mut out, b"none");
    long(&mut out, 0);
    long(&mut out, 0);
    out.extend_from_slice(b"ABCDEFGH");
    out.extend_from_slice(&[0; 16]);
    out.push(1);
    out.extend_from_slice(&[0; 16]);
    out.push(2);
    out
}
