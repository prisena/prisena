//! Runtime test PKI: an Ed25519 CA and a leaf for `localhost`, 127.0.0.1
//! and ::1, generated per test run from the OS random source and signed
//! through rustls' own ring signer. Nothing is stored in git, and no
//! certificate-generation crate enters the graph.

use rustls::SignatureScheme;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};

pub(crate) struct TestPki {
    pub ca: CertificateDer<'static>,
    pub leaf: CertificateDer<'static>,
    pub key: PrivatePkcs8KeyDer<'static>,
}

const ED25519: &[u8] = &[0x2b, 0x65, 0x70];

fn der(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    let length = content.len();
    if length < 0x80 {
        out.push(length as u8);
    } else if length <= 0xff {
        out.extend_from_slice(&[0x81, length as u8]);
    } else {
        out.extend_from_slice(&[0x82, (length >> 8) as u8, length as u8]);
    }
    out.extend_from_slice(content);
    out
}

fn sequence(parts: &[&[u8]]) -> Vec<u8> {
    der(0x30, &parts.concat())
}

fn oid(content: &[u8]) -> Vec<u8> {
    der(0x06, content)
}

fn name(common_name: &str) -> Vec<u8> {
    let attribute = sequence(&[
        &oid(&[0x55, 0x04, 0x03]),
        &der(0x0c, common_name.as_bytes()),
    ]);
    sequence(&[&der(0x31, &attribute)])
}

fn extension(id: &[u8], critical: bool, value: &[u8]) -> Vec<u8> {
    let id = oid(id);
    let value = der(0x04, value);
    if critical {
        sequence(&[&id, &der(0x01, &[0xff]), &value])
    } else {
        sequence(&[&id, &value])
    }
}

fn ed25519_key() -> PrivatePkcs8KeyDer<'static> {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).expect("OS random source");
    // PKCS#8 v1 OneAsymmetricKey for Ed25519 (RFC 8410 §7).
    let mut pkcs8 = vec![
        0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04,
        0x20,
    ];
    pkcs8.extend_from_slice(&seed);
    PrivatePkcs8KeyDer::from(pkcs8)
}

struct Issuer {
    name: Vec<u8>,
    key: std::sync::Arc<dyn rustls::sign::SigningKey>,
}

fn signing_key(key: &PrivatePkcs8KeyDer<'_>) -> std::sync::Arc<dyn rustls::sign::SigningKey> {
    rustls::crypto::ring::sign::any_eddsa_type(key).expect("Ed25519 key")
}

fn certificate(
    serial: u8,
    issuer: &Issuer,
    subject: &[u8],
    subject_key: &dyn rustls::sign::SigningKey,
    extensions: &[Vec<u8>],
) -> CertificateDer<'static> {
    let algorithm = sequence(&[&oid(ED25519)]);
    let validity = sequence(&[&der(0x17, b"200101000000Z"), &der(0x17, b"491231235959Z")]);
    let public_key = subject_key.public_key().expect("Ed25519 SPKI");
    let extension_list: Vec<&[u8]> = extensions.iter().map(Vec::as_slice).collect();
    let tbs = sequence(&[
        &der(0xa0, &der(0x02, &[0x02])),
        &der(0x02, &[serial]),
        &algorithm,
        &issuer.name,
        &validity,
        subject,
        public_key.as_ref(),
        &der(0xa3, &sequence(&extension_list)),
    ]);
    let signature = issuer
        .key
        .choose_scheme(&[SignatureScheme::ED25519])
        .expect("Ed25519 signer")
        .sign(&tbs)
        .expect("signature");
    let mut bits = vec![0];
    bits.extend_from_slice(&signature);
    CertificateDer::from(sequence(&[&tbs, &algorithm, &der(0x03, &bits)]))
}

fn authority(common_name: &str) -> (CertificateDer<'static>, Issuer) {
    let key = ed25519_key();
    let signer = signing_key(&key);
    let issuer = Issuer {
        name: name(common_name),
        key: signer,
    };
    let basic_constraints = extension(&[0x55, 0x1d, 0x13], true, &sequence(&[&der(0x01, &[0xff])]));
    // keyCertSign | cRLSign
    let key_usage = extension(&[0x55, 0x1d, 0x0f], false, &der(0x03, &[0x01, 0x06]));
    let certificate = certificate(
        1,
        &issuer,
        &issuer.name.clone(),
        &*issuer.key,
        &[basic_constraints, key_usage],
    );
    (certificate, issuer)
}

/// A CA plus a `localhost`/127.0.0.1/::1 server leaf signed by it.
pub(crate) fn pki() -> TestPki {
    let (ca, issuer) = authority("Prisena FTPS test CA");
    let key = ed25519_key();
    let leaf_signer = signing_key(&key);
    let mut names = der(0x82, b"localhost");
    names.extend(der(0x87, &[127, 0, 0, 1]));
    let mut loopback = [0u8; 16];
    loopback[15] = 1;
    names.extend(der(0x87, &loopback));
    let leaf = certificate(
        2,
        &issuer,
        &name("localhost"),
        &*leaf_signer,
        &[
            // digitalSignature
            extension(&[0x55, 0x1d, 0x0f], false, &der(0x03, &[0x07, 0x80])),
            extension(&[0x55, 0x1d, 0x11], false, &der(0x30, &names)),
            // id-kp-serverAuth
            extension(
                &[0x55, 0x1d, 0x25],
                false,
                &sequence(&[&oid(&[0x2b, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01])]),
            ),
        ],
    );
    TestPki { ca, leaf, key }
}

/// A self-signed X.509 **v1** leaf (no version field and no extensions), as
/// `openssl x509 -req` without an extension file still produces. Its DER is
/// well formed; webpki only parses v3 certificates (WP11b review P2-1).
pub(crate) fn v1_leaf() -> TestPki {
    let key = ed25519_key();
    let signer = signing_key(&key);
    let algorithm = sequence(&[&oid(ED25519)]);
    let validity = sequence(&[&der(0x17, b"200101000000Z"), &der(0x17, b"491231235959Z")]);
    let public_key = signer.public_key().expect("Ed25519 SPKI");
    let subject = name("legacy.example.test");
    let tbs = sequence(&[
        &der(0x02, &[3]),
        &algorithm,
        &subject,
        &validity,
        &subject,
        public_key.as_ref(),
    ]);
    let signature = signer
        .choose_scheme(&[SignatureScheme::ED25519])
        .expect("Ed25519 signer")
        .sign(&tbs)
        .expect("signature");
    let mut bits = vec![0];
    bits.extend_from_slice(&signature);
    let leaf = CertificateDer::from(sequence(&[&tbs, &algorithm, &der(0x03, &bits)]));
    TestPki {
        ca: leaf.clone(),
        leaf,
        key,
    }
}

/// An unrelated CA that issued nothing the test server presents.
pub(crate) fn unrelated_ca() -> CertificateDer<'static> {
    authority("Unrelated test CA").0
}
