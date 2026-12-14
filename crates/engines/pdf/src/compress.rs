//! PDF Compressor: makes a PDF smaller by lowering the resolution of its images.
//! The levels are Ghostscript's PDFSETTINGS presets.

use anybento_core::{
    InputSpec, JobContext, OpResult, Operation, OperationDescriptor, OperationRequest, ParamKind,
    ParamSpec, SelectOption, Tone,
};
use anybento_file_manager::{reserve_file, stem_of, validate_inputs};
use std::path::PathBuf;

/// Compression levels: (value, label, Ghostscript preset). "none" copies the file.
const LEVELS: &[(&str, &str, Option<&str>)] = &[
    ("none", "No Compression", None),
    ("high", "High (average quality)", Some("screen")),
    ("medium", "Medium (good quality)", Some("ebook")),
    ("low", "Low (best quality)", Some("printer")),
];

pub struct PdfCompressor;

impl Operation for PdfCompressor {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "pdf.compress".into(),
            label: "PDF Compressor".into(),
            group: "Documents".into(),
            icon: "maximize-2".into(),
            tone: Tone::Accent,
            input: InputSpec {
                label: "PDF".into(),
                extensions: vec!["pdf".into()],
                multiple: false,
            },
            params: vec![ParamSpec {
                key: "level".into(),
                visible_when: Vec::new(),
                help: None,
                label: "Compression level".into(),
                kind: ParamKind::Select {
                    default: "medium".into(),
                    options: LEVELS
                        .iter()
                        .map(|(value, label, _)| SelectOption {
                            value: (*value).into(),
                            label: (*label).into(),
                        })
                        .collect(),
                },
            }],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        validate_inputs(&req.inputs, &["pdf"], Some("application/pdf"))?;
        let input = req.single_input()?;
        let level = req.text("level", "medium");
        let setting = LEVELS
            .iter()
            .find(|(value, _, _)| *value == level)
            .map(|(_, _, setting)| *setting)
            .ok_or_else(|| {
                anybento_core::OpError::InvalidInput(format!("unsupported level: {level}"))
            })?;
        let out = reserve_file(&req.output_folder_for(input), &stem_of(input), "compressed", "pdf")?;
        crate::convert::compress(ctx, input, setting, out.path())?;
        Ok(vec![out.commit()])
    }
}
