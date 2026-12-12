//! Audio engine: format conversion, trimming and concatenation.
//! Symphonia reads durations for the formats it decodes; FFmpeg does the
//! encoding, cutting and joining.

use anybento_core::{
    Condition, InputSpec, JobContext, OpError, OpResult, Operation, OperationDescriptor,
    OperationRequest, ParamKind, ParamSpec, SelectOption, Tone,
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
        Arc::new(AudioCompress),
        Arc::new(AudioPitch),
        Arc::new(AudioSpeed),
        Arc::new(AudioOmit),
        Arc::new(AudioSplit),
        Arc::new(AudioBitrate),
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
        visible_when: Vec::new(),
        help: None,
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
        visible_when: Vec::new(),
        help: None,
        label: label.into(),
        kind: ParamKind::Toggle {
            default: false,
            help: help.into(),
        },
    }
}

/// Options for Audio Convert, in the order of the design reference.
fn convert_params() -> Vec<ParamSpec> {
    let mut params = vec![format_param()];
    // Only formats with more than one valid codec get a codec dropdown. Each one
    // is shown only for its own format, so the user never sees a codec that
    // cannot be written.
    for (format, _) in OUTPUT_FORMATS {
        let choices = codecs_for(format);
        if choices.len() > 1 {
            params.push(codec_param(format, choices));
        }
    }
    params.extend([
        ParamSpec {
            key: "volume".into(),
            visible_when: Vec::new(),
            help: None,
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
    ]);
    params
}

/// The codec choices each output format can hold. "auto" always works.
/// Anything else is refused before FFmpeg runs, so the dropdown only shows these.
fn codecs_for(format: &str) -> &'static [&'static str] {
    match format {
        "aiff" => &["auto", "pcm_s16le"],
        "mp3" => &["auto", "mp3"],
        "wav" => &[
            "auto",
            "pcm_s16le",
            "pcm_s24le",
            "pcm_s32le",
            "ac3",
            "mp3",
            "copy",
        ],
        "wma" => &["auto", "pcm_s16le", "pcm_s24le", "pcm_s32le", "ac3", "mp3"],
        _ => &["auto"],
    }
}

/// The label shown for a codec choice in the dropdown.
fn codec_label(choice: &str) -> &'static str {
    match choice {
        "auto" => "Auto",
        "pcm_s24le" => "PCM_S24LE (24 bit, Uncompressed)",
        "pcm_s16le" => "PCM_S16LE (16 bit, Uncompressed)",
        "pcm_s32le" => "PCM_S32LE (32 bit, Uncompressed)",
        "ac3" => "AC3 (Dolby Digital)",
        "mp3" => "MP3",
        "copy" => "Copy",
        _ => "Unknown",
    }
}

/// The codec dropdown for one format. It is shown only when that format is chosen.
fn codec_param(format: &str, choices: &[&str]) -> ParamSpec {
    ParamSpec {
        key: "codec".into(),
        visible_when: vec![Condition {
            key: "format".into(),
            value: format.into(),
        }],
        help: None,
        label: "Audio Codec".into(),
        kind: ParamKind::Select {
            default: "auto".into(),
            options: choices
                .iter()
                .map(|value| SelectOption {
                    value: (*value).into(),
                    label: codec_label(value).into(),
                })
                .collect(),
        },
    }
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

// ------------------------------------------------------ audio.pitch / audio.speed

/// Pitch change in percent: +100 is one octave up, -100 one octave down.
const PITCH_RANGE: (f64, f64) = (-100.0, 100.0);
/// Speed multiplier: 0.5 is half speed, 3 is three times speed.
const SPEED_RANGE: (f64, f64) = (0.5, 3.0);

/// Sample rate of the file's first track, in Hz.
fn sample_rate_of(path: &Path) -> OpResult<u32> {
    let unreadable = || OpError::InvalidInput("cannot read the sample rate of this file".into());
    let file = File::open(path).map_err(|_| unreadable())?;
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
        .map_err(|_| unreadable())?;
    let track = probed.format.default_track().ok_or_else(unreadable)?;
    track.codec_params.sample_rate.ok_or_else(unreadable)
}

/// Filters that change pitch but keep the length: the sample rate is moved to
/// shift the pitch, then the tempo is changed back. None means no change.
fn pitch_filter(percent: f64, rate: u32) -> Option<String> {
    if percent.abs() < 1e-6 {
        return None;
    }
    let ratio = 2f64.powf(percent / 100.0);
    Some(format!(
        "asetrate={:.3},aresample={rate},atempo={:.6}",
        f64::from(rate) * ratio,
        1.0 / ratio
    ))
}

/// Tempo filters that change speed and keep the pitch. `atempo` accepts only
/// 0.5 to 2 per filter, so larger factors are chained. None means no change.
fn speed_filter(factor: f64) -> Option<String> {
    if (factor - 1.0).abs() < 1e-6 {
        return None;
    }
    let mut parts = Vec::new();
    let mut rest = factor;
    while rest > 2.0 {
        parts.push("atempo=2.0".to_string());
        rest /= 2.0;
    }
    parts.push(format!("atempo={rest:.6}"));
    Some(parts.join(","))
}

/// One effect to apply: its filter chain, the output length for progress, and
/// the file-name suffix.
struct Effect {
    filter: Option<String>,
    out_duration: Option<f64>,
    suffix: &'static str,
}

/// Renders one audio file through an effect, in the chosen format.
fn render_effect(
    req: &OperationRequest,
    ctx: &JobContext,
    ff: &Ffmpeg,
    input: &Path,
    format: &str,
    effect: Effect,
) -> OpResult<Vec<PathBuf>> {
    let target = output_target(format)?;
    let extension = target.extension;
    let codec_args = codec_for("auto", target, ff)?;
    let out = reserve_file(
        &req.output_folder_for(input),
        &stem_of(input),
        effect.suffix,
        extension,
    )?;
    let mut args = Args::new().pair("-i", input).arg("-vn");
    if let Some(filter) = effect.filter {
        args = args.pair("-af", filter);
    }
    let args = args.extend(codec_args).arg(out.path());
    ff.run_job(ctx, args, effect.out_duration, "encode", (5.0, 100.0))?;
    Ok(vec![out.commit()])
}

struct AudioPitch;

impl Operation for AudioPitch {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "audio.pitch".into(),
            label: "Change Pitch".into(),
            group: "Audio".into(),
            icon: "music".into(),
            tone: Tone::Accent,
            input: audio_input(false),
            params: vec![
                format_param(),
                ParamSpec {
                    key: "pitch".into(),
                    visible_when: Vec::new(),
                    help: None,
                    label: "Change Pitch".into(),
                    kind: ParamKind::Slider {
                        default: 0.0,
                        min: PITCH_RANGE.0,
                        max: PITCH_RANGE.1,
                        step: 1.0,
                        help: String::new(),
                    },
                },
            ],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, AUDIO_EXTENSIONS, Some("audio/"))?;
        let percent = req.number("pitch", 0.0).clamp(PITCH_RANGE.0, PITCH_RANGE.1);
        let format = req.text("format", "mp3");
        let ff = Ffmpeg::locate()?;
        let rate = sample_rate_of(input)?;
        let duration = duration_of(&ff, input)?;
        let effect = Effect {
            filter: pitch_filter(percent, rate),
            out_duration: duration,
            suffix: "pitch-changed",
        };
        render_effect(req, ctx, &ff, input, &format, effect)
    }
}

struct AudioSpeed;

impl Operation for AudioSpeed {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "audio.speed".into(),
            label: "Change Speed".into(),
            group: "Audio".into(),
            icon: "gauge".into(),
            tone: Tone::Accent,
            input: audio_input(false),
            params: vec![
                format_param(),
                ParamSpec {
                    key: "speed".into(),
                    visible_when: Vec::new(),
                    help: None,
                    label: "Change Speed".into(),
                    kind: ParamKind::Slider {
                        default: 1.0,
                        min: SPEED_RANGE.0,
                        max: SPEED_RANGE.1,
                        step: 0.05,
                        help: String::new(),
                    },
                },
            ],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, AUDIO_EXTENSIONS, Some("audio/"))?;
        let factor = req.number("speed", 1.0).clamp(SPEED_RANGE.0, SPEED_RANGE.1);
        let format = req.text("format", "mp3");
        let ff = Ffmpeg::locate()?;
        let duration = duration_of(&ff, input)?;
        let effect = Effect {
            filter: speed_filter(factor),
            out_duration: duration.map(|d| d / factor),
            suffix: "speed-changed",
        };
        render_effect(req, ctx, &ff, input, &format, effect)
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
        if !codecs_for(&format).contains(&codec.as_str()) {
            return Err(OpError::InvalidInput(format!(
                "{} cannot be written with the {} codec; choose Auto or another codec for {}",
                format.to_uppercase(),
                codec,
                format.to_uppercase()
            )));
        }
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
            params: selection_params(),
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

/// The start and end times of a selection, shown on the waveform.
fn selection_params() -> Vec<ParamSpec> {
    vec![
        ParamSpec {
            key: "start".into(),
            visible_when: Vec::new(),
            help: None,
            label: "Start".into(),
            kind: ParamKind::Text {
                default: "00:00:00".into(),
                placeholder: "HH:MM:SS".into(),
            },
        },
        ParamSpec {
            key: "end".into(),
            visible_when: Vec::new(),
            help: None,
            label: "End (empty = end of file)".into(),
            kind: ParamKind::Text {
                default: String::new(),
                placeholder: "HH:MM:SS".into(),
            },
        },
    ]
}

// -------------------------------------------------------------- audio.omit

/// Removes the selected part and keeps the rest, joined into one file.
struct AudioOmit;

impl Operation for AudioOmit {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "audio.omit".into(),
            label: "Omit".into(),
            group: "Audio".into(),
            icon: "eraser".into(),
            tone: Tone::Accent,
            input: audio_input(false),
            params: selection_params(),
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
        // The part before the selection, and the part after it.
        let keep_head = start > 0.0005;
        let keep_tail = duration.is_none_or(|total| end < total - 0.0005);
        if !keep_head && !keep_tail {
            return Err(OpError::InvalidInput(
                "the selection covers the whole file, so nothing would be left".into(),
            ));
        }

        // Output keeps the input's format.
        let format = extension_lower(input);
        let target = output_target(&format)?;
        ensure_encoder(&ff, target.encoder)?;

        let mut branches = Vec::new();
        if keep_head {
            branches.push(format!("atrim=end={start:.3},asetpts=PTS-STARTPTS"));
        }
        if keep_tail {
            branches.push(format!("atrim=start={end:.3},asetpts=PTS-STARTPTS"));
        }
        let filter = if branches.len() == 1 {
            format!("[0:a]{}[out]", branches[0])
        } else {
            let mut f = String::new();
            for (i, branch) in branches.iter().enumerate() {
                f.push_str(&format!("[0:a]{branch}[p{i}];"));
            }
            for i in 0..branches.len() {
                f.push_str(&format!("[p{i}]"));
            }
            f.push_str(&format!("concat=n={}:v=0:a=1[out]", branches.len()));
            f
        };
        // What is left: the whole length minus the removed part.
        let remaining = duration.map(|total| total - (end - start));

        let out = reserve_file(
            &req.output_folder_for(input),
            &stem_of(input),
            "omitted",
            target.extension,
        )?;
        let args = Args::new()
            .pair("-i", input)
            .pair("-filter_complex", filter)
            .pair("-map", "[out]")
            .extend(target.args)
            .arg(out.path());
        ff.run_job(ctx, args, remaining, "omit", (5.0, 100.0))?;
        Ok(vec![out.commit()])
    }
}

// -------------------------------------------------------------- audio.split

/// Cuts one file in two at a chosen point, without re-encoding.
struct AudioSplit;

impl Operation for AudioSplit {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "audio.split".into(),
            label: "Split".into(),
            group: "Audio".into(),
            icon: "scissors".into(),
            tone: Tone::Accent,
            input: audio_input(false),
            params: vec![ParamSpec {
                key: "point".into(),
                visible_when: Vec::new(),
                help: None,
                label: "Split point".into(),
                kind: ParamKind::Text {
                    default: "00:00:00".into(),
                    placeholder: "HH:MM:SS".into(),
                },
            }],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, AUDIO_EXTENSIONS, Some("audio/"))?;
        let point = parse_time(&req.text("point", "00:00:00"))?;
        let ff = Ffmpeg::locate()?;
        let duration = duration_of(&ff, input)?;
        if point <= 0.0005 || duration.is_some_and(|total| point >= total - 0.0005) {
            return Err(OpError::InvalidInput(
                "the split point must be inside the file, not at its start or end".into(),
            ));
        }

        // Output keeps the input's format; both parts are stream copies.
        let format = extension_lower(input);
        let first = reserve_file(
            &req.output_folder_for(input),
            &stem_of(input),
            "part-1",
            &format,
        )?;
        let second = reserve_file(
            &req.output_folder_for(input),
            &stem_of(input),
            "part-2",
            &format,
        )?;
        let args = Args::new()
            .pair("-i", input)
            .pair("-map", "0:a")
            .pair("-t", format!("{point:.3}"))
            .pair("-c", "copy")
            .arg(first.path())
            .pair("-ss", format!("{point:.3}"))
            .pair("-map", "0:a")
            .pair("-c", "copy")
            .arg(second.path());
        ff.run_job(ctx, args, duration, "split", (5.0, 100.0))?;
        Ok(vec![first.commit(), second.commit()])
    }
}

// ------------------------------------------------------------ audio.bitrate

/// Lowest and highest bitrate the slider offers, in kb/s.
const BITRATE_RANGE: (f64, f64) = (8.0, 320.0);

/// Re-encodes an MP3 at a new bitrate. LAME only makes standard MP3 bitrates,
/// so the request is rounded down to the nearest one.
struct AudioBitrate;

impl Operation for AudioBitrate {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "audio.bitrate".into(),
            label: "Change Bitrate".into(),
            group: "Audio".into(),
            icon: "gauge".into(),
            tone: Tone::Accent,
            input: InputSpec {
                label: "Audio file".into(),
                extensions: vec!["mp3".into()],
                multiple: false,
            },
            params: vec![ParamSpec {
                key: "bitrate".into(),
                visible_when: Vec::new(),
                help: None,
                label: "New bitrate".into(),
                kind: ParamKind::Slider {
                    default: 128.0,
                    min: BITRATE_RANGE.0,
                    max: BITRATE_RANGE.1,
                    step: 1.0,
                    help: String::new(),
                },
            }],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, &["mp3"], Some("audio/"))?;
        let wanted = req
            .number("bitrate", 128.0)
            .clamp(BITRATE_RANGE.0, BITRATE_RANGE.1);
        let bitrate = mp3_bitrate_at_most(wanted);
        let ff = Ffmpeg::locate()?;
        ensure_encoder(&ff, "libmp3lame")?;
        let duration = duration_of(&ff, input)?;
        ctx.report(0.0, "plan", format!("Encoding at {bitrate} kbps"));

        let out = reserve_file(
            &req.output_folder_for(input),
            &stem_of(input),
            &format!("{bitrate}kbps"),
            "mp3",
        )?;
        let args = Args::new()
            .pair("-i", input)
            .arg("-vn")
            .pair("-c:a", "libmp3lame")
            .pair("-b:a", format!("{bitrate}k"))
            .arg(out.path());
        ff.run_job(ctx, args, duration, "encode", (5.0, 100.0))?;
        Ok(vec![out.commit()])
    }
}

// ------------------------------------------------------------- audio.concat

struct AudioConcat;

/// A part of one input file to keep, in seconds.
#[derive(Debug, Clone, Copy, serde::Deserialize)]
struct Segment {
    start: f64,
    end: f64,
}

/// Reads the per-file selections sent by the UI: a JSON array with one entry per
/// file, where `null` means the whole file. Empty text means every file is whole.
fn parse_segments(text: &str, count: usize) -> OpResult<Vec<Option<Segment>>> {
    if text.trim().is_empty() {
        return Ok(vec![None; count]);
    }
    let parsed: Vec<Option<Segment>> = serde_json::from_str(text)
        .map_err(|e| OpError::InvalidInput(format!("bad selection data: {e}")))?;
    if parsed.len() != count {
        return Err(OpError::InvalidInput(
            "the selections do not match the files".into(),
        ));
    }
    Ok(parsed)
}

/// What to cut from one file: the start and length in seconds, or the whole file.
struct Part {
    start: Option<f64>,
    length: Option<f64>,
}

impl Operation for AudioConcat {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "audio.concat".into(),
            label: "Merge".into(),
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
                "choose at least two files to merge".into(),
            ));
        }
        let segments = parse_segments(&req.text("ranges", ""), req.inputs.len())?;
        let first = &req.inputs[0];
        let format = req.text("format", "mp3");
        let target = output_target(&format)?;
        let ff = Ffmpeg::locate()?;
        ensure_encoder(&ff, target.encoder)?;

        let mut parts = Vec::with_capacity(req.inputs.len());
        for (path, segment) in req.inputs.iter().zip(segments) {
            let duration = duration_of(&ff, path)?;
            let part = match segment {
                None => Part {
                    start: None,
                    length: duration,
                },
                Some(seg) => {
                    let end = duration.map_or(seg.end, |d| seg.end.min(d));
                    if seg.start < 0.0 || end <= seg.start {
                        return Err(OpError::InvalidInput(format!(
                            "the selection in {} is empty",
                            path.display()
                        )));
                    }
                    Part {
                        start: Some(seg.start),
                        length: Some(end - seg.start),
                    }
                }
            };
            parts.push(part);
        }
        let total: Option<f64> = parts.iter().map(|p| p.length).sum();

        let out = reserve_file(
            &req.output_folder_for(first),
            &stem_of(first),
            &format!("merged-{format}"),
            target.extension,
        )?;

        let mut args = Args::new();
        for (path, part) in req.inputs.iter().zip(&parts) {
            if let (Some(start), Some(length)) = (part.start, part.length) {
                args = args
                    .pair("-ss", format!("{start:.3}"))
                    .pair("-t", format!("{length:.3}"));
            }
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
        ff.run_job(ctx, args, total, "merge", (5.0, 100.0))?;
        Ok(vec![out.commit()])
    }
}

// ----------------------------------------------------------- audio.compress

/// MP3 bitrates (kbps) that the LAME encoder produces, lowest to highest.
const MP3_BITRATES: &[u32] = &[
    8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
];

/// The largest MP3 bitrate that does not exceed `kbps`. Below 8 kbps the lowest
/// bitrate is returned, and above 320 kbps the highest.
pub fn mp3_bitrate_at_most(kbps: f64) -> u32 {
    MP3_BITRATES
        .iter()
        .rev()
        .copied()
        .find(|bitrate| f64::from(*bitrate) <= kbps)
        .unwrap_or(MP3_BITRATES[0])
}

/// FLAC compression level for each WAV compression setting.
fn flac_level(level: &str) -> OpResult<u8> {
    match level {
        "low" => Ok(0),
        "medium" => Ok(5),
        "strong" => Ok(12),
        other => Err(OpError::InvalidInput(format!(
            "unsupported compression level: {other}"
        ))),
    }
}

fn compressor_params() -> Vec<ParamSpec> {
    let mp3 = |extra: Option<(&str, &str)>| {
        let mut conditions = vec![Condition {
            key: "input_type".into(),
            value: "mp3".into(),
        }];
        if let Some((key, value)) = extra {
            conditions.push(Condition {
                key: key.into(),
                value: value.into(),
            });
        }
        conditions
    };
    let select = |value: &str, label: &str| SelectOption {
        value: value.into(),
        label: label.into(),
    };
    vec![
        ParamSpec {
            key: "input_type".into(),
            label: "File type".into(),
            kind: ParamKind::Select {
                default: "mp3".into(),
                options: vec![select("mp3", "MP3"), select("wav", "WAV")],
            },
            visible_when: Vec::new(),
            help: None,
        },
        ParamSpec {
            key: "method".into(),
            label: "Compression Method".into(),
            kind: ParamKind::Select {
                default: "percentage".into(),
                options: vec![
                    select("percentage", "Target file size (percentage)"),
                    select("size_mb", "Target file size (MB)"),
                    select("quality", "Target audio quality"),
                ],
            },
            visible_when: mp3(None),
            help: Some("Choose \"Target file size\" to get an exact output file size. Choose \"Target audio quality\" when quality is of importance.".into()),
        },
        ParamSpec {
            key: "percentage".into(),
            label: "Enter Target Size Percentage".into(),
            kind: ParamKind::Slider {
                default: 40.0,
                min: 0.0,
                max: 100.0,
                step: 1.0,
                help: "Select a target file size as a percentage (0 - 100%) of the original. Smaller values compress more. For example, a 10Mb file would become 4Mb if you select 40%.".into(),
            },
            visible_when: mp3(Some(("method", "percentage"))),
            help: None,
        },
        ParamSpec {
            key: "size_mb".into(),
            label: "Target Size (MB)".into(),
            kind: ParamKind::Text {
                default: String::new(),
                placeholder: String::new(),
            },
            visible_when: mp3(Some(("method", "size_mb"))),
            help: Some("Enter desired audio file size in MB (Megabytes), maximum 10240MB(10GB).".into()),
        },
        ParamSpec {
            key: "quality".into(),
            label: "Select Quality".into(),
            kind: ParamKind::Select {
                default: "medium".into(),
                options: vec![
                    select("high", "High quality (large file size)"),
                    select("medium", "Medium quality (average file size)"),
                    select("low", "Low quality (small file size)"),
                ],
            },
            visible_when: mp3(Some(("method", "quality"))),
            help: None,
        },
        ParamSpec {
            key: "level".into(),
            label: "Compression level".into(),
            kind: ParamKind::Select {
                default: "medium".into(),
                options: vec![
                    select("low", "Low (large file size)"),
                    select("medium", "Medium (average file size)"),
                    select("strong", "Strong (small file size)"),
                ],
            },
            visible_when: vec![Condition {
                key: "input_type".into(),
                value: "wav".into(),
            }],
            help: None,
        },
    ]
}

struct AudioCompress;

impl Operation for AudioCompress {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "audio.compress".into(),
            label: "Compressor".into(),
            group: "Audio".into(),
            icon: "minimize-2".into(),
            tone: Tone::Accent,
            input: InputSpec {
                label: "Audio file".into(),
                extensions: vec!["mp3".into(), "wav".into()],
                multiple: false,
            },
            params: compressor_params(),
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        match req.text("input_type", "mp3").as_str() {
            "mp3" => compress_mp3(req, input, ctx),
            "wav" => compress_wav(req, input, ctx),
            other => Err(OpError::InvalidInput(format!(
                "unsupported file type: {other}"
            ))),
        }
    }
}

/// Largest MP3 bitrate for a target size: the file should not be bigger than `target_bytes`.
/// Returns the encoder arguments and a note about any limit that was hit.
fn cbr_args(target_bytes: f64, duration: f64, describe: &str) -> (Args, String) {
    let wanted_kbps = target_bytes * 8.0 / duration / 1000.0;
    let bitrate = mp3_bitrate_at_most(wanted_kbps);
    let note = if wanted_kbps > 320.0 {
        "The target is above MP3's 320 kbps maximum, so the output is 320 kbps".to_string()
    } else if wanted_kbps < 8.0 {
        "The target is below MP3's 8 kbps minimum, so the output is 8 kbps".to_string()
    } else {
        format!("Encoding at {bitrate} kbps for {describe}")
    };
    let args = Args::new()
        .pair("-c:a", "libmp3lame")
        .pair("-b:a", format!("{bitrate}k"));
    (args, note)
}

/// Largest size the MB field accepts.
const MAX_TARGET_MB: f64 = 10_240.0;

/// MP3: encodes to one of three targets: a share of the original size, an
/// exact size in MB, or an audio quality level.
fn compress_mp3(req: &OperationRequest, input: &Path, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
    validate_inputs(&req.inputs, &["mp3"], Some("audio/"))?;
    let method = req.text("method", "percentage");
    let ff = Ffmpeg::locate()?;
    ensure_encoder(&ff, "libmp3lame")?;
    let duration = duration_of(&ff, input)?
        .ok_or_else(|| OpError::InvalidInput("cannot read the length of this file".into()))?;
    let size = std::fs::metadata(input)?.len() as f64;

    let (codec, note) = match method.as_str() {
        "percentage" => {
            let percent = req.number("percentage", 40.0).clamp(0.0, 100.0);
            let describe = format!("{percent:.0}% of {:.1} MB", size / 1_000_000.0);
            cbr_args(size * percent / 100.0, duration, &describe)
        }
        "size_mb" => {
            let text = req.text("size_mb", "");
            if text.is_empty() {
                return Err(OpError::InvalidInput("enter the target size in MB".into()));
            }
            let mb: f64 = text
                .parse()
                .map_err(|_| OpError::InvalidInput(format!("'{text}' is not a size in MB")))?;
            if !(mb > 0.0 && mb <= MAX_TARGET_MB) {
                return Err(OpError::InvalidInput(format!(
                    "the target size must be between 0 and {MAX_TARGET_MB:.0} MB"
                )));
            }
            cbr_args(mb * 1_000_000.0, duration, &format!("a {mb} MB target"))
        }
        "quality" => {
            // LAME variable bitrate: lower -q:a numbers mean higher quality.
            let (vbr, label) = match req.text("quality", "medium").as_str() {
                "high" => (0, "high quality"),
                "medium" => (2, "medium quality"),
                "low" => (5, "low quality"),
                other => {
                    return Err(OpError::InvalidInput(format!(
                        "unsupported quality: {other}"
                    )))
                }
            };
            (
                Args::new()
                    .pair("-c:a", "libmp3lame")
                    .pair("-q:a", vbr.to_string()),
                format!("Variable bitrate at {label}"),
            )
        }
        other => {
            return Err(OpError::InvalidInput(format!(
                "unsupported compression method: {other}"
            )))
        }
    };
    ctx.report(0.0, "plan", note);

    let out = reserve_file(
        &req.output_folder_for(input),
        &stem_of(input),
        "compressed",
        "mp3",
    )?;
    let args = Args::new()
        .pair("-i", input)
        .arg("-vn")
        .extend(codec)
        .arg(out.path());
    ff.run_job(ctx, args, Some(duration), "encode", (5.0, 100.0))?;
    Ok(vec![out.commit()])
}

/// WAV: WAV is uncompressed, so the output is FLAC (lossless) at the chosen level.
fn compress_wav(req: &OperationRequest, input: &Path, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
    validate_inputs(&req.inputs, &["wav"], Some("audio/"))?;
    let level = flac_level(&req.text("level", "medium"))?;
    let ff = Ffmpeg::locate()?;
    ensure_encoder(&ff, "flac")?;
    let duration = duration_of(&ff, input)?;
    let out = reserve_file(
        &req.output_folder_for(input),
        &stem_of(input),
        "compressed",
        "flac",
    )?;
    let args = Args::new()
        .pair("-i", input)
        .arg("-vn")
        .pair("-c:a", "flac")
        .pair("-compression_level", level.to_string())
        .arg(out.path());
    ff.run_job(ctx, args, duration, "encode", (5.0, 100.0))?;
    Ok(vec![out.commit()])
}

#[cfg(test)]
mod tests {
    use super::{flac_level, mp3_bitrate_at_most};

    #[test]
    fn mp3_bitrate_never_exceeds_the_wanted_rate() {
        assert_eq!(mp3_bitrate_at_most(130.0), 128);
        assert_eq!(mp3_bitrate_at_most(128.0), 128);
        assert_eq!(mp3_bitrate_at_most(500.0), 320);
        assert_eq!(mp3_bitrate_at_most(3.0), 8);
    }

    #[test]
    fn wav_levels_map_to_flac_levels() {
        assert_eq!(flac_level("low").unwrap(), 0);
        assert_eq!(flac_level("strong").unwrap(), 12);
        assert!(flac_level("max").is_err());
    }
}

// ------------------------------------------------------------- waveform

/// Peak levels of an audio file, for drawing and selecting a trim range.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Waveform {
    /// Length in seconds (0 when unknown).
    pub duration: f64,
    /// `bins` peak levels from 0.0 to 1.0.
    pub peaks: Vec<f32>,
    /// Average bitrate in kb/s, from the file size and length (0 when unknown).
    pub bitrate_kbps: f64,
}

/// Decodes an audio file with Symphonia and returns its peak levels in `bins` buckets.
pub fn waveform(path: &Path, bins: usize) -> OpResult<Waveform> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::errors::Error as SymphoniaError;

    let bins = bins.max(1);
    let file = File::open(path)?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension() {
        hint.with_extension(&ext.to_string_lossy());
    }
    let mut format = symphonia::default::get_probe()
        .format(
            &hint,
            stream,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| OpError::InvalidInput(format!("cannot read {}: {e}", path.display())))?
        .format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.sample_rate.is_some())
        .ok_or_else(|| OpError::InvalidInput("the file has no audio track".into()))?;
    let track_id = track.id;
    let params = track.codec_params.clone();
    let rate = f64::from(params.sample_rate.unwrap_or(0));
    let mut decoder = symphonia::default::get_codecs()
        .make(&params, &DecoderOptions::default())
        .map_err(|e| OpError::InvalidInput(format!("cannot decode the audio: {e}")))?;

    // One peak per decoded packet, then grouped into the requested buckets.
    let mut packet_peaks: Vec<f32> = Vec::new();
    let mut frames: u64 = 0;
    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                break
            }
            Err(SymphoniaError::ResetRequired) => break,
            Err(e) => return Err(OpError::Engine(format!("cannot read the audio: {e}"))),
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(e) => return Err(OpError::Engine(format!("cannot decode the audio: {e}"))),
        };
        let spec = *decoded.spec();
        let channels = spec.channels.count().max(1);
        let mut buffer = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        buffer.copy_interleaved_ref(decoded);
        let samples = buffer.samples();
        frames += (samples.len() / channels) as u64;
        packet_peaks.push(samples.iter().fold(0.0f32, |m, v| m.max(v.abs())));
    }

    let duration = if rate > 0.0 {
        frames as f64 / rate
    } else {
        0.0
    };
    let n = packet_peaks.len();
    let mut peaks = vec![0.0f32; bins];
    if n > 0 {
        for (bin, peak) in peaks.iter_mut().enumerate() {
            let start = bin * n / bins;
            let end = ((bin + 1) * n / bins).max(start + 1).min(n);
            *peak = packet_peaks[start..end].iter().copied().fold(0.0, f32::max);
        }
    }
    let top = peaks.iter().copied().fold(0.0f32, f32::max);
    if top > 0.0 {
        for peak in &mut peaks {
            *peak /= top;
        }
    }
    let bitrate_kbps = if duration > 0.0 {
        std::fs::metadata(path)?.len() as f64 * 8.0 / duration / 1000.0
    } else {
        0.0
    };
    Ok(Waveform {
        duration,
        peaks,
        bitrate_kbps,
    })
}
