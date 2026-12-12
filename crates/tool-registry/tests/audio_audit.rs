//! Audit of every Audio option. Runs each operation with each option value on real
//! sample files and collects every problem, so one run reports them all.

use anybento_core::{CancelToken, JobContext, OperationRequest, Progress};
use anybento_file_manager::TempWorkspace;
use anybento_tool_registry::default_registry;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

fn ffmpeg(args: &[&str]) {
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(args)
        .status()
        .expect("ffmpeg runs");
    assert!(status.success(), "ffmpeg failed: {args:?}");
}

fn p(dir: &Path, name: &str) -> String {
    dir.join(name).to_str().unwrap().to_string()
}

/// Sample inputs in every format the Audio tools accept.
fn make_samples(dir: &Path) {
    ffmpeg(&["-f", "lavfi", "-i", "sine=duration=2", &p(dir, "a.wav")]);
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=880:duration=1",
        &p(dir, "b.wav"),
    ]);
    ffmpeg(&["-i", &p(dir, "a.wav"), "-b:a", "192k", &p(dir, "a.mp3")]);
    ffmpeg(&["-i", &p(dir, "a.wav"), "-c:a", "aac", &p(dir, "a.m4a")]);
    ffmpeg(&["-i", &p(dir, "a.wav"), "-c:a", "flac", &p(dir, "a.flac")]);
    ffmpeg(&[
        "-i",
        &p(dir, "a.wav"),
        "-c:a",
        "libvorbis",
        &p(dir, "a.ogg"),
    ]);
    ffmpeg(&[
        "-i",
        &p(dir, "a.wav"),
        "-c:a",
        "aac",
        "-f",
        "adts",
        &p(dir, "a.aac"),
    ]);
}

fn ffmpeg_has_encoder(name: &str) -> bool {
    Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains(name))
        .unwrap_or(false)
}

struct Audit {
    ok: Vec<String>,
    problems: Vec<String>,
}

impl Audit {
    fn new() -> Self {
        Self {
            ok: Vec::new(),
            problems: Vec::new(),
        }
    }

    /// Runs one operation and records the outcome under `label`.
    fn run(
        &mut self,
        label: &str,
        id: &str,
        inputs: &[PathBuf],
        out: &Path,
        params: Value,
    ) -> Option<Vec<PathBuf>> {
        let registry = default_registry();
        let op = registry.get(id).expect("registered");
        let ctx = JobContext::new(CancelToken::new(), Arc::new(|_: Progress| {}));
        let req = OperationRequest {
            inputs: inputs.to_vec(),
            output_dir: Some(out.to_path_buf()),
            params: params.as_object().cloned().unwrap_or_default(),
        };
        match op.run(&req, &ctx) {
            Ok(outputs) => {
                let empty = outputs
                    .iter()
                    .find(|o| o.is_file() && fs::metadata(o).map(|m| m.len() == 0).unwrap_or(true));
                if let Some(e) = empty {
                    self.problems
                        .push(format!("{label}: wrote an empty file {}", e.display()));
                    return None;
                }
                self.ok.push(label.to_string());
                Some(outputs)
            }
            Err(e) => {
                self.problems.push(format!("{label}: {e}"));
                None
            }
        }
    }

    /// Records an option that must be refused, with a clear message.
    fn expect_refused(
        &mut self,
        label: &str,
        id: &str,
        inputs: &[PathBuf],
        out: &Path,
        params: Value,
    ) {
        let registry = default_registry();
        let op = registry.get(id).expect("registered");
        let ctx = JobContext::new(CancelToken::new(), Arc::new(|_: Progress| {}));
        let req = OperationRequest {
            inputs: inputs.to_vec(),
            output_dir: Some(out.to_path_buf()),
            params: params.as_object().cloned().unwrap_or_default(),
        };
        match op.run(&req, &ctx) {
            Ok(_) => self
                .problems
                .push(format!("{label}: should have been refused but ran")),
            Err(e) => self.ok.push(format!("{label} (refused: {e})")),
        }
    }

    fn finish(self) {
        println!(
            "\n== audio audit: {} passed, {} problems ==",
            self.ok.len(),
            self.problems.len()
        );
        for line in &self.problems {
            println!("PROBLEM  {line}");
        }
        assert!(
            self.problems.is_empty(),
            "{} audio problems (see list above)",
            self.problems.len()
        );
    }
}

#[test]
fn audio_audit_all_options() {
    if Command::new("ffmpeg").arg("-version").output().is_err() {
        eprintln!("skipping: ffmpeg not installed");
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    let d = ws.path();
    make_samples(d);
    let wav = vec![d.join("a.wav")];
    let mp3 = vec![d.join("a.mp3")];
    let two_wavs = vec![d.join("a.wav"), d.join("b.wav")];
    let mut audit = Audit::new();

    // ---- Convert: every output format, with its codec choices.
    // The codec choices each format offers. Every other choice must be refused.
    let allowed: &[(&str, &[&str])] = &[
        ("aac", &["auto"]),
        ("aiff", &["auto", "pcm_s16le"]),
        ("alac", &["auto"]),
        ("amr", &["auto"]),
        ("flac", &["auto"]),
        ("m4a", &["auto"]),
        ("mp3", &["auto", "mp3"]),
        ("ogg", &["auto"]),
        (
            "wav",
            &[
                "auto",
                "pcm_s16le",
                "pcm_s24le",
                "pcm_s32le",
                "ac3",
                "mp3",
                "copy",
            ],
        ),
        (
            "wma",
            &["auto", "pcm_s16le", "pcm_s24le", "pcm_s32le", "ac3", "mp3"],
        ),
    ];
    let codecs = [
        "auto",
        "pcm_s24le",
        "pcm_s16le",
        "pcm_s32le",
        "ac3",
        "mp3",
        "copy",
    ];
    for (format, ok_codecs) in allowed {
        for codec in codecs {
            let label = format!("convert {format} / codec {codec}");
            let params = json!({ "format": format, "codec": codec });
            if !ok_codecs.contains(&codec) {
                audit.expect_refused(
                    &format!("{label} refused"),
                    "audio.convert",
                    &wav,
                    d,
                    params,
                );
            } else if *format == "amr" && !ffmpeg_has_encoder("libopencore_amrnb") {
                // This FFmpeg build cannot write AMR; the clear message is the correct result.
                audit.expect_refused(&label, "audio.convert", &wav, d, params);
            } else {
                audit.run(&label, "audio.convert", &wav, d, params);
            }
        }
    }
    // Convert from every input type to MP3.
    for input in ["a.mp3", "a.m4a", "a.aac", "a.flac", "a.ogg"] {
        audit.run(
            &format!("convert from {input}"),
            "audio.convert",
            &[d.join(input)],
            d,
            json!({ "format": "mp3" }),
        );
    }

    // ---- Convert: volume, fades and reverse, alone and together.
    for volume in [0, 50, 100, 200] {
        audit.run(
            &format!("convert volume {volume}%"),
            "audio.convert",
            &wav,
            d,
            json!({ "format": "mp3", "volume": volume }),
        );
    }
    for (fade_in, fade_out, reverse) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
        (true, true, true),
    ] {
        audit.run(
            &format!("convert fade_in={fade_in} fade_out={fade_out} reverse={reverse}"),
            "audio.convert",
            &wav,
            d,
            json!({ "format": "mp3", "volume": 150, "fade_in": fade_in, "fade_out": fade_out, "reverse": reverse }),
        );
    }
    audit.run(
        "convert effects on MP3 input",
        "audio.convert",
        &mp3,
        d,
        json!({ "format": "wav", "volume": 80, "fade_out": true }),
    );
    audit.expect_refused(
        "convert copy with volume refused",
        "audio.convert",
        &wav,
        d,
        json!({ "format": "wav", "codec": "copy", "volume": 50 }),
    );
    audit.expect_refused(
        "convert copy with fade refused",
        "audio.convert",
        &wav,
        d,
        json!({ "format": "mp3", "codec": "copy", "fade_in": true }),
    );

    // ---- Change Pitch: slider ends, centre, and each output format.
    for pitch in [-100, -50, 0, 50, 100] {
        audit.run(
            &format!("pitch {pitch}%"),
            "audio.pitch",
            &wav,
            d,
            json!({ "format": "mp3", "pitch": pitch }),
        );
    }
    audit.run(
        "pitch from MP3 to WAV",
        "audio.pitch",
        &mp3,
        d,
        json!({ "format": "wav", "pitch": 25 }),
    );
    audit.run(
        "pitch out of range is clamped",
        "audio.pitch",
        &wav,
        d,
        json!({ "format": "mp3", "pitch": 500 }),
    );
    for format in [
        "aac", "aiff", "alac", "flac", "m4a", "ogg", "wav", "wma", "mp3",
    ] {
        audit.run(
            &format!("pitch to {format}"),
            "audio.pitch",
            &wav,
            d,
            json!({ "format": format, "pitch": 10 }),
        );
    }

    // ---- Change Speed: slider ends, 1x, and each output format.
    for speed in [0.5, 1.0, 1.5, 2.0, 3.0] {
        audit.run(
            &format!("speed {speed}x"),
            "audio.speed",
            &wav,
            d,
            json!({ "format": "mp3", "speed": speed }),
        );
    }
    audit.run(
        "speed from MP3 to WAV",
        "audio.speed",
        &mp3,
        d,
        json!({ "format": "wav", "speed": 2.0 }),
    );
    audit.run(
        "speed out of range is clamped",
        "audio.speed",
        &wav,
        d,
        json!({ "format": "mp3", "speed": 10.0 }),
    );
    for format in [
        "aac", "aiff", "alac", "flac", "m4a", "ogg", "wav", "wma", "mp3",
    ] {
        audit.run(
            &format!("speed to {format}"),
            "audio.speed",
            &wav,
            d,
            json!({ "format": format, "speed": 1.5 }),
        );
    }

    // ---- Omit: removes the selection, keeps head and tail.
    for (name, params) in [
        ("middle", json!({ "start": "0.5", "end": "1.5" })),
        ("from start", json!({ "start": "0", "end": "0.5" })),
        ("to end", json!({ "start": "1.5", "end": "" })),
        ("end past length", json!({ "start": "1", "end": "99" })),
    ] {
        audit.run(&format!("omit {name}"), "audio.omit", &wav, d, params);
    }
    for format in ["mp3", "m4a", "flac", "ogg", "aac"] {
        audit.run(
            &format!("omit from a.{format} input"),
            "audio.omit",
            &[d.join(format!("a.{format}"))],
            d,
            json!({ "start": "0.5", "end": "1.0" }),
        );
    }
    audit.expect_refused(
        "omit whole file refused",
        "audio.omit",
        &wav,
        d,
        json!({ "start": "0", "end": "" }),
    );
    audit.expect_refused(
        "omit end before start refused",
        "audio.omit",
        &wav,
        d,
        json!({ "start": "1.5", "end": "0.5" }),
    );

    // ---- Trim.
    let trims = [
        ("whole file", json!({ "start": "0", "end": "" })),
        ("middle", json!({ "start": "0.5", "end": "1.5" })),
        (
            "clock format",
            json!({ "start": "00:00:00.5", "end": "00:00:01.5" }),
        ),
        ("end past length", json!({ "start": "1", "end": "99" })),
        ("start only", json!({ "start": "1", "end": "" })),
    ];
    for (name, params) in trims {
        audit.run(&format!("trim {name}"), "audio.trim", &wav, d, params);
    }
    audit.run(
        "trim MP3 input",
        "audio.trim",
        &mp3,
        d,
        json!({ "start": "0.2", "end": "1" }),
    );
    audit.expect_refused(
        "trim end before start",
        "audio.trim",
        &wav,
        d,
        json!({ "start": "1.5", "end": "0.5" }),
    );
    audit.expect_refused(
        "trim start after length",
        "audio.trim",
        &wav,
        d,
        json!({ "start": "5", "end": "" }),
    );
    audit.expect_refused(
        "trim non-time text",
        "audio.trim",
        &wav,
        d,
        json!({ "start": "abc", "end": "1" }),
    );
    audit.expect_refused(
        "trim negative time",
        "audio.trim",
        &wav,
        d,
        json!({ "start": "-1", "end": "1" }),
    );

    // ---- Merge: formats, selections and errors.
    for format in ["mp3", "m4a", "wav", "flac", "ogg"] {
        audit.run(
            &format!("merge to {format}"),
            "audio.concat",
            &two_wavs,
            d,
            json!({ "format": format }),
        );
    }
    audit.run(
        "merge with no selections",
        "audio.concat",
        &two_wavs,
        d,
        json!({ "format": "wav", "ranges": "" }),
    );
    audit.run(
        "merge with one selection",
        "audio.concat",
        &two_wavs,
        d,
        json!({ "format": "wav", "ranges": "[{\"start\":0.2,\"end\":1.2},null]" }),
    );
    audit.run(
        "merge selection past length",
        "audio.concat",
        &two_wavs,
        d,
        json!({ "format": "wav", "ranges": "[{\"start\":0.5,\"end\":50},{\"start\":0,\"end\":0.5}]" }),
    );
    audit.run(
        "merge MP3 and WAV",
        "audio.concat",
        &[d.join("a.mp3"), d.join("b.wav")],
        d,
        json!({ "format": "mp3" }),
    );
    audit.expect_refused(
        "merge one file",
        "audio.concat",
        &wav,
        d,
        json!({ "format": "mp3" }),
    );
    audit.expect_refused(
        "merge empty selection",
        "audio.concat",
        &two_wavs,
        d,
        json!({ "format": "wav", "ranges": "[{\"start\":1.5,\"end\":0.5},null]" }),
    );
    audit.expect_refused(
        "merge selection count mismatch",
        "audio.concat",
        &two_wavs,
        d,
        json!({ "format": "wav", "ranges": "[null]" }),
    );
    audit.expect_refused(
        "merge broken selection data",
        "audio.concat",
        &two_wavs,
        d,
        json!({ "format": "wav", "ranges": "[oops" }),
    );

    // ---- Compressor: MP3 targets.
    for percentage in [0, 10, 40, 100] {
        audit.run(
            &format!("compressor MP3 {percentage}%"),
            "audio.compress",
            &mp3,
            d,
            json!({ "input_type": "mp3", "method": "percentage", "percentage": percentage }),
        );
    }
    for size in ["0.02", "0.5", "10240"] {
        audit.run(
            &format!("compressor MP3 {size} MB"),
            "audio.compress",
            &mp3,
            d,
            json!({ "input_type": "mp3", "method": "size_mb", "size_mb": size }),
        );
    }
    for quality in ["high", "medium", "low"] {
        audit.run(
            &format!("compressor MP3 quality {quality}"),
            "audio.compress",
            &mp3,
            d,
            json!({ "input_type": "mp3", "method": "quality", "quality": quality }),
        );
    }
    audit.expect_refused(
        "compressor MP3 size above 10240 MB",
        "audio.compress",
        &mp3,
        d,
        json!({ "input_type": "mp3", "method": "size_mb", "size_mb": "20000" }),
    );
    audit.expect_refused(
        "compressor MP3 empty size",
        "audio.compress",
        &mp3,
        d,
        json!({ "input_type": "mp3", "method": "size_mb", "size_mb": "" }),
    );
    audit.expect_refused(
        "compressor MP3 file given as WAV type",
        "audio.compress",
        &wav,
        d,
        json!({ "input_type": "mp3", "method": "percentage", "percentage": 40 }),
    );
    // ---- Compressor: WAV levels.
    for level in ["low", "medium", "strong"] {
        audit.run(
            &format!("compressor WAV level {level}"),
            "audio.compress",
            &wav,
            d,
            json!({ "input_type": "wav", "level": level }),
        );
    }
    audit.expect_refused(
        "compressor WAV given as MP3 type",
        "audio.compress",
        &mp3,
        d,
        json!({ "input_type": "wav", "level": "low" }),
    );

    // ---- Waveform for every input type, at several resolutions.
    let registry_check = |path: &Path, bins: usize| anybento_engine_audio::waveform(path, bins);
    for input in ["a.wav", "a.mp3", "a.m4a", "a.flac", "a.ogg", "a.aac"] {
        for bins in [1usize, 16, 240] {
            match registry_check(&d.join(input), bins) {
                Ok(w) if w.peaks.len() == bins && (w.duration - 2.0).abs() < 0.15 => {
                    audit.ok.push(format!("waveform {input} bins {bins}"))
                }
                Ok(w) => audit.problems.push(format!(
                    "waveform {input} bins {bins}: got {} peaks, length {:.2}s",
                    w.peaks.len(),
                    w.duration
                )),
                Err(e) => audit
                    .problems
                    .push(format!("waveform {input} bins {bins}: {e}")),
            }
        }
    }

    audit.finish();
}
