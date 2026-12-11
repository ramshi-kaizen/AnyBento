//! Adapter for libvips through its `vips` command-line tool. When libvips is
//! not installed, callers fall back to the `image` crate.

use anybento_core::{OpError, OpResult};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Finds the `vips` executable. `ANYBENTO_VIPS` overrides the search on `PATH`.
pub fn locate() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("ANYBENTO_VIPS") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .map(|dir| dir.join("vips"))
        .find(|candidate| candidate.is_file())
}

pub fn is_available() -> bool {
    locate().is_some()
}

/// Resizes `input` to `width` pixels wide (aspect ratio kept) and writes `output`.
/// JPEG and WebP outputs get the requested quality.
pub fn resize_width(input: &Path, output: &Path, width: u32, quality: u8) -> OpResult<()> {
    let vips = locate().ok_or(OpError::ToolMissing("vips"))?;
    let ext = output
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let target = if matches!(ext.as_str(), "jpg" | "jpeg" | "webp") {
        format!("{}[Q={quality}]", output.display())
    } else {
        output.display().to_string()
    };
    let result = Command::new(vips)
        .arg("thumbnail")
        .arg(input)
        .arg(target)
        .arg(width.to_string())
        .stdin(Stdio::null())
        .output()?;
    if result.status.success() {
        Ok(())
    } else {
        Err(OpError::Engine(format!(
            "libvips failed: {}",
            String::from_utf8_lossy(&result.stderr).trim()
        )))
    }
}
