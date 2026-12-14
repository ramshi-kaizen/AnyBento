//! Documents Converter: writes a Word, OpenDocument, RTF, HTML or text file as
//! Word, HTML or PDF, using LibreOffice.

use anybento_core::{
    Condition, InputSpec, JobContext, OpError, OpResult, Operation, OperationDescriptor,
    OperationRequest, ParamKind, ParamSpec, SelectOption, Tone,
};
use anybento_file_manager::TempWorkspace;
use anybento_file_manager::{reserve_file, stem_of, validate_inputs};
use std::path::PathBuf;

const INPUT_EXTENSIONS: &[&str] = &["doc", "docx", "odt", "rtf", "txt", "html"];

/// Output formats, in the order of the design reference: (value, label).
const FORMATS: &[(&str, &str)] = &[
    ("doc", "DOC"),
    ("docx", "DOCX"),
    ("html", "HTML"),
    ("pdf", "PDF"),
    ("word", "WORD"),
];

/// Paper sizes in points, portrait: (width, height).
const PAPER_SIZES: &[(&str, &str, (f64, f64))] = &[
    ("a4", "A4", (595.0, 842.0)),
    ("a3", "A3", (842.0, 1191.0)),
    ("a2", "A2", (1191.0, 1684.0)),
    ("letter", "Letter", (612.0, 792.0)),
    ("legal", "Legal", (612.0, 1008.0)),
];

/// Page sizes: (value, label). "auto" keeps the size the document already has.
const PAGE_SIZES: &[(&str, &str)] = &[
    ("auto", "Auto (keep document size)"),
    ("a4", "A4"),
    ("a3", "A3"),
    ("a2", "A2"),
    ("letter", "Letter"),
    ("legal", "Legal"),
];

/// Orientations: (value, label). "auto" keeps the orientation the page already has.
const ORIENTATIONS: &[(&str, &str)] = &[
    ("auto", "Auto"),
    ("portrait", "Portrait"),
    ("landscape", "Landscape"),
];

pub struct DocumentsConverter;

fn select(key: &str, label: &str, default: &str, options: &[(&str, &str)]) -> ParamSpec {
    ParamSpec {
        key: key.into(),
        visible_when: vec![Condition {
            key: "format".into(),
            value: "pdf".into(),
        }],
        help: None,
        label: label.into(),
        kind: ParamKind::Select {
            default: default.into(),
            options: options
                .iter()
                .map(|(value, label)| SelectOption {
                    value: (*value).into(),
                    label: (*label).into(),
                })
                .collect(),
        },
    }
}

/// The page size in points for the chosen size and orientation, or None to keep the
/// document's own pages. Orientation alone starts from A4.
fn page_box(page_size: &str, orientation: &str) -> OpResult<Option<(f64, f64)>> {
    if page_size == "auto" && orientation == "auto" {
        return Ok(None);
    }
    let base = match page_size {
        "auto" => PAPER_SIZES[0].2,
        other => PAPER_SIZES
            .iter()
            .find(|(value, _, _)| *value == other)
            .map(|(_, _, size)| *size)
            .ok_or_else(|| OpError::InvalidInput(format!("unsupported page size: {other}")))?,
    };
    let (short, long) = (base.0.min(base.1), base.0.max(base.1));
    Ok(Some(match orientation {
        "landscape" => (long, short),
        "portrait" => (short, long),
        _ => base,
    }))
}

/// The file extension for each output format value.
fn extension_of(format: &str) -> OpResult<&'static str> {
    Ok(match format {
        "doc" => "doc",
        "docx" | "word" => "docx",
        "html" => "html",
        "pdf" => "pdf",
        other => {
            return Err(OpError::InvalidInput(format!(
                "unsupported output format: {other}"
            )))
        }
    })
}

impl Operation for DocumentsConverter {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "documents.convert".into(),
            label: "Documents Converter".into(),
            group: "Documents".into(),
            icon: "file-down".into(),
            tone: Tone::Accent,
            input: InputSpec {
                label: "Documents".into(),
                extensions: INPUT_EXTENSIONS.iter().map(|s| (*s).into()).collect(),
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
                select("page_size", "Page size", "auto", PAGE_SIZES),
                select("orientation", "Page Orientation", "auto", ORIENTATIONS),
            ],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        validate_inputs(&req.inputs, INPUT_EXTENSIONS, None)?;
        let input = req.single_input()?;
        let format = req.text("format", "docx");
        let extension = extension_of(&format)?;
        let out = reserve_file(
            &req.output_folder_for(input),
            &stem_of(input),
            "converted",
            extension,
        )?;
        let page = page_box(
            &req.text("page_size", "auto"),
            &req.text("orientation", "auto"),
        )?;
        match page {
            Some(size) if extension == "pdf" => {
                let work = TempWorkspace::new()?;
                let raw = work.path().join("converted.pdf");
                crate::convert::libreoffice_to(ctx, input, "pdf", &raw)?;
                crate::convert::fit_pages(ctx, &raw, out.path(), size)?;
            }
            _ => crate::convert::libreoffice_to(ctx, input, extension, out.path())?,
        }
        Ok(vec![out.commit()])
    }
}

#[cfg(test)]
mod tests {
    use super::page_box;

    #[test]
    fn page_box_follows_size_and_orientation() {
        assert_eq!(page_box("auto", "auto").unwrap(), None);
        assert_eq!(page_box("a4", "auto").unwrap(), Some((595.0, 842.0)));
        assert_eq!(page_box("a4", "landscape").unwrap(), Some((842.0, 595.0)));
        assert_eq!(page_box("letter", "portrait").unwrap(), Some((612.0, 792.0)));
        // Orientation alone starts from A4.
        assert_eq!(page_box("auto", "landscape").unwrap(), Some((842.0, 595.0)));
        assert!(page_box("tabloid", "auto").is_err());
    }
}
