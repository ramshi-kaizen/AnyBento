//! Input validation, output naming (never overwrites), and temporary
//! workspaces for intermediate files.

use anybento_core::{OpError, OpResult};
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// A temporary directory that is deleted when dropped.
#[derive(Debug)]
pub struct TempWorkspace {
    path: PathBuf,
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

impl TempWorkspace {
    pub fn new() -> io::Result<Self> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let name = format!(
            "anybento-{}-{}-{}",
            std::process::id(),
            nanos,
            COUNTER.fetch_add(1, Ordering::SeqCst)
        );
        let path = std::env::temp_dir().join("anybento").join(name);
        fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// An output file or folder that is removed again unless `commit` is called.
/// This keeps failed or cancelled jobs from leaving partial results behind.
#[derive(Debug)]
pub struct OutputFile {
    path: PathBuf,
    is_dir: bool,
    committed: bool,
}

impl OutputFile {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn commit(mut self) -> PathBuf {
        self.committed = true;
        self.path.clone()
    }
}

impl Drop for OutputFile {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        if self.is_dir {
            let _ = fs::remove_dir_all(&self.path);
        } else {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn candidate_name(stem: &str, tag: &str, ext: &str, n: u32) -> String {
    let base = if tag.is_empty() {
        stem.to_owned()
    } else {
        format!("{stem}-{tag}")
    };
    let base = if n == 1 {
        base
    } else {
        format!("{base} ({n})")
    };
    if ext.is_empty() {
        base
    } else {
        format!("{base}.{ext}")
    }
}

/// Reserves `<dir>/<stem>-<tag>.<ext>` by creating it empty. If the name is
/// taken, `(2)`, `(3)`... is appended. Engines may then overwrite the placeholder.
pub fn reserve_file(dir: &Path, stem: &str, tag: &str, ext: &str) -> OpResult<OutputFile> {
    fs::create_dir_all(dir)?;
    for n in 1..=10_000 {
        let path = dir.join(candidate_name(stem, tag, ext, n));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => {
                return Ok(OutputFile {
                    path,
                    is_dir: false,
                    committed: false,
                })
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(OpError::Engine(
        "could not find a free output file name".into(),
    ))
}

/// Reserves a new folder with the same naming rules as `reserve_file`.
pub fn reserve_dir(dir: &Path, stem: &str, tag: &str) -> OpResult<OutputFile> {
    fs::create_dir_all(dir)?;
    for n in 1..=10_000 {
        let path = dir.join(candidate_name(stem, tag, "", n));
        match fs::create_dir(&path) {
            Ok(()) => {
                return Ok(OutputFile {
                    path,
                    is_dir: true,
                    committed: false,
                })
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(OpError::Engine("could not find a free folder name".into()))
}

/// Checks that every input exists, has one of the allowed extensions, and,
/// when the file content can be sniffed, that it matches `mime_prefix`
/// (for example `"video/"`).
pub fn validate_inputs(
    paths: &[PathBuf],
    extensions: &[&str],
    mime_prefix: Option<&str>,
) -> OpResult<()> {
    if paths.is_empty() {
        return Err(OpError::InvalidInput("choose at least one file".into()));
    }
    for path in paths {
        if !path.is_file() {
            return Err(OpError::InvalidInput(format!(
                "not a file: {}",
                path.display()
            )));
        }
        let ext = extension_lower(path);
        if !extensions.iter().any(|e| *e == ext) {
            return Err(OpError::InvalidInput(format!(
                "{} is not supported here (expected {})",
                path.display(),
                extensions.join(", ")
            )));
        }
        if let (Some(prefix), Some(kind)) = (mime_prefix, infer::get_from_path(path)?) {
            if !kind.mime_type().starts_with(prefix) {
                return Err(OpError::InvalidInput(format!(
                    "{} contains {} data, not {}",
                    path.display(),
                    kind.mime_type(),
                    prefix.trim_end_matches('/')
                )));
            }
        }
    }
    Ok(())
}

/// Lower-cased extension, or an empty string.
pub fn extension_lower(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// File name without its extension(s), for example `clip` for `clip.tar.zst`.
pub fn stem_of(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "output".into());
    for double in [".tar.zst", ".tar.gz", ".tar"] {
        if let Some(stripped) = name.to_ascii_lowercase().strip_suffix(double) {
            return name[..stripped.len()].to_owned();
        }
    }
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or(name)
}
