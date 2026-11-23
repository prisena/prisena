//! Passive reply parsing from the pinned FTPS client.

use std::net::Ipv4Addr;

/// `229 Entering Extended Passive Mode (|||port|)` (RFC 2428 section 3).
pub(super) fn parse_epsv(text: &[u8]) -> Option<u16> {
    let open = text.iter().position(|byte| *byte == b'(')?;
    let rest = &text[open + 1..];
    let delimiter = *rest.first()?;
    if !(33..=126).contains(&delimiter) || delimiter.is_ascii_digit() {
        return None;
    }
    if rest.get(1) != Some(&delimiter) || rest.get(2) != Some(&delimiter) {
        return None;
    }
    let digits = &rest[3..];
    let end = digits.iter().position(|byte| *byte == delimiter)?;
    if digits.get(end + 1) != Some(&b')') || end == 0 || end > 5 {
        return None;
    }
    let port: u32 = std::str::from_utf8(&digits[..end]).ok()?.parse().ok()?;
    u16::try_from(port).ok().filter(|port| *port != 0)
}

/// `227 Entering Passive Mode (h1,h2,h3,h4,p1,p2)`.
pub(super) fn parse_pasv(text: &[u8]) -> Option<(Ipv4Addr, u16)> {
    let body = text.get(4..)?;
    let start = body.iter().position(u8::is_ascii_digit)?;
    let mut numbers = [0u16; 6];
    let mut index = 0;
    let mut current: Option<u16> = None;
    for byte in &body[start..] {
        match byte {
            b'0'..=b'9' => {
                let value = current.unwrap_or(0) * 10 + u16::from(byte - b'0');
                if value > 255 {
                    return None;
                }
                current = Some(value);
            }
            b',' if index < 5 => {
                numbers[index] = current.take()?;
                index += 1;
            }
            _ => break,
        }
    }
    if index != 5 {
        return None;
    }
    numbers[5] = current?;
    let ip = Ipv4Addr::new(
        numbers[0] as u8,
        numbers[1] as u8,
        numbers[2] as u8,
        numbers[3] as u8,
    );
    let port = numbers[4] * 256 + numbers[5];
    (port != 0).then_some((ip, port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_epsv_strictly() {
        assert_eq!(
            parse_epsv(b"229 Entering Extended Passive Mode (|||30001|)"),
            Some(30001)
        );
        assert_eq!(parse_epsv(b"229 ok (!!!2121!)"), Some(2121));
        assert_eq!(parse_epsv(b"229 ok (|||0|)"), None);
        assert_eq!(parse_epsv(b"229 ok (|||70000|)"), None);
        assert_eq!(parse_epsv(b"229 ok (||1.2.3.4|21|)"), None);
        assert_eq!(parse_epsv(b"229 ok (|||21"), None);
    }

    #[test]
    fn parses_pasv_and_keeps_the_advertised_host_separate() {
        assert_eq!(
            parse_pasv(b"227 Entering Passive Mode (127,0,0,2,117,49)."),
            Some((Ipv4Addr::new(127, 0, 0, 2), 30001))
        );
        assert_eq!(
            parse_pasv(b"227 =10,1,2,3,4,5"),
            Some((Ipv4Addr::new(10, 1, 2, 3), 1029))
        );
        assert_eq!(parse_pasv(b"227 (1,2,3,4,5)"), None);
        assert_eq!(parse_pasv(b"227 (1,2,3,4,5,256)"), None);
        assert_eq!(parse_pasv(b"227 (1,2,3,4,0,0)"), None);
    }
}
