//! Non-secret FTPS Connection, Mounted Root and certificate-trust settings
//! (WP11b; owner D7 on map #912).
//!
//! Deserialization is not credential acquisition, trust or a Check. The
//! bounds are the WP11a Driver's own local admission, so a stored value is
//! always one the Driver accepts: the host must be a TLS server name rustls
//! accepts, the user and the absolute server path can never carry CR, LF or
//! NUL into a control line. FTPS is TLS only (ADR-0236): there is no
//! plaintext mode and no anonymous profile, so the anonymous login names are
//! refused. The password never appears in these types; it is entered only
//! through the native sheet into the vault (`ftps_credential`). A certificate
//! trust record pins one endpoint's exact end-entity certificate; it is
//! local-only settings state and never part of a portable document.

use crate::sftp_settings::{
    MAX_TRUST_EPOCH, valid_sftp_display_name, valid_sftp_host, valid_sftp_username,
};
use schemars::{JsonSchema, r#gen::SchemaGenerator, schema::Schema};
use serde::{Deserialize, Deserializer, Serialize};

#[cfg(feature = "ftps")]
use prisena_storage_access::ftps::CertificateFacts;

pub(crate) const MAX_NAME_TEXT_BYTES: usize = 512;
pub(crate) const MAX_ALTERNATIVE_NAMES: usize = 16;
pub(crate) const MAX_ALTERNATIVE_NAME_BYTES: usize = 300;
pub(crate) const TRUNCATED: &str = "... (truncated)";

/// What a certificate says about itself, for people to compare. Every field
/// is optional: absent means not present or not readable, never empty.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[cfg(all(test, not(feature = "ftps")))]
pub(crate) struct CertificateFacts {
    /// Rendered in DER order (`CN=ftp.example.test, O=Example`), escaped.
    pub subject: Option<String>,
    pub issuer: Option<String>,
    /// `DNS:…`, `IP:…`, `email:…` or `URI:…`, at most [`MAX_ALTERNATIVE_NAMES`].
    pub alternative_names: Vec<String>,
    /// Names not shown: beyond the first [`MAX_ALTERNATIVE_NAMES`], of another
    /// form (directory names, other names) or unreadable.
    pub unshown_alternative_names: u32,
    /// `YYYY-MM-DDTHH:MM:SSZ` (UTC), as the certificate states it.
    pub not_before: Option<String>,
    pub not_after: Option<String>,
}

pub(crate) fn is_safe_certificate_text(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.first().is_none_or(|byte| *byte == b' ')
        || bytes.last() == Some(&b' ')
        || text.contains("  ")
    {
        return false;
    }
    let mut index = 0;
    while index < bytes.len() {
        index += match bytes[index] {
            b'\\' => match escape_length(&bytes[index..]) {
                Some(length) => length,
                None => return false,
            },
            0x20..=0x7e => 1,
            _ => return false,
        };
    }
    true
}

/// The length of the escape at the start of `rest`: `\\`, an RFC 4514
/// special, or `\u{…}` with one to six hexadecimal digits.
fn escape_length(rest: &[u8]) -> Option<usize> {
    match rest {
        [b'\\', b'u', b'{', tail @ ..] => {
            let close = tail.iter().position(|byte| *byte == b'}')?;
            ((1..=6).contains(&close) && tail[..close].iter().all(u8::is_ascii_hexdigit))
                .then_some(close + 4)
        }
        [
            b'\\',
            b'\\' | b',' | b'+' | b'"' | b'<' | b'>' | b';' | b'#',
            ..,
        ] => Some(2),
        _ => None,
    }
}

/// The Driver's prototype locator bound (`FtpProtocolLimits::locator_bytes`).
pub const MAX_FTPS_PATH_BYTES: usize = 4096;
/// The proposed Browser locator depth (`BrowserPolicy` locators).
pub const MAX_FTPS_PATH_DEPTH: usize = 256;
/// RFC 4217 explicit FTPS (`AUTH TLS` on the control port).
pub const FTPS_EXPLICIT_DEFAULT_PORT: u16 = 21;
/// The implicit FTPS convention (TLS from the first byte).
pub const FTPS_IMPLICIT_DEFAULT_PORT: u16 = 990;
/// A rendered certificate name: the Driver's bound plus its truncation mark.
pub const MAX_CERTIFICATE_NAME_BYTES: usize = MAX_NAME_TEXT_BYTES + TRUNCATED.len();
/// One rendered alternative name, with its truncation mark.
pub const MAX_CERTIFICATE_ALTERNATIVE_NAME_BYTES: usize =
    MAX_ALTERNATIVE_NAME_BYTES + TRUNCATED.len();
/// `XX:` × 31 + `XX`: the uppercase colon-separated SHA-256 fingerprint.
const FINGERPRINT_TEXT_BYTES: usize = 95;

/// How the TLS session starts. Both protect credentials from the first byte
/// that carries them; neither falls back to plaintext.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum FtpsModeV1 {
    /// `AUTH TLS` on a plain control connection (RFC 4217), usually port 21.
    Explicit,
    /// TLS from the first byte, usually port 990.
    Implicit,
}

impl FtpsModeV1 {
    pub fn default_port(self) -> u16 {
        match self {
            Self::Explicit => FTPS_EXPLICIT_DEFAULT_PORT,
            Self::Implicit => FTPS_IMPLICIT_DEFAULT_PORT,
        }
    }
}

/// A refused FTPS settings value. It names the field, never the value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FtpsSettingsError {
    Host,
    Port,
    Username,
    Path,
    Certificate,
}

impl std::fmt::Display for FtpsSettingsError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Host => "invalid FTPS host",
            Self::Port => "invalid FTPS port",
            Self::Username => "invalid FTPS user",
            Self::Path => "invalid FTPS absolute path",
            Self::Certificate => "invalid FTPS certificate trust record",
        })
    }
}

/// The SFTP host rule (a DNS name of letters, digits, `.`, `-`, `_`, or an
/// IP literal without brackets or zone) that is also a TLS server name
/// rustls accepts: the certificate is checked against this exact name only
/// under a CA trust mode, but the Driver builds its endpoint from it either
/// way, so an unusable label (`a..b`, a leading `-`, an all-numeric last
/// label that is no IPv4 address) is refused here rather than at connect.
pub fn valid_ftps_host(host: &str) -> bool {
    valid_sftp_host(host) && rustls_pki_types::ServerName::try_from(host).is_ok()
}

/// The login names RFC 1635 reserves for anonymous FTP. D7 provides no
/// anonymous profile, so they are not configurable as a user.
fn anonymous_login(username: &str) -> bool {
    username.eq_ignore_ascii_case("anonymous") || username.eq_ignore_ascii_case("ftp")
}

/// An FTP user name: the SFTP rule (1–128 ASCII letters, digits, `.`, `_`,
/// `-`, `@`, `\`, not starting with `-`), which never puts CR, LF or NUL on a
/// control line or a layout character in a native sheet, minus the anonymous
/// login names.
pub fn valid_ftps_username(username: &str) -> bool {
    valid_sftp_username(username) && !anonymous_login(username)
}

/// An FTPS Connection's name is shown in native sheets beside native facts:
/// the WP10b rule (no control, format or separator character) applies.
pub fn valid_ftps_display_name(name: &str) -> bool {
    valid_sftp_display_name(name)
}

/// An absolute server path as the Driver's locator admission accepts it:
/// `/`, or `/` and non-empty components other than `.` and `..`, without a
/// trailing `/`, and without NUL, CR or LF, which no FTP control line can
/// carry. The literal path is never normalized or decoded.
pub fn valid_ftps_absolute_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.first() == Some(&b'/')
        && bytes.len() <= MAX_FTPS_PATH_BYTES
        && !bytes.iter().any(|byte| matches!(byte, 0 | b'\r' | b'\n'))
        && (bytes == b"/"
            || (bytes[1..]
                .split(|byte| *byte == b'/')
                .all(|component| !matches!(component, b"" | b"." | b".."))
                && bytes[1..].split(|byte| *byte == b'/').count() <= MAX_FTPS_PATH_DEPTH))
}

/// Always a validated, immutable non-secret FTPS endpoint, mode and user.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FtpsConnectionSettingsV1 {
    schema_version: u32,
    host: String,
    port: u16,
    mode: FtpsModeV1,
    username: String,
}

impl FtpsConnectionSettingsV1 {
    pub fn new(
        host: &str,
        port: u16,
        mode: FtpsModeV1,
        username: &str,
    ) -> Result<Self, FtpsSettingsError> {
        if !valid_ftps_host(host) {
            return Err(FtpsSettingsError::Host);
        }
        if port == 0 {
            return Err(FtpsSettingsError::Port);
        }
        if !valid_ftps_username(username) {
            return Err(FtpsSettingsError::Username);
        }
        Ok(Self {
            schema_version: 1,
            host: host.to_owned(),
            port,
            mode,
            username: username.to_owned(),
        })
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn mode(&self) -> FtpsModeV1 {
        self.mode
    }

    pub fn username(&self) -> &str {
        &self.username
    }

    /// The endpoint a certificate pin belongs to; another host or port is
    /// untrusted. The mode is not part of it: the pin names a certificate,
    /// and the server must still prove it holds that certificate's key.
    pub fn same_endpoint(&self, host: &str, port: u16) -> bool {
        self.host == host && self.port == port
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ConnectionDto {
    #[schemars(range(min = 1, max = 1))]
    schema_version: u32,
    #[schemars(length(min = 1, max = 253), regex(pattern = r"^[A-Za-z0-9._:-]+$"))]
    host: String,
    #[schemars(range(min = 1, max = 65535))]
    port: u16,
    mode: FtpsModeV1,
    #[schemars(
        length(min = 1, max = 128),
        regex(pattern = r"^[A-Za-z0-9._@\\][A-Za-z0-9._@\\-]*$")
    )]
    username: String,
}

impl<'de> Deserialize<'de> for FtpsConnectionSettingsV1 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = ConnectionDto::deserialize(deserializer)?;
        if raw.schema_version != 1 {
            return Err(serde::de::Error::custom("unsupported FTPS configuration"));
        }
        Self::new(&raw.host, raw.port, raw.mode, &raw.username).map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for FtpsConnectionSettingsV1 {
    fn schema_name() -> String {
        "FtpsConnectionSettingsV1".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        ConnectionDto::json_schema(generator)
    }
}

/// Always a validated literal absolute server path. It grants no access and
/// is no containment claim: FTP resolves string paths on the server, and a
/// later replacement of an intermediate directory cannot be ruled out.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FtpsMountedRootSettingsV1 {
    absolute_path: String,
}

impl FtpsMountedRootSettingsV1 {
    pub fn new(absolute_path: &str) -> Result<Self, FtpsSettingsError> {
        if valid_ftps_absolute_path(absolute_path) {
            Ok(Self {
                absolute_path: absolute_path.to_owned(),
            })
        } else {
            Err(FtpsSettingsError::Path)
        }
    }

    pub fn absolute_path(&self) -> &str {
        &self.absolute_path
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RootDto {
    #[schemars(length(min = 1, max = 4096))]
    absolute_path: String,
}

impl<'de> Deserialize<'de> for FtpsMountedRootSettingsV1 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RootDto::deserialize(deserializer)?;
        Self::new(&raw.absolute_path).map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for FtpsMountedRootSettingsV1 {
    fn schema_name() -> String {
        "FtpsMountedRootSettingsV1".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        RootDto::json_schema(generator)
    }
}

/// The SHA-256 of a certificate's DER as administrators compare it:
/// uppercase hex pairs joined by `:` (`openssl x509 -fingerprint -sha256`).
pub fn certificate_fingerprint(sha256: [u8; 32]) -> String {
    sha256
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// The digest of a canonical fingerprint; any other spelling is refused, so
/// a stored pin is exactly one digest.
pub fn parse_certificate_fingerprint(text: &str) -> Option<[u8; 32]> {
    if text.len() != FINGERPRINT_TEXT_BYTES {
        return None;
    }
    let mut sha256 = [0u8; 32];
    for (index, pair) in text.split(':').enumerate() {
        let slot = sha256.get_mut(index)?;
        if pair.len() != 2
            || !pair
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'A'..=b'F'))
        {
            return None;
        }
        *slot = u8::from_str_radix(pair, 16).ok()?;
    }
    (certificate_fingerprint(sha256) == text).then_some(sha256)
}

/// Certificate text is server-chosen: the record admits only the one safe
/// form the Driver's reader produces (printable ASCII, single interior
/// spaces, RFC 4514 and `\u{…}` escapes; WP11b review P1-2), so the trust
/// panel and the native sheet show exactly what was confirmed.
fn valid_certificate_text(text: &str, limit: usize) -> bool {
    text.len() <= limit && is_safe_certificate_text(text)
}

fn valid_certificate_time(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 20
        && bytes.iter().enumerate().all(|(index, byte)| match index {
            4 | 7 => *byte == b'-',
            10 => *byte == b'T',
            13 | 16 => *byte == b':',
            19 => *byte == b'Z',
            _ => byte.is_ascii_digit(),
        })
}

/// What one certificate says about itself, as the Driver read it from the
/// DER (bounded and escaped). Display facts only: trust is the fingerprint.
/// Everything is optional, because a server chooses its certificate.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FtpsCertificateFactsV1 {
    #[serde(skip_serializing_if = "Option::is_none")]
    subject: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    issuer: Option<String>,
    subject_alternative_names: Vec<String>,
    unshown_alternative_names: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    not_before: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    not_after: Option<String>,
}

impl FtpsCertificateFactsV1 {
    /// The Driver's facts as settings state. A field this record could not
    /// hold is dropped, never shortened again.
    #[cfg(any(test, feature = "ftps"))]
    pub(crate) fn from_observed(facts: &CertificateFacts) -> Self {
        let name = |text: &Option<String>| {
            text.clone()
                .filter(|text| valid_certificate_text(text, MAX_CERTIFICATE_NAME_BYTES))
        };
        let time = |text: &Option<String>| text.clone().filter(|text| valid_certificate_time(text));
        let mut unshown = facts.unshown_alternative_names;
        let mut names = Vec::new();
        for alternative in &facts.alternative_names {
            if names.len() < MAX_ALTERNATIVE_NAMES
                && valid_certificate_text(alternative, MAX_CERTIFICATE_ALTERNATIVE_NAME_BYTES)
            {
                names.push(alternative.clone());
            } else {
                unshown = unshown.saturating_add(1);
            }
        }
        Self {
            subject: name(&facts.subject),
            issuer: name(&facts.issuer),
            subject_alternative_names: names,
            unshown_alternative_names: unshown,
            not_before: time(&facts.not_before),
            not_after: time(&facts.not_after),
        }
    }

    pub fn subject(&self) -> Option<&str> {
        self.subject.as_deref()
    }

    pub fn issuer(&self) -> Option<&str> {
        self.issuer.as_deref()
    }

    pub fn subject_alternative_names(&self) -> &[String] {
        &self.subject_alternative_names
    }

    pub fn unshown_alternative_names(&self) -> u32 {
        self.unshown_alternative_names
    }

    pub fn not_before(&self) -> Option<&str> {
        self.not_before.as_deref()
    }

    pub fn not_after(&self) -> Option<&str> {
        self.not_after.as_deref()
    }

    fn is_valid(&self) -> bool {
        let name = |text: &Option<String>| {
            text.as_deref()
                .is_none_or(|text| valid_certificate_text(text, MAX_CERTIFICATE_NAME_BYTES))
        };
        let time = |text: &Option<String>| text.as_deref().is_none_or(valid_certificate_time);
        name(&self.subject)
            && name(&self.issuer)
            && self.subject_alternative_names.len() <= MAX_ALTERNATIVE_NAMES
            && self.subject_alternative_names.iter().all(|alternative| {
                valid_certificate_text(alternative, MAX_CERTIFICATE_ALTERNATIVE_NAME_BYTES)
            })
            && time(&self.not_before)
            && time(&self.not_after)
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FactsDto {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 527), regex(pattern = r"^[!-~]+(?: [!-~]+)*$"))]
    subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 527), regex(pattern = r"^[!-~]+(?: [!-~]+)*$"))]
    issuer: Option<String>,
    #[schemars(
        length(max = 16),
        inner(length(min = 1, max = 315), regex(pattern = r"^[!-~]+(?: [!-~]+)*$"))
    )]
    subject_alternative_names: Vec<String>,
    unshown_alternative_names: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex(pattern = r"^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$"))]
    not_before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex(pattern = r"^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$"))]
    not_after: Option<String>,
}

impl<'de> Deserialize<'de> for FtpsCertificateFactsV1 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = FactsDto::deserialize(deserializer)?;
        let facts = Self {
            subject: raw.subject,
            issuer: raw.issuer,
            subject_alternative_names: raw.subject_alternative_names,
            unshown_alternative_names: raw.unshown_alternative_names,
            not_before: raw.not_before,
            not_after: raw.not_after,
        };
        if facts.is_valid() {
            Ok(facts)
        } else {
            Err(serde::de::Error::custom(FtpsSettingsError::Certificate))
        }
    }
}

impl JsonSchema for FtpsCertificateFactsV1 {
    fn schema_name() -> String {
        "FtpsCertificateFactsV1".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        FactsDto::json_schema(generator)
    }
}

/// One confirmed end-entity certificate for one endpoint (D7). Created only
/// by native confirmation of a native observation; its epoch is the
/// Binding's trust epoch, so confirming or replacing a certificate rebinds
/// every Browser Root. Public facts only: a certificate is not a secret.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FtpsCertificateTrustV1 {
    host: String,
    port: u16,
    /// SHA-256 of the exact DER, uppercase hex pairs joined by `:`.
    fingerprint: String,
    /// What the confirmed certificate said about itself, for comparison when
    /// it changes. Never consulted for trust.
    facts: FtpsCertificateFactsV1,
    trust_epoch: u64,
    confirmed_at_unix_ms: u64,
}

impl FtpsCertificateTrustV1 {
    pub fn new(
        host: &str,
        port: u16,
        sha256: [u8; 32],
        facts: FtpsCertificateFactsV1,
        trust_epoch: u64,
        confirmed_at_unix_ms: u64,
    ) -> Result<Self, FtpsSettingsError> {
        let record = Self {
            host: host.to_owned(),
            port,
            fingerprint: certificate_fingerprint(sha256),
            facts,
            trust_epoch,
            confirmed_at_unix_ms,
        };
        record
            .is_valid()
            .then_some(record)
            .ok_or(FtpsSettingsError::Certificate)
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    pub fn facts(&self) -> &FtpsCertificateFactsV1 {
        &self.facts
    }

    pub fn trust_epoch(&self) -> u64 {
        self.trust_epoch
    }

    pub fn confirmed_at_unix_ms(&self) -> u64 {
        self.confirmed_at_unix_ms
    }

    /// The canonical SHA-256 digest; None only for an invalid record.
    pub fn sha256(&self) -> Option<[u8; 32]> {
        parse_certificate_fingerprint(&self.fingerprint)
    }

    fn is_valid(&self) -> bool {
        valid_ftps_host(&self.host)
            && self.port != 0
            && self.sha256().is_some()
            && self.facts.is_valid()
            && (1..=MAX_TRUST_EPOCH).contains(&self.trust_epoch)
            && self.confirmed_at_unix_ms <= MAX_TRUST_EPOCH
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TrustDto {
    #[schemars(length(min = 1, max = 253))]
    host: String,
    #[schemars(range(min = 1, max = 65535))]
    port: u16,
    #[schemars(regex(pattern = r"^([0-9A-F]{2}:){31}[0-9A-F]{2}$"))]
    fingerprint: String,
    facts: FtpsCertificateFactsV1,
    #[schemars(range(min = 1, max = 9007199254740991u64))]
    trust_epoch: u64,
    #[schemars(range(min = 0, max = 9007199254740991u64))]
    confirmed_at_unix_ms: u64,
}

impl<'de> Deserialize<'de> for FtpsCertificateTrustV1 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = TrustDto::deserialize(deserializer)?;
        let record = Self {
            host: raw.host,
            port: raw.port,
            fingerprint: raw.fingerprint,
            facts: raw.facts,
            trust_epoch: raw.trust_epoch,
            confirmed_at_unix_ms: raw.confirmed_at_unix_ms,
        };
        if record.is_valid() {
            Ok(record)
        } else {
            Err(serde::de::Error::custom(FtpsSettingsError::Certificate))
        }
    }
}

impl JsonSchema for FtpsCertificateTrustV1 {
    fn schema_name() -> String {
        "FtpsCertificateTrustV1".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        TrustDto::json_schema(generator)
    }
}

/// Certificate facts as the Driver reads a typical server leaf (tests).
#[cfg(test)]
pub(crate) fn sample_certificate_facts(host: &str) -> FtpsCertificateFactsV1 {
    FtpsCertificateFactsV1::from_observed(&CertificateFacts {
        subject: Some(format!("CN={host}")),
        issuer: Some("CN=Example CA".into()),
        alternative_names: vec![format!("DNS:{host}")],
        unshown_alternative_names: 0,
        not_before: Some("2026-01-01T00:00:00Z".into()),
        not_after: Some("2027-01-01T00:00:00Z".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn connection() -> serde_json::Value {
        json!({"schemaVersion":1,"host":"ftp.example.com","port":21,"mode":"explicit","username":"browse"})
    }

    fn sample_facts() -> FtpsCertificateFactsV1 {
        sample_certificate_facts("ftp.example.com")
    }

    #[test]
    fn connection_settings_round_trip_and_keep_the_literal_endpoint_and_mode() {
        let settings: FtpsConnectionSettingsV1 = serde_json::from_value(connection()).unwrap();
        assert_eq!(settings.host(), "ftp.example.com");
        assert_eq!(settings.port(), 21);
        assert_eq!(settings.mode(), FtpsModeV1::Explicit);
        assert_eq!(settings.username(), "browse");
        assert_eq!(serde_json::to_value(&settings).unwrap(), connection());
        let implicit: FtpsConnectionSettingsV1 = serde_json::from_value(
            json!({"schemaVersion":1,"host":"fd00::1","port":990,"mode":"implicit","username":"DOMAIN\\user"}),
        )
        .unwrap();
        assert!(implicit.same_endpoint("fd00::1", 990));
        assert!(!implicit.same_endpoint("fd00::1", 21));
        assert_eq!(FtpsModeV1::Explicit.default_port(), 21);
        assert_eq!(FtpsModeV1::Implicit.default_port(), 990);
    }

    #[test]
    fn connection_settings_refuse_plaintext_anonymous_or_unbounded_values() {
        let refused = |field: &str, value: serde_json::Value| {
            let mut document = connection();
            document[field] = value;
            serde_json::from_value::<FtpsConnectionSettingsV1>(document).is_err()
        };
        for host in [
            "",
            "user@host",
            "host name",
            "ftp://host",
            "host/path",
            "[fd00::1]",
            "ftp.example.com:21",
            "fd00::1%en0",
            "a..b",
            "-lead.example.com",
            "trail-.example.com",
            "10.0.0.256",
        ] {
            assert!(refused("host", json!(host)), "{host}");
        }
        assert!(!refused("host", json!("192.0.2.10")));
        assert!(!refused("host", json!("files_1.example.test")));
        assert!(refused("port", json!(0)));
        assert!(refused("port", json!(65536)));
        for mode in ["plain", "ftp", "auto", "ssl"] {
            assert!(refused("mode", json!(mode)), "{mode}");
        }
        for user in [
            "",
            "anonymous",
            "Anonymous",
            "FTP",
            "ftp",
            "a\r\nPASS x",
            "a\0b",
            "用户",
            "-x",
            "a b",
            "a\u{2028}b",
            "a\u{202E}b",
        ] {
            assert!(refused("username", json!(user)), "{user:?}");
        }
        assert!(!refused("username", json!("ftpuser")));
        assert!(!refused("username", json!("user@example.com")));
        assert!(refused(
            "username",
            json!("u".repeat(crate::sftp_settings::MAX_SFTP_USERNAME_BYTES + 1))
        ));
        assert!(refused("schemaVersion", json!(2)));
        let mut unknown = connection();
        unknown["anonymous"] = json!(true);
        assert!(serde_json::from_value::<FtpsConnectionSettingsV1>(unknown).is_err());
        let mut secret = connection();
        secret["password"] = json!("must-not-enter-settings");
        assert!(serde_json::from_value::<FtpsConnectionSettingsV1>(secret).is_err());
    }

    #[test]
    fn mounted_root_paths_are_absolute_literal_and_carry_no_control_line_break() {
        for path in [
            "/",
            "/data",
            "/data/%2e%2e/raw",
            "/用户/表",
            "/a/.hidden",
            "/tab\there",
        ] {
            let root: FtpsMountedRootSettingsV1 =
                serde_json::from_value(json!({"absolutePath": path})).unwrap();
            assert_eq!(root.absolute_path(), path);
        }
        for path in [
            "",
            "data",
            "~/data",
            "/data/",
            "//data",
            "/data/../etc",
            "/data/./x",
            "/a\0b",
            "/a\rb",
            "/a\nSTOR x",
        ] {
            assert!(
                serde_json::from_value::<FtpsMountedRootSettingsV1>(json!({"absolutePath": path}))
                    .is_err(),
                "{path:?}"
            );
        }
        let deep = format!("/{}", vec!["d"; MAX_FTPS_PATH_DEPTH + 1].join("/"));
        assert!(FtpsMountedRootSettingsV1::new(&deep).is_err());
        let deepest = format!("/{}", vec!["d"; MAX_FTPS_PATH_DEPTH].join("/"));
        assert!(FtpsMountedRootSettingsV1::new(&deepest).is_ok());
        assert!(FtpsMountedRootSettingsV1::new(&format!("/{}", "a".repeat(4095))).is_ok());
        assert!(FtpsMountedRootSettingsV1::new(&format!("/{}", "a".repeat(4096))).is_err());
    }

    #[test]
    fn fingerprints_are_one_canonical_spelling_of_one_digest() {
        let text = certificate_fingerprint([0xab; 32]);
        assert_eq!(text.len(), FINGERPRINT_TEXT_BYTES);
        assert!(text.starts_with("AB:AB:"));
        assert_eq!(parse_certificate_fingerprint(&text), Some([0xab; 32]));
        assert_eq!(parse_certificate_fingerprint(&text.to_lowercase()), None);
        assert_eq!(parse_certificate_fingerprint(&text.replace(':', "")), None);
        assert_eq!(parse_certificate_fingerprint(&format!("{text}:AB")), None);
        assert_eq!(parse_certificate_fingerprint("SHA256:AAAA"), None);
    }

    #[test]
    fn certificate_trust_records_hold_one_pin_and_bounded_escaped_facts() {
        let record =
            FtpsCertificateTrustV1::new("ftp.example.com", 21, [7; 32], sample_facts(), 1, 0)
                .unwrap();
        assert_eq!(record.sha256(), Some([7; 32]));
        assert_eq!(record.facts().subject(), Some("CN=ftp.example.com"));
        let value = serde_json::to_value(&record).unwrap();
        assert_eq!(
            serde_json::from_value::<FtpsCertificateTrustV1>(value.clone()).unwrap(),
            record
        );
        let refused = |path: &[&str], replacement: serde_json::Value| {
            let mut document = value.clone();
            let mut slot = &mut document;
            for key in &path[..path.len() - 1] {
                slot = &mut slot[*key];
            }
            slot[path[path.len() - 1]] = replacement;
            serde_json::from_value::<FtpsCertificateTrustV1>(document).is_err()
        };
        assert!(refused(&["trustEpoch"], json!(0)));
        assert!(refused(&["trustEpoch"], json!(MAX_TRUST_EPOCH + 1)));
        assert!(refused(&["fingerprint"], json!("SHA256:AAAA")));
        assert!(refused(
            &["fingerprint"],
            json!(certificate_fingerprint([0xab; 32]).to_lowercase())
        ));
        assert!(refused(&["host"], json!("bad host")));
        assert!(refused(&["port"], json!(0)));
        assert!(refused(
            &["facts", "subject"],
            json!("CN=a\u{2028}Fingerprint 00")
        ));
        assert!(refused(&["facts", "subject"], json!("")));
        // Only the reader's escaped form (WP11b review P1-2): no raw
        // non-ASCII, other spaces, runs of spaces or stray backslashes.
        for subject in [
            "CN=a  b",
            "CN=a\u{00A0}b",
            "CN=é",
            "CN=a\\",
            " CN=a",
            "CN=a ",
        ] {
            assert!(
                refused(&["facts", "subject"], json!(subject)),
                "{subject:?}"
            );
        }
        assert!(refused(
            &["facts", "subjectAlternativeNames"],
            json!(["DNS:a\u{2028}b"])
        ));
        assert!(!refused(
            &["facts", "subject"],
            json!("CN=a\\, O=b\\u{00E9}")
        ));
        assert!(refused(
            &["facts", "issuer"],
            json!("x".repeat(MAX_CERTIFICATE_NAME_BYTES + 1))
        ));
        assert!(refused(&["facts", "notAfter"], json!("2027-01-01")));
        assert!(refused(
            &["facts", "subjectAlternativeNames"],
            json!(vec!["DNS:a"; MAX_ALTERNATIVE_NAMES + 1])
        ));
        let mut extra = value;
        extra["certificateAuthority"] = json!("ca");
        assert!(serde_json::from_value::<FtpsCertificateTrustV1>(extra).is_err());
        assert!(FtpsCertificateTrustV1::new("h", 21, [0; 32], sample_facts(), 0, 0).is_err());
    }

    #[test]
    fn observed_facts_that_a_record_cannot_hold_are_dropped_and_counted() {
        let facts = FtpsCertificateFactsV1::from_observed(&CertificateFacts {
            subject: Some("CN=a\nb".into()),
            issuer: Some(String::new()),
            alternative_names: vec!["DNS:a".into(), "DNS:b\u{202E}".into()],
            unshown_alternative_names: 2,
            not_before: Some("2026-13-01".into()),
            not_after: None,
        });
        assert_eq!(facts.subject(), None);
        assert_eq!(facts.issuer(), None);
        assert_eq!(facts.subject_alternative_names(), ["DNS:a"]);
        assert_eq!(facts.unshown_alternative_names(), 3);
        assert_eq!(facts.not_before(), None);
        assert!(facts.is_valid());
    }
}
