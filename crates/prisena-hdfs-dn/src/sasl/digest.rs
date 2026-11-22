//! The initial DIGEST-MD5 exchange used by stock Hadoop DataTransferProtocol.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use md5::{Digest, Md5};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::{Failure, LimitReason, Result};

use super::{Credentials, MAX_RECORD_BYTES, Protection};

const URI: &[u8] = b"hdfs/0";
const NONCE_COUNT: &[u8] = b"00000001";
const MAX_CHALLENGE_BYTES: usize = 2048;
const MAX_RESPONSE_BYTES: usize = 4096;
const MAX_DIRECTIVES: usize = 32;

pub(super) struct Response {
    pub bytes: Zeroizing<Vec<u8>>,
    pub protection: Protection,
    pub send_limit: usize,
    session_key: Zeroizing<[u8; 16]>,
    proof: [u8; 32],
}

impl Response {
    pub fn authenticate(self, final_payload: &[u8]) -> Result<Zeroizing<[u8; 16]>> {
        let fields = directives(final_payload)?;
        if fields.len() != 1
            || fields[0].0 != b"rspauth"
            || !bool::from(fields[0].1.as_slice().ct_eq(&self.proof))
        {
            return Err(Failure::AccessToken);
        }
        Ok(self.session_key)
    }
}

pub(super) fn respond(challenge: &[u8], credentials: &Credentials<'_>) -> Result<Response> {
    let (user, secret) = match credentials {
        Credentials::BlockToken(token) => {
            if token.identifier.is_empty()
                || token.password.is_empty()
                || token.identifier.len() > MAX_CHALLENGE_BYTES
                || token.password.len() > MAX_CHALLENGE_BYTES
            {
                return Err(Failure::AccessToken);
            }
            (
                Zeroizing::new(STANDARD.encode(token.identifier)),
                token.password,
            )
        }
        Credentials::EncryptionKey { key, .. } => {
            let nonce = Zeroizing::new(STANDARD.encode(key.nonce));
            let user = Zeroizing::new(format!(
                "{} {} {}",
                key.key_id,
                key.block_pool,
                nonce.as_str()
            ));
            (user, key.secret)
        }
    };
    let password = Zeroizing::new(STANDARD.encode(secret));
    let mut random = [0; 24];
    getrandom::fill(&mut random).map_err(|_| Failure::Io)?;
    respond_with(
        challenge,
        user.as_bytes(),
        password.as_bytes(),
        STANDARD.encode(random).as_bytes(),
    )
}

fn respond_with(challenge: &[u8], user: &[u8], password: &[u8], cnonce: &[u8]) -> Result<Response> {
    let fields = directives(challenge)?;
    if value(&fields, b"algorithm")? != Some(b"md5-sess") || value(&fields, b"stale")?.is_some() {
        return Err(Failure::Protocol);
    }
    let nonce = value(&fields, b"nonce")?
        .filter(|nonce| !nonce.is_empty())
        .ok_or(Failure::Protocol)?;
    let realm = fields.iter().find(|field| field.0 == b"realm");
    let realm_bytes = realm.map_or(b"".as_slice(), |field| field.1.as_slice());
    let utf8 = match value(&fields, b"charset")? {
        None => false,
        Some(b"utf-8") => true,
        _ => return Err(Failure::Protocol),
    };
    let qops = value(&fields, b"qop")?.unwrap_or(b"auth");
    let protection = [
        Protection::Privacy,
        Protection::Integrity,
        Protection::Authentication,
    ]
    .into_iter()
    .find(|qop| offers(qops, qop.directive()))
    .ok_or(Failure::UnsupportedDataProtection)?;
    let ciphers = value(&fields, b"cipher")?;
    if protection == Protection::Privacy && !ciphers.is_some_and(|ciphers| offers(ciphers, b"3des"))
    {
        return Err(Failure::UnsupportedDataProtection);
    }
    let send_limit = match value(&fields, b"maxbuf")? {
        None => MAX_RECORD_BYTES,
        Some(bytes) => std::str::from_utf8(bytes)
            .ok()
            .filter(|value| value.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|value| (1..=16_777_215).contains(value))
            .ok_or(Failure::Protocol)?
            .min(MAX_RECORD_BYTES),
    };
    let password_hash = Zeroizing::new(hash(&[user, b":", realm_bytes, b":", password]));
    let session_key = Zeroizing::new(hash(&[&*password_hash, b":", nonce, b":", cnonce]));
    let client_proof = proof(&session_key, nonce, cnonce, protection, b"AUTHENTICATE");
    let server_proof = proof(&session_key, nonce, cnonce, protection, b"");

    let qop = protection.directive();
    let nonce_and_qop = b",nc=00000001,qop=";
    let uri_and_response = b",digest-uri=\"hdfs/0\",response=";
    let charset = if utf8 {
        b",charset=utf-8".as_slice()
    } else {
        b""
    };
    let maxbuf = if protection != Protection::Authentication {
        b",maxbuf=65536".as_slice()
    } else {
        b""
    };
    let cipher = if protection == Protection::Privacy {
        b",cipher=3des".as_slice()
    } else {
        b""
    };
    let required = b"username=".len()
        + quoted_size(user)
        + realm.map_or(0, |_| b",realm=".len() + quoted_size(realm_bytes))
        + b",nonce=".len()
        + quoted_size(nonce)
        + b",cnonce=".len()
        + quoted_size(cnonce)
        + nonce_and_qop.len()
        + qop.len()
        + uri_and_response.len()
        + client_proof.len()
        + charset.len()
        + maxbuf.len()
        + cipher.len();
    if required > MAX_RESPONSE_BYTES {
        return Err(Failure::Limit(LimitReason::ProtocolInput));
    }
    let mut bytes = Zeroizing::new(Vec::new());
    bytes
        .try_reserve_exact(required)
        .map_err(|_| Failure::Allocation)?;
    bytes.extend_from_slice(b"username=");
    quote(&mut bytes, user);
    if realm.is_some() {
        bytes.extend_from_slice(b",realm=");
        quote(&mut bytes, realm_bytes);
    }
    bytes.extend_from_slice(b",nonce=");
    quote(&mut bytes, nonce);
    bytes.extend_from_slice(b",cnonce=");
    quote(&mut bytes, cnonce);
    bytes.extend_from_slice(nonce_and_qop);
    bytes.extend_from_slice(qop);
    bytes.extend_from_slice(uri_and_response);
    bytes.extend_from_slice(&client_proof);
    bytes.extend_from_slice(charset);
    bytes.extend_from_slice(maxbuf);
    bytes.extend_from_slice(cipher);
    debug_assert_eq!(bytes.len(), required);
    Ok(Response {
        bytes,
        protection,
        send_limit,
        session_key,
        proof: server_proof,
    })
}

fn offers(list: &[u8], wanted: &[u8]) -> bool {
    list.split(|&byte| byte == b',')
        .any(|part| part.trim_ascii() == wanted)
}

fn quote(buffer: &mut Vec<u8>, bytes: &[u8]) {
    buffer.push(b'"');
    for &byte in bytes {
        if needs_escape(byte) {
            buffer.push(b'\\');
        }
        buffer.push(byte);
    }
    buffer.push(b'"');
}

fn quoted_size(bytes: &[u8]) -> usize {
    2 + bytes.len() + bytes.iter().filter(|&&byte| needs_escape(byte)).count()
}

fn needs_escape(byte: u8) -> bool {
    matches!(byte, b'"' | b'\\')
}

pub(super) fn hash(parts: &[&[u8]]) -> [u8; 16] {
    let mut digest = Md5::new();
    for part in parts {
        digest.update(part);
    }
    digest.finalize().into()
}

fn proof(
    session_key: &[u8; 16],
    nonce: &[u8],
    cnonce: &[u8],
    protection: Protection,
    method: &[u8],
) -> [u8; 32] {
    let tail = if protection == Protection::Authentication {
        b"".as_slice()
    } else {
        b":00000000000000000000000000000000"
    };
    let a2 = hash(&[method, b":", URI, tail]);
    let a1 = Zeroizing::new(hex(session_key));
    hex(&hash(&[
        a1.as_ref(),
        b":",
        nonce,
        b":",
        NONCE_COUNT,
        b":",
        cnonce,
        b":",
        protection.directive(),
        b":",
        &hex(&a2),
    ]))
}

fn hex(bytes: &[u8; 16]) -> [u8; 32] {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = [0; 32];
    for (out, &byte) in encoded.as_chunks_mut::<2>().0.iter_mut().zip(bytes) {
        *out = [HEX[(byte >> 4) as usize], HEX[(byte & 15) as usize]];
    }
    encoded
}

type Directive<'a> = (&'a [u8], Vec<u8>);

fn value<'a>(fields: &'a [Directive<'_>], key: &[u8]) -> Result<Option<&'a [u8]>> {
    let mut values = fields.iter().filter(|field| field.0 == key);
    let value = values.next().map(|field| field.1.as_slice());
    if values.next().is_some() {
        return Err(Failure::Protocol);
    }
    Ok(value)
}

fn token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_\x60|~".contains(&byte)
}

fn directives(mut input: &[u8]) -> Result<Vec<Directive<'_>>> {
    if input.is_empty() {
        return Err(Failure::Protocol);
    }
    if input.len() > MAX_CHALLENGE_BYTES {
        return Err(Failure::Limit(LimitReason::ProtocolInput));
    }
    let mut result = Vec::new();
    loop {
        input = input.trim_ascii_start();
        let key_len = input.iter().take_while(|&&byte| token_byte(byte)).count();
        let (key, rest) = input.split_at(key_len);
        let rest = rest.trim_ascii_start();
        if key.is_empty() || rest.first() != Some(&b'=') || result.len() == MAX_DIRECTIVES {
            return Err(Failure::Protocol);
        }
        input = rest[1..].trim_ascii_start();
        let bytes = if let Some(quoted) = input.strip_prefix(b"\"") {
            let (value, remaining) = quoted_value(quoted)?;
            input = remaining;
            value
        } else {
            let value_len = input.iter().take_while(|&&byte| token_byte(byte)).count();
            let (value, remaining) = input.split_at(value_len);
            if value.is_empty() {
                return Err(Failure::Protocol);
            }
            input = remaining;
            value.to_vec()
        };
        result.push((key, bytes));
        input = input.trim_ascii_start();
        if input.is_empty() {
            return Ok(result);
        }
        input = input.strip_prefix(b",").ok_or(Failure::Protocol)?;
    }
}

fn quoted_value(mut input: &[u8]) -> Result<(Vec<u8>, &[u8])> {
    let mut value = Vec::new();
    while let Some((&first, rest)) = input.split_first() {
        input = rest;
        let byte = match first {
            b'"' => return Ok((value, input)),
            b'\\' => {
                let (&escaped, rest) = input.split_first().ok_or(Failure::Protocol)?;
                input = rest;
                escaped
            }
            byte => byte,
        };
        if byte.is_ascii_control() {
            return Err(Failure::Protocol);
        }
        value.push(byte);
    }
    Err(Failure::Protocol)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_proofs_bind_both_nonces_and_selected_protection() {
        let proofs = [
            (
                br#"realm="0",nonce="server-nonce",qop="auth",algorithm=md5-sess"#.as_slice(),
                Protection::Authentication,
                b"ac55236de8ac429f59c4572c6e0e6391",
                b"rspauth=752487f0704b0c7a0c0bcbccf486be42",
            ),
            (
                br#"realm="0",nonce="server-nonce",qop="auth,auth-int",algorithm=md5-sess"#,
                Protection::Integrity,
                b"23584ec5ba4d7066715f671b8ceb66bc",
                b"rspauth=d84d5a29e9a815f469c0c94b12cb28e8",
            ),
            (
                br#"realm="0",nonce="server-nonce",qop="auth,auth-int,auth-conf",cipher="3des",algorithm=md5-sess"#,
                Protection::Privacy,
                b"7538bba28a6fa2871bc79f0479bbaebc",
                b"rspauth=3fd8e8798a0859f1a36ed0eec324a06c",
            ),
        ];
        for (challenge, protection, client, server) in proofs {
            let response =
                respond_with(challenge, b"dG9rZW4=", b"dGVzdC1vbmx5", b"client-nonce").unwrap();
            assert_eq!(response.protection, protection);
            let response_fields = directives(&response.bytes).unwrap();
            assert_eq!(
                value(&response_fields, b"response").unwrap(),
                Some(client.as_slice())
            );
            response.authenticate(server).unwrap();
            let wrong =
                respond_with(challenge, b"dG9rZW4=", b"different", b"client-nonce").unwrap();
            assert!(matches!(
                wrong.authenticate(server),
                Err(Failure::AccessToken)
            ));
        }
    }

    #[test]
    fn an_unsupported_privacy_cipher_never_causes_a_lower_response() {
        let challenge =
            br#"nonce="nonce",qop="auth-int,auth-conf",cipher="rc4",algorithm=md5-sess"#;
        assert!(matches!(
            respond_with(challenge, b"user", b"password", b"cnonce"),
            Err(Failure::UnsupportedDataProtection)
        ));
        for malformed in [
            br#"nonce="a",nonce="b",algorithm=md5-sess"#.as_slice(),
            br#"nonce="a",algorithm=md5-sess,qop="auth",qop="auth-int""#,
            br#"nonce="extra characters"unexpected,algorithm=md5-sess"#,
            br#"nonce="unterminated"#,
        ] {
            assert!(matches!(
                respond_with(malformed, b"user", b"password", b"cnonce"),
                Err(Failure::Protocol)
            ));
        }
        let oversized = vec![b'a'; MAX_CHALLENGE_BYTES + 1];
        assert!(matches!(
            respond_with(&oversized, b"user", b"password", b"cnonce"),
            Err(Failure::Limit(LimitReason::ProtocolInput))
        ));
    }
}
