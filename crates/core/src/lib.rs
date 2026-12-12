//! Shared types for ANYBENTO: the `Operation` trait, descriptors that the UI
//! renders from, requests, progress reporting, cancellation and errors.

use serde::Serialize;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
pub enum OpError {
    #[error("{0}")]
    InvalidInput(String),
    #[error("required tool `{0}` was not found; install it and try again")]
    ToolMissing(&'static str),
    #[error("{0}")]
    Engine(String),
    #[error("the job was cancelled")]
    Cancelled,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type OpResult<T> = Result<T, OpError>;

/// Cooperative cancellation flag shared between the job manager and a worker.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    /// Returns `Err(OpError::Cancelled)` once cancellation was requested.
    pub fn check(&self) -> OpResult<()> {
        if self.is_cancelled() {
            Err(OpError::Cancelled)
        } else {
            Ok(())
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub percent: f32,
    pub stage: String,
    pub message: String,
}

pub type ProgressFn = Arc<dyn Fn(Progress) + Send + Sync>;

/// Handed to every operation while it runs.
pub struct JobContext {
    pub cancel: CancelToken,
    progress: ProgressFn,
}

impl JobContext {
    pub fn new(cancel: CancelToken, progress: ProgressFn) -> Self {
        Self { cancel, progress }
    }

    pub fn report(&self, percent: f32, stage: &str, message: impl Into<String>) {
        (self.progress)(Progress {
            percent: percent.clamp(0.0, 100.0),
            stage: stage.to_owned(),
            message: message.into(),
        });
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SelectOption {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ParamKind {
    Number {
        default: f64,
        min: f64,
        max: f64,
        step: f64,
    },
    Text {
        default: String,
        placeholder: String,
    },
    Select {
        default: String,
        options: Vec<SelectOption>,
    },
    /// A number chosen with a slider and a number box.
    Slider {
        default: f64,
        min: f64,
        max: f64,
        step: f64,
        help: String,
    },
    /// A yes/no checkbox.
    Toggle { default: bool, help: String },
    /// A section title that groups the controls after it. It holds no value.
    Heading,
    /// A file chosen with a file dialog. The value is its path ("" when none).
    File {
        default: String,
        extensions: Vec<String>,
    },
}

/// Shows a parameter only when another parameter has a given value.
#[derive(Debug, Clone, Serialize)]
pub struct Condition {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ParamSpec {
    pub key: String,
    pub label: String,
    pub kind: ParamKind,
    /// Shown only when every condition holds. Empty means always shown.
    pub visible_when: Vec<Condition>,
    /// Extra text shown under the control.
    pub help: Option<String>,
}

/// How a tile is coloured, matching the design references.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    Primary,
    Accent,
    Neutral,
}

#[derive(Debug, Clone, Serialize)]
pub struct InputSpec {
    /// Label shown in the file dialog filter.
    pub label: String,
    pub extensions: Vec<String>,
    pub multiple: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct OperationDescriptor {
    pub id: String,
    pub label: String,
    /// Group heading the tile belongs to: Video, Audio, PDF, Archive, Photo, GIF.
    pub group: String,
    /// Key of the Lucide icon the UI shows on the tile.
    pub icon: String,
    pub tone: Tone,
    pub input: InputSpec,
    pub params: Vec<ParamSpec>,
}

/// Everything an operation needs to run. Built by the UI through Tauri commands.
#[derive(Debug, Clone, Default)]
pub struct OperationRequest {
    pub inputs: Vec<PathBuf>,
    pub output_dir: Option<PathBuf>,
    pub params: Map<String, Value>,
}

impl OperationRequest {
    pub fn number(&self, key: &str, default: f64) -> f64 {
        self.params
            .get(key)
            .and_then(|v| v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()))
            .unwrap_or(default)
    }

    pub fn flag(&self, key: &str, default: bool) -> bool {
        self.params
            .get(key)
            .and_then(Value::as_bool)
            .unwrap_or(default)
    }

    pub fn text(&self, key: &str, default: &str) -> String {
        self.params
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| default.to_owned())
    }

    /// The single input for single-file operations.
    pub fn single_input(&self) -> OpResult<&Path> {
        match self.inputs.as_slice() {
            [one] => Ok(one.as_path()),
            [] => Err(OpError::InvalidInput("choose a file first".into())),
            _ => Err(OpError::InvalidInput(
                "this operation takes exactly one file".into(),
            )),
        }
    }

    /// Output folder: the chosen folder, or the folder the input lives in.
    pub fn output_folder_for(&self, input: &Path) -> PathBuf {
        self.output_dir
            .clone()
            .or_else(|| input.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."))
    }
}

/// One user-facing operation. Implemented once per tile in the engine crates.
pub trait Operation: Send + Sync {
    fn descriptor(&self) -> OperationDescriptor;

    /// Runs the operation and returns the files it wrote.
    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>>;
}
