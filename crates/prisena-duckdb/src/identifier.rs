use crate::{Error, ErrorCode, ManagedBudget, ManagedBytes, Result};

/// One admitted identifier component, never a dotted SQL fragment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Identifier<'a>(&'a str);

impl<'a> Identifier<'a> {
    pub fn new(value: &'a str, maximum_bytes: usize) -> Result<Self> {
        if maximum_bytes == 0
            || maximum_bytes > 1024
            || value.is_empty()
            || value.len() > maximum_bytes
            || value
                .chars()
                .any(|c| c <= '\u{1f}' || ('\u{7f}'..='\u{9f}').contains(&c))
        {
            return Err(Error::new(ErrorCode::InvalidIdentifier, "identifier"));
        }
        Ok(Self(value))
    }
    pub fn as_str(self) -> &'a str {
        self.0
    }
    pub fn quoted_bytes(self) -> Result<usize> {
        self.0
            .len()
            .checked_add(self.0.bytes().filter(|b| *b == b'"').count())
            .and_then(|n| n.checked_add(2))
            .ok_or_else(|| Error::new(ErrorCode::InvalidIdentifier, "identifier-length"))
    }
    pub fn quoted(self, budget: &ManagedBudget) -> Result<ManagedBytes> {
        let mut bytes = budget.allocate(self.quoted_bytes()?, 1)?;
        let out = bytes.as_mut_slice();
        let mut at = 0;
        out[at] = b'"';
        at += 1;
        for b in self.0.bytes() {
            out[at] = b;
            at += 1;
            if b == b'"' {
                out[at] = b;
                at += 1;
            }
        }
        out[at] = b'"';
        Ok(bytes.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_are_literal_utf8_components_and_quoting_cannot_inject_sql() {
        let budget = ManagedBudget::new(16384).unwrap();
        let value = Identifier::new("a\".b;SELECT 1", 1024)
            .unwrap()
            .quoted(&budget)
            .unwrap();
        assert_eq!(value.as_slice(), b"\"a\"\".b;SELECT 1\"");
        assert!(Identifier::new("", 1024).is_err());
        assert!(Identifier::new("a\0b", 1024).is_err());
        assert!(Identifier::new(&"β".repeat(513), 1024).is_err());
        Identifier::new(&"β".repeat(512), 1024).unwrap();
    }
}
