//! Audio engine: format conversion, trimming and concatenation.
//! Symphonia reads durations for the formats it decodes; FFmpeg does the
//! encoding, cutting and joining.

use anybento_core::{
    InputSpec, JobContext, OpError, OpResult, Operation, OperationDescriptor, OperationRequest,
    ParamKind, ParamSpec, SelectOption, Tone,
};
use anybento_ffmpeg::{Args, Ffmpeg};
use anybento_file_manager::{extension_lower, reserve_file, stem_of, validate_inputs};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

const AUDIO_EXTENSIONS: &[&str] = &["mp3", "m4a", "aac", "wav", "flac", "ogg"];
/// Output formats offered in the UI, in display order: (value, label).
const OUTPUT_FORMATS: &[(&str, &str)] = &[
    ("aac", "AAC"),
    ("aiff", "AIFF"),
    ("alac", "ALAC"),
    ("amr", "AMR"),
    ("flac", "FLAC"),
    ("m4a", "M4A"),
    ("mp3", "MP3"),
    ("ogg", "OGG"),
    ("wav", "WAV"),
    ("wma", "WMA"),
];

pub fn operations() -> Vec<Arc<dyn Operation>> {
    vec![
        Arc::new(AudioConvert),
        Arc::new(AudioTrim),
        Arc::new(AudioConcat),
    ]
}

fn audio_input(multiple: bool) -> InputSpec {
    InputSpec {
        label: "Audio files".into(),
        extensions: AUDIO_EXTENSIONS.iter().map(|s| (*s).into()).collect(),
        multiple,
    }
}

fn format_param() -> ParamSpec {
    ParamSpec {
        key: "format".into(),
        label: "Output format".into(),
        kind: ParamKind::Select {
            default: "mp3".into(),
            options: OUTPUT_FORMATS
                .iter()
                .map(|(value, label)| SelectOption {
                    value: (*value).into(),
                    label: (*label).into(),
                })
                .collect(),
        },
    }
}

/// The FFmpeg encoder and container settings for one output format.
struct OutputTarget {
    extension: &'static str,
    encoder: &'static str,
    args: Args,
}

/// File extension, encoder and FFmpeg settings for an output format.
/// ALAC is stored in an M4A container, so its extension is `m4a`.
fn output_target(format: &str) -> OpResult<OutputTarget> {
    let (extension, encoder, args) = match format {
        "aac" => ("aac", "aac", Args::new().pair("-b:a", "192k")),
        "aiff" => ("aiff", "pcm_s16be", Args::new()),
        "alac" => ("m4a", "alac", Args::new()),
        // AMR-NB is a narrowband codec: 8 kHz, mono.
        "amr" => (
            "amr",
            "libopencore_amrnb",
            Args::new()
                .pair("-ar", "8000")
                .pair("-ac", "1")
                .pair("-b:a", "12.2k"),
        ),
        "flac" => ("flac", "flac", Args::new()),
        "m4a" => ("m4a", "aac", Args::new().pair("-b:a", "192k")),
        "mp3" => ("mp3", "libmp3lame", Args::new().pair("-b:a", "192k")),
        "ogg" => ("ogg", "libvorbis", Args::new().pair("-q:a", "5")),
        "wav" => ("wav", "pcm_s16le", Args::new()),
        "wma" => ("wma", "wmav2", Args::new().pair("-b:a", "192k")),
        other => {
            return Err(OpError::InvalidInput(format!(
                "unsupported output format: {other}"
            )))
        }
    };
    Ok(OutputTarget {
        extension,
        encoder,
        args: Args::new().pair("-c:a", encoder).extend(args),
    })
}

/// Fails with a clear message when this FFmpeg build cannot encode the format.
fn ensure_encoder(ff: &Ffmpeg, encoder: &str) -> OpResult<()> {
    if ff.has_encoder(encoder)? {
        Ok(())
    } else {
        Err(OpError::InvalidInput(format!(
            "this FFmpeg build has no {encoder} encoder, so the output cannot be written; install an FFmpeg built with it, or choose another option"
        )))
    }
}

/// Encoder settings for the chosen codec. "auto" uses the format's own codec,
/// "copy" keeps the source stream, and the rest are explicit encoders.
fn codec_for(choice: &str, target: OutputTarget, ff: &Ffmpeg) -> OpResult<Args> {
    if choice == "auto" {
        ensure_encoder(ff, target.encoder)?;
        return Ok(target.args);
    }
    if choice == "copy" {
        return Ok(Args::new().pair("-c:a", "copy"));
    }
    let (encoder, extra) = match choice {
        "pcm_s24le" | "pcm_s16le" | "pcm_s32le" => (choice, Args::new()),
        "ac3" => ("ac3", Args::new().pair("-b:a", "384k")),
        "mp3" => ("libmp3lame", Args::new().pair("-b:a", "192k")),
        other => {
            return Err(OpError::InvalidInput(format!(
                "unsupported audio codec: {other}"
            )))
        }
    };
    ensure_encoder(ff, encoder)?;
    Ok(Args::new().pair("-c:a", encoder).extend(extra))
}

/// Length of each fade, in seconds.
const FADE_SECONDS: f64 = 2.0;

/// The audio filters for volume, fades and reverse, in order.
fn effect_filters(req: &OperationRequest, duration: Option<f64>) -> OpResult<Vec<String>> {
    let mut filters = Vec::new();
    let volume = req.number("volume", 100.0).clamp(0.0, 200.0) / 100.0;
    if (volume - 1.0).abs() > 1e-6 {
        filters.push(format!("volume={volume:.3}"));
    }
    if req.flag("fade_in", false) {
        filters.push(format!("afade=t=in:st=0:d={FADE_SECONDS}"));
    }
    if req.flag("fade_out", false) {
        let total = duration.ok_or_else(|| {
            OpError::InvalidInput(
                "the length of this file is unknown, so it cannot fade out".into(),
            )
        })?;
        let start = (total - FADE_SECONDS).max(0.0);
        filters.push(format!("afade=t=out:st={start:.3}:d={FADE_SECONDS}"));
    }
    if req.flag("reverse", false) {
        filters.push("areverse".into());
    }
    Ok(filters)
}

fn toggle(key: &str, label: &str, help: &str) -> ParamSpec {
    ParamSpec {
        key: key.into(),
        label: label.into(),
        kind: ParamKind::Toggle {
            default: false,
            help: help.into(),
        },
    }
}

/// Options for Audio Convert, in the order of the design reference.
fn convert_params() -> Vec<ParamSpec> {
    let codecs = [
        ("auto", "Auto"),
        ("pcm_s24le", "PCM_S24LE (24 bit, Uncompressed)"),
        ("pcm_s16le", "PCM_S16LE (16 bit, Uncompressed)"),
        ("pcm_s32le", "PCM_S32LE (32 bit, Uncompressed)"),
        ("ac3", "AC3 (Dolby Digital)"),
        ("mp3", "MP3"),
        ("copy", "Copy"),
    ];
    vec![
        format_param(),
        ParamSpec {
            key: "codec".into(),
            label: "Audio Codec".into(),
            kind: ParamKind::Select {
                default: "auto".into(),
                options: codecs
                    .iter()
                    .map(|(value, label)| SelectOption {
                        value: (*value).into(),
                        label: (*label).into(),
                    })
                    .collect(),
            },
        },
        ParamSpec {
            key: "volume".into(),
            label: "Adjust Volume".into(),
            kind: ParamKind::Slider {
                default: 100.0,
                min: 0.0,
                max: 200.0,
                step: 1.0,
                help: "100% represents the original volume. To double the volume, increase it to 200%. To reduce volume by half, select 50%.".into(),
            },
        },
        toggle("fade_in", "Fade In Audio", "Fades the audio in at the start of the output."),
        toggle("fade_out", "Fade Out Audio", "Fades the audio out at the end of the output."),
        toggle("reverse", "Reverse Audio", "Enable if you want to reverse audio stream."),
    ]
}

/// Parses `SS`, `SS.mmm`, `MM:SS` or `HH:MM:SS` into seconds.
pub fn parse_time(text: &str) -> OpResult<f64> {
    let invalid = || OpError::InvalidInput(format!("'{text}' is not a time; use SS or HH:MM:SS"));
    let parts: Vec<&str> = text.trim().split(':').collect();
    if parts.is_empty() || parts.len() > 3 {
        return Err(invalid());
    }
    let mut seconds = 0.0;
    for part in &parts {
        let value: f64 = part.trim().parse().map_err(|_| invalid())?;
        if value < 0.0 {
            return Err(invalid());
        }
        seconds = seconds * 60.0 + value;
    }
    Ok(seconds)
}

/// Duration from Symphonia's probe, for formats it can read.
fn symphonia_duration(path: &Path) -> Option<f64> {
    let file = File::open(path).ok()?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension() {
        hint.with_extension(&ext.to_string_lossy());
    }
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            stream,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .ok()?;
    let track = probed.format.default_track()?;
    let params = &track.codec_params;
    let time = params.time_base?.calc_time(params.n_frames?);
    Some(time.seconds as f64 + time.frac)
}

/// Duration in seconds: Symphonia first, FFmpeg's probe as a fallback.
fn duration_of(ff: &Ffmpeg, path: &Path) -> OpResult<Option<f64>> {
    match symphonia_duration(path) {
        Some(d) => Ok(Some(d)),
        None => ff.duration(path),
    }
}

// ------------------------------------------------------------ audio.convert

struct AudioConvert;

impl Operation for AudioConvert {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "audio.convert".into(),
            label: "Convert".into(),
            group: "Audio".into(),
            icon: "refresh-cw".into(),
            tone: Tone::Primary,
            input: audio_input(false),
            params: convert_params(),
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, AUDIO_EXTENSIONS, Some("audio/"))?;
        let format = req.text("format", "mp3");
        let target = output_target(&format)?;
        let codec = req.text("codec", "auto");
        let ff = Ffmpeg::locate()?;
        let duration = duration_of(&ff, input)?;
        let filters = effect_filters(req, duration)?;
        if codec == "copy" && !filters.is_empty() {
            return Err(OpError::InvalidInput(
                "Copy keeps the original audio, so volume, fades and reverse cannot be applied; choose a codec or turn those options off".into(),
            ));
        }
        let extension = target.extension;
        let codec_args = codec_for(&codec, target, &ff)?;
        let out = reserve_file(
            &req.output_folder_for(input),
            &stem_of(input),
            &format,
            extension,
        )?;
        let mut args = Args::new().pair("-i", input).arg("-vn");
        if !filters.is_empty() {
            args = args.pair("-af", filters.join(","));
        }
        let args = args.extend(codec_args).arg(out.path());
        ff.run_job(ctx, args, duration, "encode", (5.0, 100.0))?;
        Ok(vec![out.commit()])
    }
}

// -------------------------------------------------------------- audio.trim

struct AudioTrim;

impl Operation for AudioTrim {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "audio.trim".into(),
            label: "Trim".into(),
            group: "Audio".into(),
            icon: "scissors".into(),
            tone: Tone::Accent,
            input: audio_input(false),
            params: vec![
                ParamSpec {
                    key: "start".into(),
                    label: "Start".into(),
                    kind: ParamKind::Text {
                        default: "00:00:00".into(),
                        placeholder: "HH:MM:SS".into(),
                    },
                },
                ParamSpec {
                    key: "end".into(),
                    label: "End (empty = end of file)".into(),
                    kind: ParamKind::Text {
                        default: String::new(),
                        placeholder: "HH:MM:SS".into(),
                    },
                },
            ],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, AUDIO_EXTENSIONS, Some("audio/"))?;
        let start = parse_time(&req.text("start", "00:00:00"))?;
        let ff = Ffmpeg::locate()?;
        let duration = duration_of(&ff, input)?;
        let end_text = req.text("end", "");
        let mut end = if end_text.is_empty() {
            duration.ok_or_else(|| {
                OpError::InvalidInput(
                    "cannot read the length of this file; enter an end time".into(),
                )
            })?
        } else {
            parse_time(&end_text)?
        };
        if let Some(total) = duration {
            end = end.min(total);
        }
        if end <= start {
            return Err(OpError::InvalidInput(
                "the end time must be after the start time".into(),
            ));
        }
        let ext = extension_lower(input);
        let out = reserve_file(
            &req.output_folder_for(input),
            &stem_of(input),
            "trimmed",
            &ext,
        )?;
        // Stream copy: no re-encoding, so trimming is fast and lossless.
        let args = Args::new()
            .pair("-ss", format!("{start:.3}"))
            .pair("-i", input)
            .pair("-t", format!("{:.3}", end - start))
            .pair("-c", "copy")
            .pair("-avoid_negative_ts", "make_zero")
            .arg(out.path());
        ff.run_job(ctx, args, Some(end - start), "trim", (5.0, 100.0))?;
        Ok(vec![out.commit()])
    }
}

// ------------------------------------------------------------- audio.concat

struct AudioConcat;

impl Operation for AudioConcat {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "audio.concat".into(),
            label: "Concat".into(),
            group: "Audio".into(),
            icon: "link".into(),
            tone: Tone::Neutral,
            input: audio_input(true),
            params: vec![format_param()],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        validate_inputs(&req.inputs, AUDIO_EXTENSIONS, Some("audio/"))?;
        if req.inputs.len() < 2 {
            return Err(OpError::InvalidInput(
                "choose at least two files to join".into(),
            ));
        }
        let first = &req.inputs[0];
        let format = req.text("format", "mp3");
        let target = output_target(&format)?;
        let ff = Ffmpeg::locate()?;
        ensure_encoder(&ff, target.encoder)?;

        let mut total = 0.0;
        for path in &req.inputs {
            total += duration_of(&ff, path)?.unwrap_or(0.0);
        }
        let out = reserve_file(
            &req.output_folder_for(first),
            &stem_of(first),
            &format!("concat-{format}"),
            target.extension,
        )?;

        let mut args = Args::new();
        for path in &req.inputs {
            args = args.pair("-i", path);
        }
        let mut filter = String::new();
        for i in 0..req.inputs.len() {
            filter.push_str(&format!("[{i}:a]"));
        }
        filter.push_str(&format!("concat=n={}:v=0:a=1[out]", req.inputs.len()));
        let args = args
            .pair("-filter_complex", filter)
            .pair("-map", "[out]")
            .extend(target.args)
            .arg(out.path());
        let duration = (total > 0.0).then_some(total);
        ff.run_job(ctx, args, duration, "concat", (5.0, 100.0))?;
        Ok(vec![out.commit()])
    }
}
