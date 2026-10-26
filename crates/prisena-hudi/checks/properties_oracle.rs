//! Optional process harness for the actual leaf; not an integration-test target.
use std::io::{self, BufRead};

use prisena_hudi::{PropertiesError, PropertiesLimits, inspect_properties};

fn units(value: &str) -> String {
    value
        .encode_utf16()
        .map(|unit| format!("{unit:04x}"))
        .collect()
}

fn main() {
    for line in io::stdin().lock().lines() {
        let line = line.expect("hex source line");
        let source: Vec<u8> = line
            .as_bytes()
            .chunks_exact(2)
            .map(|chunk| {
                u8::from_str_radix(std::str::from_utf8(chunk).expect("hex UTF-8"), 16)
                    .expect("hex byte")
            })
            .collect();
        match inspect_properties(&source, &PropertiesLimits::default(), || {
            Ok::<_, std::convert::Infallible>(())
        }) {
            Ok(parsed) => {
                let mut rows = std::collections::BTreeSet::new();
                for entry in parsed.occurrences() {
                    rows.insert(format!(
                        "{}:{}",
                        units(entry.key()),
                        units(parsed.get(entry.key()).expect("existing key"))
                    ));
                }
                println!("{}", rows.into_iter().collect::<Vec<_>>().join(";"));
            }
            Err(PropertiesError::UnpairedSurrogate { .. }) => println!("SURROGATE"),
            Err(PropertiesError::MalformedUnicode { .. }) => println!("ERR"),
            // A bound/cancellation/allocation failure is not a Java grammar
            // match. The finite corpus must never silently classify it as one.
            Err(error) => panic!("unexpected leaf failure: {error}"),
        }
    }
}
