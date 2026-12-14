//! Writes one PDF in another format. Each format is made by an external tool that
//! runs as a child process and is killed when the job is cancelled:
//! Ghostscript (PS, PDF), pdftotext (plain text), and LibreOffice (Word, OpenDocument,
//! RTF, HTML, PowerPoint). Excel is built from the text layout as CSV, then LibreOffice
//! converts the CSV, because LibreOffice cannot open a PDF as a spreadsheet.

use anybento_core::{JobContext, OpError, OpResult};
use anybento_file_manager::TempWorkspace;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

/// How a format is written.
enum Route {
    /// Ghostscript writes the file directly. The value is its output device.
    Ghostscript(&'static str),
    /// pdftotext writes the file directly.
    Text,
    /// LibreOffice converts the PDF. `reader` makes Writer open the PDF as text.
    LibreOffice { reader: bool },
    /// pdftotext keeps the column layout, then LibreOffice converts the CSV.
    Spreadsheet,
}

/// The file extension and the route for each output format value.
fn plan(format: &str) -> OpResult<(&'static str, Route)> {
    Ok(match format {
        "doc" => ("doc", Route::LibreOffice { reader: true }),
        "docx" | "word" => ("docx", Route::LibreOffice { reader: true }),
        "odt" => ("odt", Route::LibreOffice { reader: true }),
        "rtf" => ("rtf", Route::LibreOffice { reader: true }),
        "html" => ("html", Route::LibreOffice { reader: true }),
        "ppt" => ("ppt", Route::LibreOffice { reader: false }),
        "pptx" => ("pptx", Route::LibreOffice { reader: false }),
        "xls" => ("xls", Route::Spreadsheet),
        "xlsx" | "excel" => ("xlsx", Route::Spreadsheet),
        "ps" => ("ps", Route::Ghostscript("ps2write")),
        "pdf" => ("pdf", Route::Ghostscript("pdfwrite")),
        "txt" | "text" => ("txt", Route::Text),
        other => {
            return Err(OpError::InvalidInput(format!(
                "unsupported output format: {other}"
            )))
        }
    })
}

/// The file extension a format is written with.
pub fn extension(format: &str) -> OpResult<&'static str> {
    Ok(plan(format)?.0)
}

/// Converts `input` and writes the result to `out`.
/// `password` opens a password-protected PDF; "" when the PDF is not protected.
pub fn convert(
    ctx: &JobContext,
    input: &Path,
    format: &str,
    out: &Path,
    password: &str,
) -> OpResult<()> {
    // Every tool reads an unprotected copy. The copy keeps the input's file name, since
    // LibreOffice names its output after it.
    let unlocked = TempWorkspace::new()?;
    let source = if password.is_empty() {
        input.to_path_buf()
    } else {
        let name = input.file_name().unwrap_or(OsStr::new("document.pdf"));
        let path = unlocked.path().join("source").join(name);
        fs::create_dir_all(path.parent().unwrap_or(unlocked.path()))?;
        unlock(ctx, input, password, &path)?;
        path
    };
    let (extension, route) = plan(format)?;
    ctx.report(5.0, "convert", format!("Writing {}", extension.to_uppercase()));
    match route {
        Route::Ghostscript(device) => {
            let mut output = OsString::from("-sOutputFile=");
            output.push(out);
            let args = vec![
                OsString::from("-q"),
                OsString::from("-dNOPAUSE"),
                OsString::from("-dBATCH"),
                OsString::from("-dSAFER"),
                OsString::from(format!("-sDEVICE={device}")),
                output,
                (&source).into(),
            ];
            run_tool(ctx, "gs", args)?;
        }
        Route::Text => {
            run_tool(ctx, "pdftotext", vec![(&source).into(), out.into()])?;
        }
        Route::LibreOffice { reader } => {
            let work = TempWorkspace::new()?;
            let filter = if reader {
                vec![OsString::from("--infilter=writer_pdf_import")]
            } else {
                Vec::new()
            };
            let produced = work.path().join(stem_with(input, extension));
            office(ctx, &work, &filter, &source, extension)?;
            move_result(&produced, out)?;
        }
        Route::Spreadsheet => {
            let work = TempWorkspace::new()?;
            let text = work.path().join("layout.txt");
            run_tool(
                ctx,
                "pdftotext",
                vec![OsString::from("-layout"), (&source).into(), (&text).into()],
            )?;
            let csv = work.path().join(stem_with(input, "csv"));
            fs::write(&csv, layout_to_csv(&fs::read_to_string(&text)?))?;
            ctx.report(60.0, "convert", "Writing spreadsheet");
            let produced = work.path().join(stem_with(input, extension));
            office(ctx, &work, &[], &csv, extension)?;
            move_result(&produced, out)?;
        }
    }
    ctx.report(100.0, "convert", "Written");
    Ok(())
}

/// Converts any document LibreOffice can open to `extension`, writing it to `out`.
/// The input is opened as the document it is, not as a PDF.
pub fn libreoffice_to(ctx: &JobContext, input: &Path, extension: &str, out: &Path) -> OpResult<()> {
    ctx.report(5.0, "convert", format!("Writing {}", extension.to_uppercase()));
    let work = TempWorkspace::new()?;
    let produced = work.path().join(stem_with(input, extension));
    office(ctx, &work, &[], input, extension)?;
    move_result(&produced, out)?;
    ctx.report(100.0, "convert", "Written");
    Ok(())
}

/// Writes an unprotected copy of a password-protected PDF with Ghostscript.
fn unlock(ctx: &JobContext, input: &Path, password: &str, out: &Path) -> OpResult<()> {
    let mut pass = OsString::from("-sPDFPassword=");
    pass.push(password);
    let mut output = OsString::from("-sOutputFile=");
    output.push(out);
    let args = vec![
        OsString::from("-q"),
        OsString::from("-dNOPAUSE"),
        OsString::from("-dBATCH"),
        OsString::from("-dSAFER"),
        OsString::from("-sDEVICE=pdfwrite"),
        pass,
        output,
        input.into(),
    ];
    match run_tool(ctx, "gs", args) {
        // Ghostscript reports a wrong or missing password as a failure; its own message is not useful.
        Err(OpError::Engine(_)) => Err(OpError::InvalidInput(
            "the PDF could not be opened; check the password".into(),
        )),
        other => other,
    }
}

/// Refits every page of a PDF to `width` x `height` points, scaling the content to fit.
pub fn fit_pages(ctx: &JobContext, input: &Path, out: &Path, size: (f64, f64)) -> OpResult<()> {
    let mut output = OsString::from("-sOutputFile=");
    output.push(out);
    let args = vec![
        OsString::from("-q"),
        OsString::from("-dNOPAUSE"),
        OsString::from("-dBATCH"),
        OsString::from("-dSAFER"),
        OsString::from("-sDEVICE=pdfwrite"),
        OsString::from("-dFIXEDMEDIA"),
        OsString::from("-dPDFFitPage"),
        OsString::from(format!("-dDEVICEWIDTHPOINTS={}", size.0)),
        OsString::from(format!("-dDEVICEHEIGHTPOINTS={}", size.1)),
        output,
        input.into(),
    ];
    run_tool(ctx, "gs", args)
}

/// Writes a smaller copy of a PDF. `setting` is a Ghostscript PDFSETTINGS preset,
/// or None to copy the file unchanged.
pub fn compress(ctx: &JobContext, input: &Path, setting: Option<&str>, out: &Path) -> OpResult<()> {
    let Some(setting) = setting else {
        ctx.report(5.0, "compress", "Copying without compression");
        fs::copy(input, out)?;
        ctx.report(100.0, "compress", "Written");
        return Ok(());
    };
    ctx.report(5.0, "compress", "Compressing");
    let mut output = OsString::from("-sOutputFile=");
    output.push(out);
    let args = vec![
        OsString::from("-q"),
        OsString::from("-dNOPAUSE"),
        OsString::from("-dBATCH"),
        OsString::from("-dSAFER"),
        OsString::from("-sDEVICE=pdfwrite"),
        OsString::from(format!("-dPDFSETTINGS=/{setting}")),
        output,
        input.into(),
    ];
    run_tool(ctx, "gs", args)?;
    ctx.report(100.0, "compress", "Written");
    Ok(())
}

/// `input`'s file stem with a new extension, as LibreOffice names its output.
fn stem_with(input: &Path, extension: &str) -> String {
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("{stem}.{extension}")
}

/// Runs LibreOffice headless, writing into the job's work folder. Each job uses its
/// own profile, so several conversions can run at once.
fn office(
    ctx: &JobContext,
    work: &TempWorkspace,
    extra: &[OsString],
    input: &Path,
    extension: &str,
) -> OpResult<()> {
    let mut profile = OsString::from("-env:UserInstallation=file://");
    profile.push(work.path().join("profile"));
    let mut args = vec![
        profile,
        OsString::from("--headless"),
        OsString::from("--norestore"),
    ];
    args.extend(extra.iter().cloned());
    args.push(OsString::from("--convert-to"));
    args.push(extension.into());
    args.push(OsString::from("--outdir"));
    args.push(work.path().into());
    args.push(input.into());
    run_tool(ctx, "soffice", args)
}

fn move_result(produced: &Path, out: &Path) -> OpResult<()> {
    if !produced.is_file() {
        return Err(OpError::Engine(
            "the converter finished without writing a file".into(),
        ));
    }
    fs::copy(produced, out)?;
    Ok(())
}

/// Runs one tool and waits for it, killing it if the job is cancelled.
/// `tool` is the program name, used in the message when it is not installed.
fn run_tool(ctx: &JobContext, tool: &'static str, args: Vec<OsString>) -> OpResult<()> {
    let mut child = Command::new(tool)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| match e.kind() {
            ErrorKind::NotFound => OpError::ToolMissing(tool),
            _ => e.into(),
        })?;

    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| OpError::Engine(format!("no stderr from {tool}")))?;
    let reader = thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });

    loop {
        if let Some(status) = child.try_wait()? {
            let text = reader.join().unwrap_or_default();
            ctx.cancel.check()?;
            if status.success() {
                return Ok(());
            }
            let last = text.lines().rev().find(|l| !l.trim().is_empty());
            return Err(OpError::Engine(match last {
                Some(line) => format!("{tool} failed: {}", line.trim()),
                None => format!("{tool} failed"),
            }));
        }
        if ctx.cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(OpError::Cancelled);
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// Turns pdftotext layout output into CSV: columns are split where two or more
/// spaces separate them, pages (form feeds) and blank lines are skipped.
fn layout_to_csv(text: &str) -> String {
    let mut out = String::new();
    for line in text.split(['\n', '\u{c}']) {
        let cells: Vec<&str> = split_columns(line);
        if cells.is_empty() {
            continue;
        }
        let row: Vec<String> = cells.iter().map(|c| csv_cell(c)).collect();
        out.push_str(&row.join(","));
        out.push('\n');
    }
    out
}

/// Splits a line at runs of two or more spaces and drops empty cells.
fn split_columns(line: &str) -> Vec<&str> {
    let mut cells = Vec::new();
    let mut rest = line;
    loop {
        match rest.find("  ") {
            Some(at) => {
                let cell = rest[..at].trim();
                if !cell.is_empty() {
                    cells.push(cell);
                }
                rest = rest[at..].trim_start();
            }
            None => {
                let cell = rest.trim();
                if !cell.is_empty() {
                    cells.push(cell);
                }
                break;
            }
        }
    }
    cells
}

/// Quotes a CSV cell when it holds a comma, a quote or a line break.
fn csv_cell(cell: &str) -> String {
    if cell.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", cell.replace('"', "\"\""))
    } else {
        cell.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::{csv_cell, layout_to_csv, split_columns};

    #[test]
    fn columns_split_at_double_spaces() {
        assert_eq!(
            split_columns("Name    Qty   Price 2"),
            vec!["Name", "Qty", "Price 2"]
        );
        assert!(split_columns("   ").is_empty());
    }

    #[test]
    fn csv_quotes_only_when_needed() {
        assert_eq!(csv_cell("plain"), "plain");
        assert_eq!(csv_cell("a,b"), "\"a,b\"");
        assert_eq!(csv_cell("say \"hi\""), "\"say \"\"hi\"\"\"");
    }

    #[test]
    fn pages_and_blank_lines_are_skipped() {
        assert_eq!(layout_to_csv("a  b\n\n\u{c}c  d\n"), "a,b\nc,d\n");
    }
}
