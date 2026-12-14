//! Documents engine: the PDF Converter, which writes a PDF in other document formats.
//! The formats are made by external tools (see `convert`).

mod compress;
mod convert;
mod documents;

use anybento_core::{
    InputSpec, JobContext, OpResult, Operation, OperationDescriptor, OperationRequest, ParamKind,
    ParamSpec, SelectOption, Tone,
};
use anybento_file_manager::{reserve_file, stem_of, validate_inputs};
use std::path::PathBuf;
use std::sync::Arc;

/// Output formats, in the order of the design reference: (value, label).
const FORMATS: &[(&str, &str)] = &[
    ("doc", "DOC"),
    ("docx", "DOCX"),
    ("excel", "EXCEL"),
    ("html", "HTML"),
    ("odt", "ODT"),
    ("pdf", "PDF"),
    ("ppt", "PPT"),
    ("pptx", "PPTX"),
    ("ps", "PS"),
    ("rtf", "RTF"),
    ("text", "TEXT"),
    ("txt", "TXT"),
    ("word", "WORD"),
    ("xls", "XLS"),
    ("xlsx", "XLSX"),
];

pub fn operations() -> Vec<Arc<dyn Operation>> {
    vec![
        Arc::new(PdfConverter),
        Arc::new(documents::DocumentsConverter),
        Arc::new(compress::PdfCompressor),
    ]
}

// -------------------------------------------------------------- pdf.convert

struct PdfConverter;

impl Operation for PdfConverter {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "pdf.convert".into(),
            label: "PDF Converter".into(),
            group: "Documents".into(),
            icon: "file-down".into(),
            tone: Tone::Primary,
            input: InputSpec {
                label: "PDF".into(),
                extensions: vec!["pdf".into()],
                multiple: false,
            },
            params: vec![
                ParamSpec {
                    key: "format".into(),
                    visible_when: Vec::new(),
                    help: None,
                    label: "Convert to".into(),
                    kind: ParamKind::Select {
                        default: "docx".into(),
                        options: FORMATS
                            .iter()
                            .map(|(value, label)| SelectOption {
                                value: (*value).into(),
                                label: (*label).into(),
                            })
                            .collect(),
                    },
                },
                ParamSpec {
                    key: "password".into(),
                    visible_when: Vec::new(),
                    help: Some("Needed only for a password-protected PDF.".into()),
                    label: "Password (optional)".into(),
                    kind: ParamKind::Text {
                        default: String::new(),
                        placeholder: String::new(),
                    },
                },
            ],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        validate_inputs(&req.inputs, &["pdf"], Some("application/pdf"))?;
        let input = req.single_input()?;
        let format = req.text("format", "docx");
        let extension = convert::extension(&format)?;
        let out = reserve_file(
            &req.output_folder_for(input),
            &stem_of(input),
            "converted",
            extension,
        )?;
        let password = req.text("password", "");
        convert::convert(ctx, input, &format, out.path(), &password)?;
        Ok(vec![out.commit()])
    }
}
