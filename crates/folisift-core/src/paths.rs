use std::path::{Component, Path, PathBuf};

use crate::error::{Error, Result, io};

/// The workspace root. Every path handed to the engine is resolved through it.
#[derive(Debug, Clone)]
pub struct Workspace {
    root: PathBuf,
}

impl Workspace {
    /// Open an existing directory as a workspace.
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref();
        let root = root.canonicalize().map_err(|error| io(root, error))?;
        if !root.is_dir() {
            return Err(Error::Config {
                path: root,
                message: "workspace root is not a directory".to_string(),
            });
        }
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Resolve a path that must already exist and stay inside the workspace.
    pub fn resolve_read(&self, path: impl AsRef<Path>) -> Result<PathBuf> {
        let path = self.resolve_lexically(path.as_ref())?;
        let path = path.canonicalize().map_err(|error| io(&path, error))?;
        self.ensure_inside(&path)?;
        Ok(path)
    }

    /// Resolve a source PDF from any accepted host form.
    ///
    /// Accepted: `sources/PD0.pdf`, `PD0.pdf`, `PD0` and, for convenience,
    /// `sources/PD0`. A bare id is accepted only when the file exists.
    pub fn resolve_source(&self, value: &str) -> Result<PathBuf> {
        let value = value.trim();
        if value.is_empty() {
            return Err(Error::SourceNotFound {
                value: value.to_string(),
            });
        }
        let mut candidates = vec![
            PathBuf::from(value),
            Path::new("sources").join(value),
            Path::new("sources").join(format!("{value}.pdf")),
            PathBuf::from(format!("{value}.pdf")),
        ];
        candidates.dedup();
        let mut escape = None;
        for candidate in candidates {
            match self.resolve_read(&candidate) {
                Ok(path)
                    if path
                        .extension()
                        .and_then(|extension| extension.to_str())
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf")) =>
                {
                    return Ok(path);
                }
                Ok(_) => {}
                Err(error @ Error::PathEscape { .. }) => escape = Some(error),
                Err(_) => {}
            }
        }
        if let Some(error) = escape {
            return Err(error);
        }
        Err(Error::SourceNotFound {
            value: value.to_string(),
        })
    }

    /// Resolve a path that may be created. Only `guides/`, `output/` and
    /// `data/` are writable; `sources/` is deliberately read-only.
    pub fn resolve_write(&self, path: impl AsRef<Path>) -> Result<PathBuf> {
        let path = self.resolve_lexically(path.as_ref())?;
        let path = self.canonicalize_allow_missing(&path)?;
        self.ensure_inside(&path)?;

        let relative = path
            .strip_prefix(&self.root)
            .map_err(|_| self.escape(&path))?;
        let first = relative.components().next();
        let allowed = matches!(
            first,
            Some(Component::Normal(name))
                if name == "guides" || name == "output" || name == "data"
        );
        if !allowed {
            return Err(Error::ReadOnly { path });
        }
        Ok(path)
    }

    /// Resolve a guide directory by slug.
    pub fn guide_dir(&self, slug: &str) -> Result<PathBuf> {
        validate_slug(slug)?;
        let path = self.root.join("guides").join(slug);
        self.resolve_read(path)
    }

    fn resolve_lexically(&self, path: &Path) -> Result<PathBuf> {
        if path.as_os_str().is_empty() {
            return Err(self.escape(path));
        }
        let joined = if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.root.join(path)
        };
        let normalized = self.normalize_lexically(&joined)?;
        if !is_inside(&self.root, &normalized) {
            return Err(self.escape(&normalized));
        }
        Ok(normalized)
    }

    fn ensure_inside(&self, path: &Path) -> Result<()> {
        if is_inside(&self.root, path) {
            Ok(())
        } else {
            Err(self.escape(path))
        }
    }

    fn escape(&self, path: impl Into<PathBuf>) -> Error {
        Error::PathEscape {
            root: self.root.clone(),
            path: path.into(),
        }
    }

    /// Collapse `.` and `..` without touching the filesystem. Going above the
    /// filesystem root is rejected.
    fn normalize_lexically(&self, path: &Path) -> Result<PathBuf> {
        let mut output = PathBuf::new();
        for component in path.components() {
            match component {
                Component::Prefix(prefix) => output.push(prefix.as_os_str()),
                Component::RootDir => output.push(Component::RootDir.as_os_str()),
                Component::CurDir => {}
                Component::ParentDir => {
                    if !output.pop() {
                        return Err(self.escape(path));
                    }
                }
                Component::Normal(part) => output.push(part),
            }
        }
        Ok(output)
    }

    /// Canonicalize the deepest existing ancestor, then append the missing tail.
    fn canonicalize_allow_missing(&self, path: &Path) -> Result<PathBuf> {
        let mut missing: Vec<std::ffi::OsString> = Vec::new();
        let mut current = path.to_path_buf();

        loop {
            match current.canonicalize() {
                Ok(mut base) => {
                    for part in missing.iter().rev() {
                        base.push(part);
                    }
                    return Ok(base);
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    let Some(name) = current.file_name().map(ToOwned::to_owned) else {
                        return Err(self.escape(path));
                    };
                    missing.push(name);
                    if !current.pop() {
                        return Err(self.escape(path));
                    }
                }
                Err(error) => return Err(io(&current, error)),
            }
        }
    }
}

/// Validate a guide slug: lowercase ASCII letters, digits and single hyphens.
pub fn validate_slug(slug: &str) -> Result<()> {
    let invalid = slug.is_empty()
        || slug.len() > 64
        || slug.starts_with('-')
        || slug.ends_with('-')
        || slug.contains("--")
        || !slug
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    if invalid {
        Err(Error::InvalidSlug {
            slug: slug.to_string(),
        })
    } else {
        Ok(())
    }
}

fn is_inside(root: &Path, path: &Path) -> bool {
    path == root || path.starts_with(root)
}
