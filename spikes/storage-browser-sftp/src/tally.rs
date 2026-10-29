//! A bounded listing consumer shared by every engine: it keeps only a small
//! resident window (standing in for the Browser's bounded projection), an
//! order-independent fingerprint of all raw names, and a few counters. The
//! measurement therefore reflects the engine, not an ever-growing result.

use std::collections::VecDeque;

const WINDOW: usize = 500;

#[derive(Default)]
pub struct Tally {
    pub entries: u64,
    pub name_bytes: u64,
    pub set_hash: u64,
    pub replacement_chars: u64,
    pub sized: u64,
    window: VecDeque<Vec<u8>>,
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

impl Tally {
    pub fn add(&mut self, name: &[u8], has_size: bool) {
        self.entries += 1;
        self.name_bytes += name.len() as u64;
        self.set_hash = self.set_hash.wrapping_add(fnv1a(name));
        if name.windows(3).any(|w| w == "\u{FFFD}".as_bytes()) {
            self.replacement_chars += 1;
        }
        if has_size {
            self.sized += 1;
        }
        if self.window.len() == WINDOW {
            self.window.pop_front();
        }
        self.window.push_back(name.to_vec());
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "entries": self.entries,
            "nameBytes": self.name_bytes,
            "setHash": format!("{:016x}", self.set_hash),
            "namesWithReplacementChar": self.replacement_chars,
            "entriesWithSize": self.sized,
            "residentWindow": self.window.len(),
        })
    }
}

/// Printable, lossless rendering of raw name bytes for reports.
pub fn escape(name: &[u8]) -> String {
    name.iter()
        .map(|b| match *b {
            b' '..=b'~' if *b != b'\\' => (*b as char).to_string(),
            other => format!("\\x{other:02x}"),
        })
        .collect()
}
