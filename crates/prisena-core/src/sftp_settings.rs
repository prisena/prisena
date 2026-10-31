//! Non-secret SFTP Connection, Mounted Root and host-key trust settings
//! (WP10b; owner D6 on map #912).
//!
//! Deserialization is not credential acquisition, trust or a Check. The
//! bounds are the WP10a Driver's own local admission, so a stored value is
//! always one the Driver accepts: host names, the user and the absolute
//! server path are refused here rather than at the first connection. The
//! secret (password or OpenSSH private key) never appears in these types; it
//! is entered only through the native sheet into the vault
//! (`sftp_credential`). A host-key trust record pins one endpoint's key; it
//! is local-only settings state and never part of a portable document.

use russh::keys::ssh_key::Fingerprint;
use schemars::{JsonSchema, r#gen::SchemaGenerator, schema::Schema};
use serde::{Deserialize, Deserializer, Serialize};
use std::str::FromStr;

/// The Driver's host bound (`credential::MAX_HOST`): a DNS name or literal.
pub const MAX_SFTP_HOST_BYTES: usize = 253;
/// A user name's bound (WP10b review). Within the Driver's own 256-byte
/// bound; covers POSIX account names (useradd's default limit is 32) and the
/// `user@domain` and `DOMAIN\user` forms of directory-service accounts.
pub const MAX_SFTP_USERNAME_BYTES: usize = 128;
/// The Driver's prototype locator bound (`ProtocolLimits::max_path`).
pub const MAX_SFTP_PATH_BYTES: usize = 4096;
/// The proposed Browser locator depth (`BrowserPolicy` locators).
pub const MAX_SFTP_PATH_DEPTH: usize = 256;
/// Host-key wire names are short (`trust::MAX_ALGORITHM_NAME`).
pub const MAX_HOST_KEY_ALGORITHM_BYTES: usize = 64;
/// Trust epochs and timestamps stay exact in a JavaScript number.
pub const MAX_TRUST_EPOCH: u64 = (1 << 53) - 1;
pub const SFTP_DEFAULT_PORT: u16 = 22;

/// The only authentication methods D6 admits. The secret itself lives in the
/// vault; this non-secret choice decides which native sheet collects it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SftpAuthenticationMethodV1 {
    Password,
    /// Ed25519 or ECDSA in OpenSSH format, optionally passphrase-protected.
    OpenSshPrivateKey,
}

/// A refused SFTP settings value. It names the field, never the value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SftpSettingsError {
    Host,
    Port,
    Username,
    Path,
    HostKey,
}

impl std::fmt::Display for SftpSettingsError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Host => "invalid SFTP host",
            Self::Port => "invalid SFTP port",
            Self::Username => "invalid SFTP user",
            Self::Path => "invalid SFTP absolute path",
            Self::HostKey => "invalid SFTP host-key trust record",
        })
    }
}

/// A DNS name or IPv4 literal of ASCII letters, digits, `.`, `-` and `_`,
/// or an IPv6 literal without brackets or zone (`fd00::1`): a host holding
/// `:` must parse as one, so `name:port` is refused. No scheme, user, port
/// or path; the Driver admits every value this accepts.
pub fn valid_sftp_host(host: &str) -> bool {
    if host.is_empty() || host.len() > MAX_SFTP_HOST_BYTES {
        return false;
    }
    if host.contains(':') {
        return std::net::Ipv6Addr::from_str(host).is_ok();
    }
    host.bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

/// An SSH user name: 1–128 ASCII letters, digits and `.`, `_`, `-`, `@`, `\`,
/// not starting with `-`. Basis: the POSIX portable character set of account
/// names (`[A-Za-z0-9._-]`), plus `@` and `\` for the `user@domain` and
/// `DOMAIN\user` forms OpenSSH (including OpenSSH for Windows) and managed
/// SFTP services accept. RFC 4252 allows any UTF-8, but no character outside
/// this set can reorder, hide or break the native sheet that names the user.
pub fn valid_sftp_username(username: &str) -> bool {
    !username.is_empty()
        && username.len() <= MAX_SFTP_USERNAME_BYTES
        && !username.starts_with('-')
        && username.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-' | b'@' | b'\\')
        })
}

/// Characters a native AppKit sheet could lay out as a new line, a reordered
/// run or invisible text: Unicode general categories Cc (C0, DEL and C1,
/// including U+0085), Zl and Zp (U+2028, U+2029) and Cf (bidi controls such as
/// U+200E/U+200F, U+202A–U+202E and U+2066–U+2069, joiners, invisible
/// operators, tags; the Unicode 15 table), every space separator other than
/// U+0020 (Zs: U+00A0 NO-BREAK SPACE and the typographic spaces, which a
/// sheet lays out or wraps like a space but nobody can tell apart from one),
/// and every Default_Ignorable_Code_Point (U+034F, the Hangul fillers,
/// variation selectors and the like, which render as nothing; WP11b review
/// P1-2/P2-3). Combining marks (Mn) of real scripts stay allowed: they are
/// visible, ordinary parts of names in many languages.
pub fn is_unsafe_display_character(character: char) -> bool {
    character.is_control()
        || matches!(character, '\u{2028}' | '\u{2029}')
        || is_format_character(character)
        || is_space_other_than_space(character)
        || is_default_ignorable(character)
}

/// Unicode general category Cf (the Unicode 15 table).
fn is_format_character(character: char) -> bool {
    matches!(character as u32,
        0x00AD
            | 0x0600..=0x0605
            | 0x061C
            | 0x06DD
            | 0x070F
            | 0x0890..=0x0891
            | 0x08E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x2064
            | 0x2066..=0x206F
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0001
            | 0xE0020..=0xE007F)
}

/// Unicode general category Zs, except U+0020 SPACE itself.
fn is_space_other_than_space(character: char) -> bool {
    matches!(
        character as u32,
        0x00A0 | 0x1680 | 0x2000..=0x200A | 0x202F | 0x205F | 0x3000
    )
}

/// Unicode's Default_Ignorable_Code_Point property (DerivedCoreProperties,
/// Unicode 15.1): code points a renderer shows as nothing.
fn is_default_ignorable(character: char) -> bool {
    matches!(character as u32,
        0x00AD
            | 0x034F
            | 0x061C
            | 0x115F..=0x1160
            | 0x17B4..=0x17B5
            | 0x180B..=0x180F
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x206F
            | 0x3164
            | 0xFE00..=0xFE0F
            | 0xFEFF
            | 0xFFA0
            | 0xFFF0..=0xFFF8
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0000..=0xE0FFF)
}

/// An SFTP Connection's display name appears in native sheets beside native
/// facts: it holds no character `is_unsafe_display_character` names. The
/// common display-name bounds (non-empty, trimmed, 256 bytes) apply as well.
pub fn valid_sftp_display_name(name: &str) -> bool {
    !name.chars().any(is_unsafe_display_character)
}

/// Renderer- or settings-supplied text for a native sheet: every character
/// `is_unsafe_display_character` names, and every space that is leading,
/// trailing or part of a run, becomes a visible `\u{…}` escape, so even a
/// value admitted before these rules cannot break, pad or reorder a line.
pub fn escape_for_native_display(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    let mut previous: Option<char> = None;
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        let next = characters.peek().copied();
        let lone_space = character == ' '
            && previous.is_some_and(|c| c != ' ')
            && next.is_some_and(|c| c != ' ');
        if is_unsafe_display_character(character) || (character == ' ' && !lone_space) {
            escaped.push_str(&format!("\\u{{{:04X}}}", character as u32));
        } else {
            escaped.push(character);
        }
        previous = Some(character);
    }
    escaped
}

/// An absolute server path as the Driver's locator admission accepts it:
/// `/`, or `/` followed by non-empty components other than `.` and `..`,
/// without NUL or a trailing `/`. The literal path is never normalized.
pub fn valid_sftp_absolute_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.first() == Some(&b'/')
        && bytes.len() <= MAX_SFTP_PATH_BYTES
        && !bytes.contains(&0)
        && (bytes == b"/"
            || (bytes[1..]
                .split(|byte| *byte == b'/')
                .all(|component| !matches!(component, b"" | b"." | b".."))
                && bytes[1..].split(|byte| *byte == b'/').count() <= MAX_SFTP_PATH_DEPTH))
}

/// Always a validated, immutable non-secret SFTP endpoint and user.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SftpConnectionSettingsV1 {
    schema_version: u32,
    host: String,
    port: u16,
    username: String,
    authentication: SftpAuthenticationMethodV1,
}

impl SftpConnectionSettingsV1 {
    pub fn new(
        host: &str,
        port: u16,
        username: &str,
        authentication: SftpAuthenticationMethodV1,
    ) -> Result<Self, SftpSettingsError> {
        if !valid_sftp_host(host) {
            return Err(SftpSettingsError::Host);
        }
        if port == 0 {
            return Err(SftpSettingsError::Port);
        }
        if !valid_sftp_username(username) {
            return Err(SftpSettingsError::Username);
        }
        Ok(Self {
            schema_version: 1,
            host: host.to_owned(),
            port,
            username: username.to_owned(),
            authentication,
        })
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn username(&self) -> &str {
        &self.username
    }

    pub fn authentication(&self) -> SftpAuthenticationMethodV1 {
        self.authentication
    }

    /// The endpoint a host key belongs to; a different endpoint is untrusted.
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
    #[schemars(
        length(min = 1, max = 128),
        regex(pattern = r"^[A-Za-z0-9._@\\][A-Za-z0-9._@\\-]*$")
    )]
    username: String,
    authentication: SftpAuthenticationMethodV1,
}

impl<'de> Deserialize<'de> for SftpConnectionSettingsV1 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = ConnectionDto::deserialize(deserializer)?;
        if raw.schema_version != 1 {
            return Err(serde::de::Error::custom("unsupported SFTP configuration"));
        }
        Self::new(&raw.host, raw.port, &raw.username, raw.authentication)
            .map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for SftpConnectionSettingsV1 {
    fn schema_name() -> String {
        "SftpConnectionSettingsV1".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        ConnectionDto::json_schema(generator)
    }
}

/// Always a validated literal absolute server path; this value grants no
/// access and is no containment claim (SFTP v3 resolves paths server-side).
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SftpMountedRootSettingsV1 {
    absolute_path: String,
}

impl SftpMountedRootSettingsV1 {
    pub fn new(absolute_path: &str) -> Result<Self, SftpSettingsError> {
        if valid_sftp_absolute_path(absolute_path) {
            Ok(Self {
                absolute_path: absolute_path.to_owned(),
            })
        } else {
            Err(SftpSettingsError::Path)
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

impl<'de> Deserialize<'de> for SftpMountedRootSettingsV1 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RootDto::deserialize(deserializer)?;
        Self::new(&raw.absolute_path).map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for SftpMountedRootSettingsV1 {
    fn schema_name() -> String {
        "SftpMountedRootSettingsV1".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        RootDto::json_schema(generator)
    }
}

/// One confirmed host key for one endpoint (D6). Created only by native
/// confirmation of a native observation; its epoch is the Binding's trust
/// epoch, so confirming or replacing a key rebinds every Browser Root.
/// Public facts only: a key fingerprint is not a secret.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SftpHostKeyTrustV1 {
    host: String,
    port: u16,
    algorithm: String,
    /// `SHA256:<unpadded base64>`, as `ssh-keygen -lf` prints it.
    fingerprint: String,
    trust_epoch: u64,
    confirmed_at_unix_ms: u64,
}

impl SftpHostKeyTrustV1 {
    pub fn new(
        host: &str,
        port: u16,
        algorithm: &str,
        sha256: [u8; 32],
        trust_epoch: u64,
        confirmed_at_unix_ms: u64,
    ) -> Result<Self, SftpSettingsError> {
        let record = Self {
            host: host.to_owned(),
            port,
            algorithm: algorithm.to_owned(),
            fingerprint: Fingerprint::Sha256(sha256).to_string(),
            trust_epoch,
            confirmed_at_unix_ms,
        };
        record
            .is_valid()
            .then_some(record)
            .ok_or(SftpSettingsError::HostKey)
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn algorithm(&self) -> &str {
        &self.algorithm
    }

    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    pub fn trust_epoch(&self) -> u64 {
        self.trust_epoch
    }

    pub fn confirmed_at_unix_ms(&self) -> u64 {
        self.confirmed_at_unix_ms
    }

    /// The canonical SHA-256 digest; None only for an invalid record.
    pub fn sha256(&self) -> Option<[u8; 32]> {
        let parsed = Fingerprint::from_str(&self.fingerprint).ok()?;
        // Refuse non-canonical spellings: a stored pin is exactly one digest.
        (parsed.to_string() == self.fingerprint)
            .then(|| parsed.sha256())
            .flatten()
    }

    fn is_valid(&self) -> bool {
        valid_sftp_host(&self.host)
            && self.port != 0
            && !self.algorithm.is_empty()
            && self.algorithm.len() <= MAX_HOST_KEY_ALGORITHM_BYTES
            && self.algorithm.bytes().all(|byte| byte.is_ascii_graphic())
            && self.sha256().is_some()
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
    #[schemars(length(min = 1, max = 64))]
    algorithm: String,
    #[schemars(regex(pattern = r"^SHA256:[A-Za-z0-9+/]{43}$"))]
    fingerprint: String,
    #[schemars(range(min = 1, max = 9007199254740991u64))]
    trust_epoch: u64,
    #[schemars(range(min = 0, max = 9007199254740991u64))]
    confirmed_at_unix_ms: u64,
}

impl<'de> Deserialize<'de> for SftpHostKeyTrustV1 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = TrustDto::deserialize(deserializer)?;
        let record = Self {
            host: raw.host,
            port: raw.port,
            algorithm: raw.algorithm,
            fingerprint: raw.fingerprint,
            trust_epoch: raw.trust_epoch,
            confirmed_at_unix_ms: raw.confirmed_at_unix_ms,
        };
        if record.is_valid() {
            Ok(record)
        } else {
            Err(serde::de::Error::custom(SftpSettingsError::HostKey))
        }
    }
}

impl JsonSchema for SftpHostKeyTrustV1 {
    fn schema_name() -> String {
        "SftpHostKeyTrustV1".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        TrustDto::json_schema(generator)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WP11b review P1-2 (renderer text, shared with FTPS): every space
    /// separator other than U+0020 and every default-ignorable code point is
    /// unsafe, combining marks of real scripts are not, and native display
    /// escapes unsafe characters plus leading, trailing and repeated spaces.
    #[test]
    fn renderer_text_refuses_invisible_spaces_and_escapes_padding() {
        for unsafe_character in [
            '\u{00A0}',
            '\u{1680}',
            '\u{2000}',
            '\u{200A}',
            '\u{202F}',
            '\u{205F}',
            '\u{3000}',
            '\u{034F}',
            '\u{115F}',
            '\u{1160}',
            '\u{17B4}',
            '\u{17B5}',
            '\u{180B}',
            '\u{180F}',
            '\u{3164}',
            '\u{FE00}',
            '\u{FE0F}',
            '\u{FFA0}',
            '\u{E0100}',
            '\u{E01EF}',
            '\u{2028}',
            '\u{202E}',
            '\u{0007}',
        ] {
            assert!(
                is_unsafe_display_character(unsafe_character),
                "U+{:04X}",
                unsafe_character as u32
            );
            assert!(!valid_sftp_display_name(&format!("a{unsafe_character}b")));
        }
        // Visible marks of real scripts and ordinary text stay allowed.
        for name in ["Café", "Cafe\u{0301}", "नमस्ते", "Prod files", "東京"] {
            assert!(valid_sftp_display_name(name), "{name}");
        }
        assert_eq!(escape_for_native_display("Prod files"), "Prod files");
        assert_eq!(escape_for_native_display("a  b"), "a\\u{0020}\\u{0020}b");
        assert_eq!(escape_for_native_display(" a "), "\\u{0020}a\\u{0020}");
        assert_eq!(escape_for_native_display("a\u{00A0}b"), "a\\u{00A0}b");
        assert_eq!(escape_for_native_display("a\u{3164}b"), "a\\u{3164}b");
        assert_eq!(escape_for_native_display("Cafe\u{0301}"), "Cafe\u{0301}");
    }

    use serde_json::json;

    fn connection() -> serde_json::Value {
        json!({"schemaVersion":1,"host":"sftp.example.com","port":22,"username":"browse","authentication":"openSshPrivateKey"})
    }

    #[test]
    fn connection_settings_round_trip_and_keep_the_literal_endpoint() {
        let settings: SftpConnectionSettingsV1 = serde_json::from_value(connection()).unwrap();
        assert_eq!(settings.host(), "sftp.example.com");
        assert_eq!(settings.port(), 22);
        assert_eq!(settings.username(), "browse");
        assert_eq!(
            settings.authentication(),
            SftpAuthenticationMethodV1::OpenSshPrivateKey
        );
        assert_eq!(serde_json::to_value(&settings).unwrap(), connection());
        let ipv6: SftpConnectionSettingsV1 = serde_json::from_value(
            json!({"schemaVersion":1,"host":"fd00::1","port":2222,"username":"DOMAIN\\user","authentication":"password"}),
        )
        .unwrap();
        assert!(ipv6.same_endpoint("fd00::1", 2222));
        assert!(!ipv6.same_endpoint("fd00::1", 22));
    }

    #[test]
    fn connection_settings_refuse_ambient_or_unbounded_values() {
        let refused = |field: &str, value: serde_json::Value| {
            let mut document = connection();
            document[field] = value;
            serde_json::from_value::<SftpConnectionSettingsV1>(document).is_err()
        };
        for host in [
            "",
            "user@host",
            "host name",
            "sftp://host",
            "host/path",
            "[fd00::1]",
            "sftp.example.com:2222",
            "fd00::1%en0",
        ] {
            assert!(refused("host", json!(host)), "{host}");
        }
        assert!(refused("host", json!("a".repeat(MAX_SFTP_HOST_BYTES + 1))));
        assert!(!refused("host", json!("a".repeat(MAX_SFTP_HOST_BYTES))));
        assert!(refused("port", json!(0)));
        assert!(refused("port", json!(65536)));
        assert!(refused("username", json!("")));
        assert!(refused("username", json!("a\nb")));
        for user in ["用户", "-oProxyCommand", "a b", "a\u{2028}b", "a\u{202E}b"] {
            assert!(refused("username", json!(user)), "{user}");
        }
        assert!(refused(
            "username",
            json!("u".repeat(MAX_SFTP_USERNAME_BYTES + 1))
        ));
        assert!(refused("schemaVersion", json!(2)));
        assert!(refused("authentication", json!("agent")));
        assert!(refused("authentication", json!("keyboardInteractive")));
        let mut unknown = connection();
        unknown["identityFile"] = json!("~/.ssh/id_ed25519");
        assert!(serde_json::from_value::<SftpConnectionSettingsV1>(unknown).is_err());
        let mut secret = connection();
        secret["password"] = json!("must-not-enter-settings");
        assert!(serde_json::from_value::<SftpConnectionSettingsV1>(secret).is_err());
    }

    #[test]
    fn mounted_root_paths_are_absolute_literal_and_driver_admissible() {
        for path in ["/", "/data", "/data/%2e%2e/raw", "/用户/表", "/a/.hidden"] {
            let root: SftpMountedRootSettingsV1 =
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
        ] {
            assert!(
                serde_json::from_value::<SftpMountedRootSettingsV1>(json!({"absolutePath": path}))
                    .is_err(),
                "{path:?}"
            );
        }
        let deep = format!("/{}", vec!["d"; MAX_SFTP_PATH_DEPTH + 1].join("/"));
        assert!(SftpMountedRootSettingsV1::new(&deep).is_err());
        let deepest = format!("/{}", vec!["d"; MAX_SFTP_PATH_DEPTH].join("/"));
        assert!(SftpMountedRootSettingsV1::new(&deepest).is_ok());
        assert!(SftpMountedRootSettingsV1::new(&format!("/{}", "a".repeat(4095))).is_ok());
        assert!(SftpMountedRootSettingsV1::new(&format!("/{}", "a".repeat(4096))).is_err());
        assert!(
            serde_json::from_value::<SftpMountedRootSettingsV1>(
                json!({"absolutePath":"/data","followSymlinks":true})
            )
            .is_err()
        );
    }

    #[test]
    fn host_key_trust_records_hold_one_canonical_sha256_pin() {
        let record =
            SftpHostKeyTrustV1::new("sftp.example.com", 22, "ssh-ed25519", [7; 32], 1, 0).unwrap();
        assert!(record.fingerprint().starts_with("SHA256:"));
        assert_eq!(record.sha256(), Some([7; 32]));
        let value = serde_json::to_value(&record).unwrap();
        assert_eq!(
            serde_json::from_value::<SftpHostKeyTrustV1>(value.clone()).unwrap(),
            record
        );
        let refused = |field: &str, replacement: serde_json::Value| {
            let mut document = value.clone();
            document[field] = replacement;
            serde_json::from_value::<SftpHostKeyTrustV1>(document).is_err()
        };
        assert!(refused("trustEpoch", json!(0)));
        assert!(refused("trustEpoch", json!(MAX_TRUST_EPOCH + 1)));
        assert!(refused("algorithm", json!("")));
        assert!(refused("algorithm", json!("ssh ed25519")));
        assert!(refused("fingerprint", json!("MD5:00")));
        assert!(refused(
            "fingerprint",
            json!(Fingerprint::Sha512([1; 64]).to_string())
        ));
        assert!(refused("fingerprint", json!("SHA256:AAAA")));
        assert!(refused("host", json!("bad host")));
        assert!(refused("port", json!(0)));
        let mut extra = value;
        extra["certificateAuthority"] = json!("ca");
        assert!(serde_json::from_value::<SftpHostKeyTrustV1>(extra).is_err());
        assert!(SftpHostKeyTrustV1::new("h", 22, "ssh-ed25519", [0; 32], 0, 0).is_err());
    }
}
