use crate::ValidationError;

/// A literal absolute HDFS namespace path, never a URI or filesystem path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HdfsAbsolutePath {
    spelling: String,
    depth: usize,
}

impl HdfsAbsolutePath {
    pub fn new(path: &str) -> Result<Self, ValidationError> {
        if path.len() > 4096 || !path.starts_with('/') {
            return Err(ValidationError::InvalidPath);
        }
        let depth = if path == "/" {
            0
        } else {
            let components = path[1..].split('/');
            let mut depth = 0;
            for component in components {
                validate_component(component)?;
                depth += 1;
                if depth > 128 {
                    return Err(ValidationError::InvalidPath);
                }
            }
            depth
        };
        Ok(Self {
            spelling: path.to_owned(),
            depth,
        })
    }

    pub fn as_str(&self) -> &str {
        &self.spelling
    }

    pub fn depth(&self) -> usize {
        self.depth
    }

    pub fn contains(&self, candidate: &Self) -> bool {
        self.spelling == "/"
            || self.spelling == candidate.spelling
            || candidate
                .spelling
                .strip_prefix(&self.spelling)
                .is_some_and(|suffix| suffix.starts_with('/'))
    }

    pub fn child(&self, name: &str) -> Result<Self, ValidationError> {
        self.resolve_components(&[name])
    }

    pub fn resolve_components(&self, components: &[&str]) -> Result<Self, ValidationError> {
        if components.len() > 128 - self.depth {
            return Err(ValidationError::InvalidPath);
        }
        let mut bytes = self.spelling.len();
        let mut is_root = self.spelling == "/";
        for component in components {
            validate_component(component)?;
            bytes = bytes
                .checked_add(usize::from(!is_root))
                .and_then(|length| length.checked_add(component.len()))
                .filter(|length| *length <= 4096)
                .ok_or(ValidationError::InvalidPath)?;
            is_root = false;
        }
        let mut path = String::with_capacity(bytes);
        path.push_str(&self.spelling);
        for component in components {
            if path != "/" {
                path.push('/');
            }
            path.push_str(component);
        }
        Self::new(&path)
    }
}

fn validate_component(component: &str) -> Result<(), ValidationError> {
    if component.is_empty()
        || component.len() > 255
        || matches!(component, "." | ".." | ".snapshot" | ".reserved")
        || component.contains('/')
        || component.chars().any(char::is_control)
    {
        Err(ValidationError::InvalidPath)
    } else {
        Ok(())
    }
}

/// A configured discovery scope. Construction performs no I/O and grants no
/// source, credential, traversal or network authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HdfsMountedRootV1 {
    absolute_path: HdfsAbsolutePath,
}

impl HdfsMountedRootV1 {
    pub fn new(absolute_path: &str) -> Result<Self, ValidationError> {
        Ok(Self {
            absolute_path: HdfsAbsolutePath::new(absolute_path)?,
        })
    }

    pub fn absolute_path(&self) -> &HdfsAbsolutePath {
        &self.absolute_path
    }

    pub fn resolve_components(
        &self,
        components: &[&str],
    ) -> Result<HdfsAbsolutePath, ValidationError> {
        self.absolute_path.resolve_components(components)
    }
}
