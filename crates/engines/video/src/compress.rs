//! Video Compress: one tool with five ways to set the size and quality, plus
//! subtitles. Each setting is read only when the form shows it, so a hidden
//! value never changes the output.

use crate::convert::{ensure_encoder, hard_subtitle_filter, heading, options, select, when};
use crate::{fixed_size_video_kbps, VIDEO_EXTENSIONS};
use anybento_core::{
    JobContext, OpError, OpResult, OperationRequest, ParamKind, ParamSpec, SelectOption,
};
use anybento_ffmpeg::{Args, Ffmpeg};
use anybento_file_manager::{
    extension_lower, reserve_file, stem_of, validate_inputs, TempWorkspace,
};
use std::path::{Path, PathBuf};

/// CRF used when the method does not ask for one.
const CRF_DEFAULT: f64 = 21.0;
/// Largest size the MB field accepts, in MB.
const MAX_TARGET_MB: f64 = 10_240.0;
/// Largest width or height the form accepts, in pixels.
const MAX_PIXELS: f64 = 10_000.0;

const CODECS: &[(&str, &str)] = &[("h264", "H.264 - CPU"), ("h265", "H.265 - CPU")];

const METHODS: &[(&str, &str)] = &[
    ("percentage", "Target a file size (Percentage)"),
    ("size_mb", "Target a file size (MB)"),
    ("quality", "Target a video quality"),
    ("resolution", "Target a video resolution"),
    ("max_bitrate", "Target a max bitrate"),
];

const RESIZE_MODES: &[(&str, &str)] = &[
    ("preset", "Preset Resolutions"),
    ("width", "By Width (Keep Aspect Ratio)"),
    ("height", "By Height (Keep Aspect Ratio)"),
    ("both", "By Width & Height"),
];

/// Preset sizes: (value, label, "WxH").
const PRESETS: &[(&str, &str, &str)] = &[
    ("8k", "8k (7680x4320)", "7680x4320"),
    ("4k", "4k (3840x2160)", "3840x2160"),
    ("1440p", "1440p (2560x1440)", "2560x1440"),
    ("1080p", "1080p (1920x1080)", "1920x1080"),
    ("768p", "768p (1366x768)", "1366x768"),
    ("720p", "720p (1280x720)", "1280x720"),
    ("648p", "648p (1152x648)", "1152x648"),
    ("576p", "576p (1024x576)", "1024x576"),
    ("480p", "480p (720x480)", "720x480"),
    ("360p", "360p (480x360)", "480x360"),
    ("240p", "240p (352x240)", "352x240"),
    ("144p", "144p (256x144)", "256x144"),
];

/// Encoder speed presets, slowest last. The values are the x264/x265 preset names.
const SPEEDS: &[(&str, &str)] = &[
    ("ultrafast", "Ultra fast"),
    ("superfast", "Super fast"),
    ("veryfast", "Very fast (Default)"),
    ("faster", "Faster"),
    ("fast", "Fast"),
    ("medium", "Medium"),
    ("slow", "Slow"),
    ("slower", "Slower"),
    ("veryslow", "Very Slow"),
];

const SUBTITLE_OPTIONS: &[(&str, &str)] =
    &[("none", "None"), ("copy", "Copy"), ("upload", "Upload")];

fn crf_options() -> Vec<SelectOption> {
    (18..=51)
        .map(|crf| {
            let label = match crf {
                18 => "18 Best quality - large size".to_string(),
                21 => "21 Good quality - medium size (default)".to_string(),
                28 => "28 Okay quality - small size".to_string(),
                _ => crf.to_string(),
            };
            SelectOption {
                value: crf.to_string(),
                label,
            }
        })
        .collect()
}

fn number_spec(
    key: &str,
    label: &str,
    default: f64,
    min: f64,
    max: f64,
    help: Option<&str>,
    visible_when: Vec<anybento_core::Condition>,
) -> ParamSpec {
    ParamSpec {
        key: key.into(),
        visible_when,
        help: help.map(Into::into),
        label: label.into(),
        kind: ParamKind::Number {
            default,
            min,
            max,
            step: 1.0,
        },
    }
}

fn crf_param(method: &str) -> ParamSpec {
    ParamSpec {
        key: "crf".into(),
        visible_when: vec![when("compression_method", method)],
        help: None,
        label: "Select Quality (CRF)".into(),
        kind: ParamKind::Select {
            default: "21".into(),
            options: crf_options(),
        },
    }
}

/// Every control of Video Compress, in the order of the design reference.
pub fn params() -> Vec<ParamSpec> {
    let mut params = vec![
        heading("heading_quality", "Video Quality & Size"),
        select(
            "video_codec",
            "Video Codec",
            None,
            "h264",
            options(CODECS),
            Vec::new(),
        ),
        select(
            "compression_method",
            "Compression Method",
            None,
            "quality",
            options(METHODS),
            Vec::new(),
        ),
        ParamSpec {
            key: "percentage".into(),
            visible_when: vec![when("compression_method", "percentage")],
            help: None,
            label: "Select Target Size (%)".into(),
            kind: ParamKind::Slider {
                default: 60.0,
                min: 1.0,
                max: 100.0,
                step: 1.0,
                help: String::new(),
            },
        },
        ParamSpec {
            key: "size_mb".into(),
            visible_when: vec![when("compression_method", "size_mb")],
            help: None,
            label: "Target Size (MB)".into(),
            kind: ParamKind::Text {
                default: String::new(),
                placeholder: "MB".into(),
            },
        },
        crf_param("quality"),
        crf_param("max_bitrate"),
        number_spec(
            "max_bitrate",
            "Max Bitrate (Kbps)",
            2000.0,
            0.0,
            512_000.0,
            None,
            vec![when("compression_method", "max_bitrate")],
        ),
        number_spec(
            "bufsize",
            "Rate Control Buffer (kbps)",
            2000.0,
            0.0,
            10_000.0,
            None,
            vec![when("compression_method", "max_bitrate")],
        ),
        select(
            "resize_mode",
            "Change Resolution",
            None,
            "preset",
            options(RESIZE_MODES),
            vec![when("compression_method", "resolution")],
        ),
        select(
            "preset",
            "Select Preset Size",
            None,
            "720p",
            PRESETS
                .iter()
                .map(|(value, label, _)| SelectOption {
                    value: (*value).into(),
                    label: (*label).into(),
                })
                .collect(),
            vec![
                when("compression_method", "resolution"),
                when("resize_mode", "preset"),
            ],
        ),
        number_spec(
            "width",
            "Width (px)",
            1280.0,
            1.0,
            MAX_PIXELS,
            None,
            vec![
                when("compression_method", "resolution"),
                when("resize_mode", "width"),
            ],
        ),
        number_spec(
            "width",
            "Width (px)",
            1280.0,
            1.0,
            MAX_PIXELS,
            None,
            vec![
                when("compression_method", "resolution"),
                when("resize_mode", "both"),
            ],
        ),
        number_spec(
            "height",
            "Height (px)",
            720.0,
            1.0,
            MAX_PIXELS,
            None,
            vec![
                when("compression_method", "resolution"),
                when("resize_mode", "height"),
            ],
        ),
        number_spec(
            "height",
            "Height (px)",
            720.0,
            1.0,
            MAX_PIXELS,
            None,
            vec![
                when("compression_method", "resolution"),
                when("resize_mode", "both"),
            ],
        ),
        select(
            "speed",
            "Compression Speed",
            None,
            "veryfast",
            options(SPEEDS),
            Vec::new(),
        ),
        ParamSpec {
            key: "old_devices".into(),
            visible_when: Vec::new(),
            help: None,
            label: "Make video compatible with old devices?".into(),
            kind: ParamKind::Toggle {
                default: false,
                help: String::new(),
            },
        },
    ];

    params.push(heading("heading_subtitle", "Subtitle Settings"));
    params.extend([
        select(
            "add_subtitle",
            "Add Subtitle",
            None,
            "none",
            options(SUBTITLE_OPTIONS),
            Vec::new(),
        ),
        ParamSpec {
            key: "subtitle_file".into(),
            visible_when: vec![when("add_subtitle", "upload")],
            help: None,
            label: "Upload Subtitles".into(),
            kind: ParamKind::File {
                default: String::new(),
                extensions: vec!["srt".into(), "ass".into()],
            },
        },
        select(
            "subtitle_mode",
            "Subtitle Mode",
            None,
            "hard",
            options(&[("hard", "Hard"), ("soft", "Soft")]),
            vec![when("add_subtitle", "upload")],
        ),
    ]);
    params
}

// ---------------------------------------------------------------- the choices

/// How the video bitrate is controlled.
enum Rate {
    /// Constant quality: CRF only.
    Crf(f64),
    /// CRF capped at a maximum bitrate with a rate control buffer, both in kb/s.
    Capped {
        crf: f64,
        max_kbps: i64,
        buffer_kbps: i64,
    },
    /// A fixed average bitrate in kb/s, encoded in two passes to hit a file size.
    Average(f64),
}

/// Reads a CRF from its dropdown (stored as text), clamped to the supported range.
fn crf_value(req: &OperationRequest) -> OpResult<f64> {
    let text = req.text("crf", "21");
    let crf: f64 = text
        .parse()
        .map_err(|_| OpError::InvalidInput(format!("'{text}' is not a CRF value")))?;
    Ok(crf.clamp(18.0, 51.0))
}

/// A pixel size for a width or height, rounded to the nearest even number.
fn dimension(req: &OperationRequest, key: &str, label: &str) -> OpResult<u32> {
    let value = req.number(key, 0.0).min(MAX_PIXELS);
    if value < 1.0 {
        return Err(OpError::InvalidInput(format!(
            "enter the {label} in pixels"
        )));
    }
    Ok((((value / 2.0).round() as u32) * 2).max(2))
}

/// The video filter for the resolution method, or None for the other methods.
fn resize_filter(req: &OperationRequest, method: &str) -> OpResult<Option<String>> {
    if method != "resolution" {
        return Ok(None);
    }
    Ok(Some(match req.text("resize_mode", "preset").as_str() {
        "preset" => {
            let value = req.text("preset", "720p");
            let (_, _, dims) = PRESETS
                .iter()
                .find(|(preset, _, _)| *preset == value)
                .ok_or_else(|| OpError::InvalidInput(format!("unsupported preset: {value}")))?;
            let (w, h) = dims.split_once('x').expect("presets are WxH");
            format!("scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2")
        }
        "width" => format!("scale={}:-2", dimension(req, "width", "width")?),
        "height" => format!("scale=-2:{}", dimension(req, "height", "height")?),
        "both" => format!(
            "scale={}:{}",
            dimension(req, "width", "width")?,
            dimension(req, "height", "height")?
        ),
        other => {
            return Err(OpError::InvalidInput(format!(
                "unsupported resize mode: {other}"
            )))
        }
    }))
}

/// The rate control for the chosen compression method.
fn rate_for(
    req: &OperationRequest,
    method: &str,
    input: &Path,
    duration: Option<f64>,
) -> OpResult<Rate> {
    Ok(match method {
        "quality" => Rate::Crf(crf_value(req)?),
        "resolution" => Rate::Crf(CRF_DEFAULT),
        "max_bitrate" => {
            let max = req
                .number("max_bitrate", 2000.0)
                .clamp(0.0, 512_000.0)
                .round() as i64;
            let buffer = req.number("bufsize", 2000.0).clamp(0.0, 10_000.0).round() as i64;
            if max < 1 {
                return Err(OpError::InvalidInput(
                    "enter a max bitrate above 0 kbps".into(),
                ));
            }
            if buffer < 1 {
                return Err(OpError::InvalidInput(
                    "enter a rate control buffer above 0 kbps".into(),
                ));
            }
            Rate::Capped {
                crf: crf_value(req)?,
                max_kbps: max,
                buffer_kbps: buffer,
            }
        }
        "percentage" => {
            let duration = known_duration(duration)?;
            let size = std::fs::metadata(input)?.len() as f64;
            let percent = req.number("percentage", 60.0).clamp(1.0, 100.0);
            let target_mb = size * percent / 100.0 / 1_000_000.0;
            Rate::Average(fixed_size_video_kbps(target_mb, duration)?)
        }
        "size_mb" => {
            let duration = known_duration(duration)?;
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
            Rate::Average(fixed_size_video_kbps(mb, duration)?)
        }
        other => {
            return Err(OpError::InvalidInput(format!(
                "unsupported compression method: {other}"
            )))
        }
    })
}

fn known_duration(duration: Option<f64>) -> OpResult<f64> {
    duration.ok_or_else(|| OpError::InvalidInput("cannot read the length of this file".into()))
}

/// Subtitle inputs and filters, from the Subtitle Settings.
struct Subtitles {
    /// The uploaded subtitle file, when it is added as a second input.
    input: Option<PathBuf>,
    /// The stream to map from `input` or the source, and the codec to write it with.
    map: Option<&'static str>,
    codec: Option<&'static str>,
    /// A filter that burns subtitles into the picture.
    hard: Option<String>,
}

fn subtitles(req: &OperationRequest) -> OpResult<Subtitles> {
    let none = Subtitles {
        input: None,
        map: None,
        codec: None,
        hard: None,
    };
    match req.text("add_subtitle", "none").as_str() {
        "none" => Ok(none),
        "copy" => Ok(Subtitles {
            map: Some("0:s:0?"),
            codec: Some("mov_text"),
            ..none
        }),
        "upload" => {
            let path = PathBuf::from(req.text("subtitle_file", ""));
            if path.as_os_str().is_empty() {
                return Err(OpError::InvalidInput("choose a subtitle file".into()));
            }
            if !matches!(extension_lower(&path).as_str(), "srt" | "ass") {
                return Err(OpError::InvalidInput(
                    "subtitles must be a .srt or .ass file".into(),
                ));
            }
            if !path.is_file() {
                return Err(OpError::InvalidInput(format!(
                    "the subtitle file {} was not found",
                    path.display()
                )));
            }
            if req.text("subtitle_mode", "hard") == "soft" {
                Ok(Subtitles {
                    input: Some(path),
                    map: Some("1:s:0"),
                    codec: Some("mov_text"),
                    hard: None,
                })
            } else {
                Ok(Subtitles {
                    hard: Some(hard_subtitle_filter(&path)),
                    ..none
                })
            }
        }
        other => Err(OpError::InvalidInput(format!(
            "unsupported subtitle option: {other}"
        ))),
    }
}

// ------------------------------------------------------------------ running

/// Everything about the picture and the output file that both passes share.
struct Job<'a> {
    input: &'a Path,
    subtitles: &'a Subtitles,
    encoder: &'static str,
    preset: &'static str,
    /// Extra encoder settings for older devices.
    profile: Vec<(&'static str, &'static str)>,
    /// The filter chain, joined with commas, or None.
    vf: Option<String>,
}

/// Inputs and the video settings that both passes and the final output use.
fn video_args(job: &Job, args: Args) -> Args {
    let mut args = args.pair("-map", "0:v:0");
    if let Some(vf) = &job.vf {
        args = args.pair("-vf", vf);
    }
    args = args.pair("-c:v", job.encoder).pair("-preset", job.preset);
    for (flag, value) in &job.profile {
        args = args.pair(flag, value);
    }
    args
}

/// Audio and subtitle maps of the final output.
fn final_args(job: &Job, args: Args) -> Args {
    let mut args = args
        .pair("-map", "0:a:0?")
        .pair("-c:a", "aac")
        .pair("-b:a", "128k");
    if let Some(map) = job.subtitles.map {
        args = args.pair("-map", map);
    }
    if let Some(codec) = job.subtitles.codec {
        args = args.pair("-c:s", codec);
    }
    args.pair("-movflags", "+faststart")
}

/// The input files of an encode: the source, plus an uploaded subtitle file.
fn inputs(job: &Job) -> Args {
    let mut args = Args::new().pair("-i", job.input);
    if let Some(sub) = &job.subtitles.input {
        args = args.pair("-i", sub);
    }
    args
}

pub fn run(req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
    let input = req.single_input()?;
    validate_inputs(&req.inputs, VIDEO_EXTENSIONS, Some("video/"))?;
    let ff = Ffmpeg::locate()?;

    let encoder = match req.text("video_codec", "h264").as_str() {
        "h264" => "libx264",
        "h265" => "libx265",
        other => {
            return Err(OpError::InvalidInput(format!(
                "unsupported video codec: {other}"
            )))
        }
    };
    ensure_encoder(&ff, encoder)?;
    let preset = SPEEDS
        .iter()
        .find(|(value, _)| *value == req.text("speed", "veryfast"))
        .map(|(value, _)| *value)
        .ok_or_else(|| OpError::InvalidInput("unsupported compression speed".into()))?;
    // Older devices need the conservative profile each codec family supports.
    let profile = match (req.flag("old_devices", false), encoder) {
        (false, _) => Vec::new(),
        (true, "libx264") => vec![("-profile:v", "baseline"), ("-level", "3.1")],
        (true, _) => vec![("-profile:v", "main")],
    };

    let duration = ff.duration(input)?;
    let method = req.text("compression_method", "quality");
    let rate = rate_for(req, &method, input, duration)?;
    let subtitles = subtitles(req)?;
    let mut vf: Vec<String> = Vec::new();
    vf.extend(resize_filter(req, &method)?);
    vf.extend(subtitles.hard.clone());

    let out = reserve_file(
        &req.output_folder_for(input),
        &stem_of(input),
        "compressed",
        "mp4",
    )?;
    let job = Job {
        input,
        subtitles: &subtitles,
        encoder,
        preset,
        profile,
        vf: (!vf.is_empty()).then(|| vf.join(",")),
    };

    match rate {
        Rate::Average(kbps) => {
            let duration = known_duration(duration)?;
            two_pass(ctx, &ff, &job, kbps, duration, out.path())?;
        }
        rate => {
            let mut args = video_args(&job, inputs(&job));
            args = match rate {
                Rate::Crf(crf) => args.pair("-crf", format!("{crf:.0}")),
                Rate::Capped {
                    crf,
                    max_kbps,
                    buffer_kbps,
                } => args
                    .pair("-crf", format!("{crf:.0}"))
                    .pair("-maxrate", format!("{max_kbps}k"))
                    .pair("-bufsize", format!("{buffer_kbps}k")),
                Rate::Average(_) => unreachable!("handled above"),
            };
            let args = final_args(&job, args).arg(out.path());
            ff.run_job(ctx, args, duration, "encode", (5.0, 100.0))?;
        }
    }
    Ok(vec![out.commit()])
}

/// Two passes at one average bitrate, so the file lands near the target size.
/// The first pass only gathers statistics and its video is discarded.
fn two_pass(
    ctx: &JobContext,
    ff: &Ffmpeg,
    job: &Job,
    kbps: f64,
    duration: f64,
    out: &Path,
) -> OpResult<()> {
    let workspace = TempWorkspace::new()?;
    let passlog = workspace.path().join("pass");
    let bitrate = format!("{}k", kbps.round() as i64);

    let first = video_args(job, Args::new().pair("-i", job.input))
        .pair("-b:v", &bitrate)
        .pair("-pass", "1")
        .pair("-passlogfile", passlog.as_os_str())
        .arg("-an")
        .arg("-sn")
        .pair("-f", "null")
        .arg("-");
    ff.run_job(ctx, first, Some(duration), "pass 1", (2.0, 50.0))?;

    let second = video_args(job, inputs(job))
        .pair("-b:v", &bitrate)
        .pair("-pass", "2")
        .pair("-passlogfile", passlog.as_os_str());
    let second = final_args(job, second).arg(out);
    ff.run_job(ctx, second, Some(duration), "pass 2", (50.0, 100.0))?;
    Ok(())
}
