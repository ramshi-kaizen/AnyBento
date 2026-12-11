//! Archive engine: creates ZIP archives and extracts ZIP, TAR and TAR.ZSTD
//! files. Extraction refuses any entry whose path would leave the target folder.

use anybento_core::{
    InputSpec, JobContext, OpError, OpResult, Operation, OperationDescriptor, OperationRequest,
    ParamKind, ParamSpec, Tone,
};
use anybento_file_manager::{reserve_dir, reserve_file, stem_of, validate_inputs};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const ARCHIVE_EXTENSIONS: &[&str] = &["zip", "tar", "zst", "tzst"];

pub fn operations() -> Vec<Arc<dyn Operation>> {
    vec![Arc::new(Unzip), Arc::new(Archive)]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Zip,
    Tar,
    TarZstd,
}

fn format_of(path: &Path) -> OpResult<Format> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if name.ends_with(".zip") {
        Ok(Format::Zip)
    } else if name.ends_with(".tar.zst") || name.ends_with(".tzst") {
        Ok(Format::TarZstd)
    } else if name.ends_with(".tar") {
        Ok(Format::Tar)
    } else {
        Err(OpError::InvalidInput(format!(
            "{} is not a ZIP, TAR or TAR.ZST archive",
            path.display()
        )))
    }
}

fn unsafe_entry(name: &str) -> OpError {
    OpError::InvalidInput(format!("the archive contains an unsafe path: {name}"))
}

// -------------------------------------------------------------- archive.unzip

struct Unzip;

impl Operation for Unzip {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "archive.unzip".into(),
            label: "Unzip".into(),
            group: "Archive".into(),
            icon: "box".into(),
            tone: Tone::Accent,
            input: InputSpec {
                label: "Archives".into(),
                extensions: ARCHIVE_EXTENSIONS.iter().map(|s| (*s).into()).collect(),
                multiple: false,
            },
            params: vec![],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, ARCHIVE_EXTENSIONS, None)?;
        let format = format_of(input)?;
        let out = reserve_dir(&req.output_folder_for(input), &stem_of(input), "unzipped")?;
        match format {
            Format::Zip => extract_zip(input, out.path(), ctx)?,
            Format::Tar => extract_tar(File::open(input)?, out.path(), ctx)?,
            Format::TarZstd => {
                let decoder = zstd::stream::read::Decoder::new(File::open(input)?)?;
                extract_tar(decoder, out.path(), ctx)?
            }
        }
        ctx.report(100.0, "done", "Extracted");
        Ok(vec![out.commit()])
    }
}

fn extract_zip(input: &Path, dest: &Path, ctx: &JobContext) -> OpResult<()> {
    let mut archive = zip::ZipArchive::new(BufReader::new(File::open(input)?))
        .map_err(|e| OpError::InvalidInput(format!("cannot read ZIP: {e}")))?;
    let total = archive.len();
    for index in 0..total {
        ctx.cancel.check()?;
        let mut entry = archive
            .by_index(index)
            .map_err(|e| OpError::Engine(format!("cannot read ZIP entry: {e}")))?;
        let relative = entry
            .enclosed_name()
            .ok_or_else(|| unsafe_entry(entry.name()))?;
        let target = dest.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut file = File::create(&target)?;
            io::copy(&mut entry, &mut file)?;
        }
        ctx.report(
            5.0 + 90.0 * (index + 1) as f32 / total as f32,
            "extract",
            format!("{} of {total} entries", index + 1),
        );
    }
    Ok(())
}

fn extract_tar(reader: impl io::Read, dest: &Path, ctx: &JobContext) -> OpResult<()> {
    let mut archive = tar::Archive::new(reader);
    for entry in archive.entries()? {
        ctx.cancel.check()?;
        let mut entry = entry?;
        let name = entry.path()?.to_string_lossy().into_owned();
        // `unpack_in` returns false when the path would escape `dest`.
        if !entry.unpack_in(dest)? {
            return Err(unsafe_entry(&name));
        }
        ctx.report(50.0, "extract", format!("Extracted {name}"));
    }
    Ok(())
}

// ------------------------------------------------------------- archive.archive

struct Archive;

impl Operation for Archive {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "archive.archive".into(),
            label: "Archive".into(),
            group: "Archive".into(),
            icon: "archive".into(),
            tone: Tone::Accent,
            input: InputSpec {
                label: "Files".into(),
                extensions: vec![],
                multiple: true,
            },
            params: vec![ParamSpec {
                key: "name".into(),
                visible_when: Vec::new(),
                help: None,
                label: "Archive name".into(),
                kind: ParamKind::Text {
                    default: "archive".into(),
                    placeholder: "archive".into(),
                },
            }],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        if req.inputs.is_empty() {
            return Err(OpError::InvalidInput("choose at least one file".into()));
        }
        let mut seen = HashSet::new();
        for path in &req.inputs {
            if !path.is_file() {
                return Err(OpError::InvalidInput(format!(
                    "not a file: {}",
                    path.display()
                )));
            }
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if !seen.insert(name.clone()) {
                return Err(OpError::InvalidInput(format!(
                    "two inputs are named {name}; rename one first"
                )));
            }
        }

        let first = &req.inputs[0];
        let name = req.text("name", "archive");
        let out = reserve_file(&req.output_folder_for(first), &name, "", "zip")?;
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let mut writer = zip::ZipWriter::new(io::BufWriter::new(File::create(out.path())?));

        let total = req.inputs.len();
        for (index, path) in req.inputs.iter().enumerate() {
            ctx.cancel.check()?;
            let entry_name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            writer
                .start_file(entry_name.as_str(), options)
                .map_err(|e| OpError::Engine(format!("cannot add {entry_name}: {e}")))?;
            io::copy(&mut File::open(path)?, &mut writer)?;
            ctx.report(
                5.0 + 90.0 * (index + 1) as f32 / total as f32,
                "archive",
                format!("Added {entry_name}"),
            );
        }
        let mut buffered = writer
            .finish()
            .map_err(|e| OpError::Engine(format!("cannot finish ZIP: {e}")))?;
        io::Write::flush(&mut buffered)?;
        ctx.report(100.0, "done", "Archive written");
        Ok(vec![out.commit()])
    }
}
