use crate::ValidationError;

/// A fully qualified principal with a reversible canonical spelling.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Principal {
    spelling: String,
    components: Vec<String>,
    realm: String,
}

impl Principal {
    /// Creates the unique canonical text from already structured identity parts.
    /// Ordinary spaces and Unicode component names retain their exact identity.
    pub fn from_parts(components: &[&str], realm: &str) -> Result<Self, ValidationError> {
        if components.is_empty()
            || components.len() > 8
            || !valid_realm(realm)
            || components.iter().any(|part| {
                part.is_empty() || part.len() > 1024 || part.chars().any(char::is_control)
            })
        {
            return Err(ValidationError::InvalidPrincipal);
        }
        let mut bytes = components.len(); // component separators plus realm separator
        for part in components.iter().copied().chain(std::iter::once(realm)) {
            if part.len() > 1024 {
                return Err(ValidationError::InvalidPrincipal);
            }
            bytes = bytes
                .checked_add(part.len())
                .and_then(|size| {
                    size.checked_add(
                        part.bytes()
                            .filter(|byte| matches!(byte, b'/' | b'@' | b'\\'))
                            .count(),
                    )
                })
                .filter(|size| *size <= 1024)
                .ok_or(ValidationError::InvalidPrincipal)?;
        }
        let mut canonical = String::with_capacity(bytes);
        for (index, component) in components.iter().enumerate() {
            if index != 0 {
                canonical.push('/');
            }
            write_escaped(&mut canonical, component);
        }
        canonical.push('@');
        write_escaped(&mut canonical, realm);
        Self::new(&canonical)
    }

    pub fn new(input: &str) -> Result<Self, ValidationError> {
        validate(input)?;
        let mut components = Vec::new();
        let mut current = String::new();
        let mut in_realm = false;
        let mut characters = input.chars();
        while let Some(character) = characters.next() {
            match character {
                '\\' => match characters.next() {
                    Some(escaped @ ('/' | '@' | '\\')) => current.push(escaped),
                    _ => return Err(ValidationError::InvalidPrincipal),
                },
                '/' if !in_realm => {
                    if current.is_empty() {
                        return Err(ValidationError::InvalidPrincipal);
                    }
                    components.push(std::mem::take(&mut current));
                }
                '@' if !in_realm => {
                    if current.is_empty() {
                        return Err(ValidationError::InvalidPrincipal);
                    }
                    components.push(std::mem::take(&mut current));
                    in_realm = true;
                }
                '/' | '@' => return Err(ValidationError::InvalidPrincipal),
                ordinary => current.push(ordinary),
            }
        }
        if !in_realm || current.is_empty() {
            return Err(ValidationError::InvalidPrincipal);
        }
        Ok(Self {
            spelling: input.to_owned(),
            components,
            realm: current,
        })
    }

    pub fn as_str(&self) -> &str {
        &self.spelling
    }

    pub fn components(&self) -> impl ExactSizeIterator<Item = &str> {
        self.components.iter().map(String::as_str)
    }

    pub fn realm(&self) -> &str {
        &self.realm
    }
}

pub(crate) fn valid_realm(realm: &str) -> bool {
    !realm.is_empty()
        && realm.len() <= 255
        && realm.is_ascii()
        && !realm.chars().any(char::is_control)
}

fn write_escaped(output: &mut String, part: &str) {
    for character in part.chars() {
        if matches!(character, '/' | '@' | '\\') {
            output.push('\\');
        }
        output.push(character);
    }
}

/// Admission precedes every input-dependent allocation in `new`.
fn validate(input: &str) -> Result<(), ValidationError> {
    if input.is_empty() || input.len() > 1024 {
        return Err(ValidationError::InvalidPrincipal);
    }
    let mut components = 1usize;
    let mut nonempty = false;
    let mut in_realm = false;
    let mut realm_bytes = 0usize;
    let mut characters = input.chars();
    while let Some(character) = characters.next() {
        let decoded = match character {
            '\\' => match characters.next() {
                Some(escaped @ ('/' | '@' | '\\')) => escaped,
                _ => return Err(ValidationError::InvalidPrincipal),
            },
            '/' if !in_realm => {
                if !nonempty || components == 8 {
                    return Err(ValidationError::InvalidPrincipal);
                }
                components += 1;
                nonempty = false;
                continue;
            }
            '@' if !in_realm => {
                if !nonempty {
                    return Err(ValidationError::InvalidPrincipal);
                }
                in_realm = true;
                nonempty = false;
                continue;
            }
            '/' | '@' => return Err(ValidationError::InvalidPrincipal),
            ordinary => ordinary,
        };
        if decoded.is_control() {
            return Err(ValidationError::InvalidPrincipal);
        }
        if in_realm {
            if !decoded.is_ascii() {
                return Err(ValidationError::InvalidPrincipal);
            }
            realm_bytes += 1;
            if realm_bytes > 255 {
                return Err(ValidationError::InvalidPrincipal);
            }
        }
        nonempty = true;
    }
    if in_realm && nonempty {
        Ok(())
    } else {
        Err(ValidationError::InvalidPrincipal)
    }
}
