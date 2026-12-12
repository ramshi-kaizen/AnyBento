//! Video Convert: one tool for every offered container. Each setting is read only
//! when the form shows it, so a hidden value never changes the output.

use crate::VIDEO_EXTENSIONS;
use anybento_core::{
    Condition, JobContext, OpError, OpResult, OperationRequest, ParamKind, ParamSpec, SelectOption,
};
use anybento_ffmpeg::{Args, Ffmpeg};
use anybento_file_manager::{extension_lower, reserve_file, stem_of, validate_inputs};
use std::path::{Path, PathBuf};

/// Length of each audio fade, in seconds. Matches the Audio engine.
const FADE_SECONDS: f64 = 2.0;
/// Largest width, height and crop position the form accepts, in pixels.
const MAX_PIXELS: f64 = 10_000.0;

/// Output containers, in the order of the design reference: (value, label).
const FORMATS: &[(&str, &str)] = &[
    ("3gp", "3GP"),
    ("avi", "AVI"),
    ("flv", "FLV"),
    ("mkv", "MKV"),
    ("mov", "MOV"),
    ("mp4", "MP4"),
    ("ogv", "OGV"),
    ("webm", "WEBM"),
    ("wmv", "WMV"),
];

/// Resolution presets: (value, label). "custom" opens the width and height fields.
const RESOLUTIONS: &[(&str, &str)] = &[
    ("none", "No change"),
    ("240x160", "240x160"),
    ("320x240", "320x240 (240p)"),
    ("426x240", "426x240 (YouTube 240p)"),
    ("480x320", "480x320 (320p)"),
    ("640x360", "640x360 (YouTube 360p)"),
    ("640x480", "640x480 (480p)"),
    ("854x480", "854x480 (YouTube480p)"),
    ("720x480", "720x480"),
    ("852x480", "852x480"),
    ("1280x720", "1280x720 (720p - Facebook Video)"),
    ("1920x1080", "1920x1080 (1080p)"),
    ("2560x1440", "2560x1440 (YouTube1440p)"),
    ("360x640", "360x640"),
    ("720x1280", "720x1280"),
    ("1080x1920", "1080x1920"),
    ("1440x2560", "1440x2560"),
    ("custom", "Custom"),
];

/// Aspect ratios, width:height, in the order of the design reference.
const ASPECTS: &[(&str, &str)] = &[
    ("none", "No change"),
    ("1:1", "1:1"),
    ("3:2", "3:2"),
    ("16:9", "16:9"),
    ("4:3", "4:3"),
    ("2.20:1", "2.20:1"),
    ("2.35:1", "2.35:1"),
    ("1.85:1", "1.85:1"),
    ("9:16", "9:16"),
];

/// Frame rates: (value, label). The NTSC rates are written as exact fractions.
const FRAME_RATES: &[(&str, &str)] = &[
    ("none", "No change"),
    ("1", "1 fps"),
    ("2", "2 fps"),
    ("5", "5 fps"),
    ("10", "10 fps"),
    ("12", "12 fps"),
    ("15", "15 fps"),
    ("20", "20 fps"),
    ("23.976", "23.976 fps (NTSC)"),
    ("25", "25 fps (PAL)"),
    ("29.97", "29.97 fps (NTSC)"),
    ("50", "50 fps (PAL)"),
    ("59.94", "59.94 fps (NTSC)"),
];

/// What one output container can hold. Each list names the choices offered
/// for it, and "auto" is always first.
struct Container {
    ext: &'static str,
    video_auto: &'static str,
    audio_auto: &'static str,
    video: &'static [&'static str],
    audio: &'static [&'static str],
    /// Codec for soft subtitles, or None when the container cannot hold them.
    soft_subs: Option<&'static str>,
}

fn container(format: &str) -> OpResult<Container> {
    let c = match format {
        "3gp" => Container {
            ext: "3gp",
            video_auto: "libx264",
            audio_auto: "aac",
            video: &["auto", "h264", "copy"],
            audio: &["auto", "aac", "he_aac_v1", "he_aac_v2", "copy"],
            soft_subs: Some("mov_text"),
        },
        "avi" => Container {
            ext: "avi",
            video_auto: "libx264",
            audio_auto: "libmp3lame",
            video: &["auto", "h264", "huffyuv", "copy"],
            audio: &["auto", "pcm_s16le", "pcm_s24le", "pcm_s32le", "ac3", "copy"],
            soft_subs: None,
        },
        "flv" => Container {
            ext: "flv",
            video_auto: "libx264",
            audio_auto: "aac",
            video: &["auto", "h264", "copy"],
            audio: &["auto", "aac", "copy"],
            soft_subs: None,
        },
        "mkv" => Container {
            ext: "mkv",
            video_auto: "libx264",
            audio_auto: "aac",
            video: &["auto", "h264", "h265", "theora", "huffyuv", "copy"],
            audio: &[
                "auto",
                "aac",
                "he_aac_v1",
                "he_aac_v2",
                "fdk_aac",
                "ac3",
                "dca",
                "pcm_s16le",
                "pcm_s24le",
                "pcm_s32le",
                "copy",
            ],
            soft_subs: Some("copy"),
        },
        "mov" => Container {
            ext: "mov",
            video_auto: "libx264",
            audio_auto: "aac",
            video: &["auto", "h264", "h265", "huffyuv", "copy"],
            audio: &[
                "auto",
                "aac",
                "he_aac_v1",
                "he_aac_v2",
                "fdk_aac",
                "ac3",
                "pcm_s16le",
                "pcm_s24le",
                "pcm_s32le",
                "copy",
            ],
            soft_subs: Some("mov_text"),
        },
        "mp4" => Container {
            ext: "mp4",
            video_auto: "libx264",
            audio_auto: "aac",
            video: &["auto", "h264", "h265", "copy"],
            audio: &[
                "auto",
                "aac",
                "he_aac_v1",
                "he_aac_v2",
                "fdk_aac",
                "ac3",
                "copy",
            ],
            soft_subs: Some("mov_text"),
        },
        "ogv" => Container {
            ext: "ogv",
            video_auto: "libtheora",
            audio_auto: "libvorbis",
            video: &["auto", "theora", "copy"],
            audio: &["auto", "copy"],
            soft_subs: None,
        },
        "webm" => Container {
            ext: "webm",
            video_auto: "libvpx-vp9",
            audio_auto: "libopus",
            video: &["auto", "copy"],
            audio: &["auto", "copy"],
            soft_subs: None,
        },
        "wmv" => Container {
            ext: "wmv",
            video_auto: "wmv2",
            audio_auto: "wmav2",
            video: &["auto", "copy"],
            audio: &["auto", "copy"],
            soft_subs: None,
        },
        other => {
            return Err(OpError::InvalidInput(format!(
                "unsupported output format: {other}"
            )))
        }
    };
    Ok(c)
}

/// Video codec choices as (value, label). Hardware (GPU) encoders are a Pro
/// feature and are not offered.
fn video_label(choice: &str) -> &'static str {
    match choice {
        "auto" => "Auto",
        "h264" => "H.264 - CPU",
        "h265" => "H.265 - CPU",
        "theora" => "THEORA",
        "huffyuv" => "HUFFYUV (lossless)",
        "copy" => "Copy",
        _ => "Unknown",
    }
}

fn audio_label(choice: &str) -> &'static str {
    match choice {
        "auto" => "Auto",
        "aac" => "AAC",
        "he_aac_v1" => "High-Efficiency AAC V1",
        "he_aac_v2" => "High-Efficiency AAC V2",
        "fdk_aac" => "Fraunhofer FDK AAC",
        "ac3" => "AC3 (Dolby Digital)",
        "dca" => "DTS Coherent Acoustics (DCA)",
        "pcm_s16le" => "PCM_S16LE (16 bit, Uncompressed)",
        "pcm_s24le" => "PCM_S24LE (24 bit, Uncompressed)",
        "pcm_s32le" => "PCM_S32LE (32 bit, Uncompressed)",
        "copy" => "Copy",
        _ => "Unknown",
    }
}

/// The FFmpeg video encoder for a codec choice in a container.
fn video_encoder(choice: &str, c: &Container) -> OpResult<&'static str> {
    if !c.video.contains(&choice) {
        return Err(OpError::InvalidInput(format!(
            "{} cannot be used with this output format",
            video_label(choice)
        )));
    }
    Ok(match choice {
        "auto" => c.video_auto,
        "h264" => "libx264",
        "h265" => "libx265",
        "theora" => "libtheora",
        "huffyuv" => "huffyuv",
        _ => "copy",
    })
}

/// Quality settings for a video encoder.
fn video_args(encoder: &str) -> Args {
    match encoder {
        "libx264" => Args::new()
            .pair("-preset", "medium")
            .pair("-crf", "23")
            .pair("-pix_fmt", "yuv420p"),
        "libx265" => Args::new()
            .pair("-preset", "medium")
            .pair("-crf", "28")
            .pair("-pix_fmt", "yuv420p")
            .pair("-tag:v", "hvc1"),
        "libtheora" => Args::new().pair("-q:v", "7"),
        "libvpx-vp9" => Args::new().pair("-crf", "32").pair("-b:v", "0"),
        _ => Args::new(),
    }
}

/// The FFmpeg audio encoder and its settings for a codec choice in a container.
fn audio_encoder(choice: &str, c: &Container) -> OpResult<(&'static str, Args)> {
    if !c.audio.contains(&choice) {
        return Err(OpError::InvalidInput(format!(
            "{} cannot be used with this output format",
            audio_label(choice)
        )));
    }
    Ok(match choice {
        "auto" => match c.audio_auto {
            "libmp3lame" => ("libmp3lame", Args::new().pair("-b:a", "192k")),
            "libvorbis" => ("libvorbis", Args::new().pair("-q:a", "5")),
            "libopus" | "wmav2" => (c.audio_auto, Args::new().pair("-b:a", "128k")),
            _ => ("aac", Args::new().pair("-b:a", "160k")),
        },
        "aac" => ("aac", Args::new().pair("-b:a", "160k")),
        // The built-in AAC encoder makes only AAC-LC, so High-Efficiency needs FDK.
        "he_aac_v1" => (
            "libfdk_aac",
            Args::new().pair("-profile:a", "aac_he").pair("-b:a", "64k"),
        ),
        "he_aac_v2" => (
            "libfdk_aac",
            Args::new()
                .pair("-profile:a", "aac_he_v2")
                .pair("-b:a", "48k"),
        ),
        "fdk_aac" => ("libfdk_aac", Args::new().pair("-b:a", "160k")),
        "ac3" => ("ac3", Args::new().pair("-b:a", "384k")),
        "dca" => (
            "dca",
            Args::new().pair("-strict", "-2").pair("-b:a", "768k"),
        ),
        "pcm_s16le" => ("pcm_s16le", Args::new()),
        "pcm_s24le" => ("pcm_s24le", Args::new()),
        "pcm_s32le" => ("pcm_s32le", Args::new()),
        _ => ("copy", Args::new()),
    })
}

/// Fails with a clear message when this FFmpeg build cannot encode the codec.
pub(crate) fn ensure_encoder(ff: &Ffmpeg, encoder: &str) -> OpResult<()> {
    if encoder == "copy" || ff.has_encoder(encoder)? {
        Ok(())
    } else {
        Err(OpError::InvalidInput(format!(
            "this FFmpeg build has no {encoder} encoder, so the output cannot be written; install an FFmpeg built with it, or choose another option"
        )))
    }
}

// ----------------------------------------------------------------- the form

pub(crate) fn when(key: &str, value: &str) -> Condition {
    Condition {
        key: key.into(),
        value: value.into(),
    }
}

pub(crate) fn options(list: &[(&str, &str)]) -> Vec<SelectOption> {
    list.iter()
        .map(|(value, label)| SelectOption {
            value: (*value).into(),
            label: (*label).into(),
        })
        .collect()
}

pub(crate) fn select(
    key: &str,
    label: &str,
    help: Option<&str>,
    default: &str,
    opts: Vec<SelectOption>,
    visible_when: Vec<Condition>,
) -> ParamSpec {
    ParamSpec {
        key: key.into(),
        visible_when,
        help: help.map(Into::into),
        label: label.into(),
        kind: ParamKind::Select {
            default: default.into(),
            options: opts,
        },
    }
}

pub(crate) fn number(
    key: &str,
    label: &str,
    help: Option<&str>,
    visible_when: Vec<Condition>,
) -> ParamSpec {
    ParamSpec {
        key: key.into(),
        visible_when,
        help: help.map(Into::into),
        label: label.into(),
        kind: ParamKind::Number {
            default: 0.0,
            min: 0.0,
            max: MAX_PIXELS,
            step: 1.0,
        },
    }
}

fn text_time(key: &str, label: &str) -> ParamSpec {
    ParamSpec {
        key: key.into(),
        visible_when: Vec::new(),
        help: None,
        label: label.into(),
        kind: ParamKind::Text {
            default: "00:00:00.00".into(),
            placeholder: "HH:MM:SS.MS".into(),
        },
    }
}

pub(crate) fn toggle(key: &str, label: &str) -> ParamSpec {
    ParamSpec {
        key: key.into(),
        visible_when: Vec::new(),
        help: None,
        label: label.into(),
        kind: ParamKind::Toggle {
            default: false,
            help: String::new(),
        },
    }
}

pub(crate) fn heading(key: &str, title: &str) -> ParamSpec {
    ParamSpec {
        key: key.into(),
        visible_when: Vec::new(),
        help: None,
        label: title.into(),
        kind: ParamKind::Heading,
    }
}

/// Every control of Video Convert, in the order of the design reference.
pub fn params() -> Vec<ParamSpec> {
    let mut params = vec![select(
        "format",
        "Video format",
        None,
        "mp4",
        options(FORMATS),
        Vec::new(),
    )];

    params.push(heading("heading_video", "Video Options"));
    // Each format gets only the codecs it can hold. All share the key "video_codec".
    for (format, _) in FORMATS {
        let c = container(format).expect("every listed format is known");
        params.push(select(
            "video_codec",
            "Video Codec",
            None,
            "auto",
            c.video
                .iter()
                .map(|v| SelectOption {
                    value: (*v).into(),
                    label: video_label(v).into(),
                })
                .collect(),
            vec![when("format", format)],
        ));
    }
    params.extend([
        select(
            "resize",
            "Resize Video",
            None,
            "none",
            options(&[
                ("none", "No change"),
                ("resolution", "Change Resolution"),
                ("aspect", "Change Aspect Ratio"),
            ]),
            Vec::new(),
        ),
        select(
            "resolution",
            "Resolution",
            None,
            "none",
            options(RESOLUTIONS),
            vec![when("resize", "resolution")],
        ),
        number(
            "custom_width",
            "Enter video width",
            None,
            vec![when("resize", "resolution"), when("resolution", "custom")],
        ),
        number(
            "custom_height",
            "Enter video height",
            None,
            vec![when("resize", "resolution"), when("resolution", "custom")],
        ),
        select(
            "fit",
            "Fit",
            None,
            "none",
            options(&[
                ("none", "No change"),
                ("max", "Max"),
                ("crop", "Crop"),
                ("scale", "Scale"),
                ("pad", "Pad"),
            ]),
            vec![when("resize", "resolution"), when("resolution", "custom")],
        ),
        select(
            "aspect",
            "Aspect Ratio",
            None,
            "none",
            options(ASPECTS),
            vec![when("resize", "aspect")],
        ),
        select(
            "frame_rate",
            "Video Frame Rate",
            None,
            "none",
            options(FRAME_RATES),
            Vec::new(),
        ),
        select(
            "rotate",
            "Rotate Video",
            None,
            "none",
            options(&[
                ("none", "None"),
                ("90", "90"),
                ("180", "180"),
                ("270", "270"),
            ]),
            Vec::new(),
        ),
        select(
            "flip",
            "Flip Video",
            None,
            "none",
            options(&[
                ("none", "No change"),
                ("horizontal", "Flip horizontally"),
                ("vertical", "Flip vertically"),
            ]),
            Vec::new(),
        ),
    ]);

    params.push(heading("heading_subtitle", "Subtitle Settings"));
    params.extend([
        select(
            "add_subtitle",
            "Add Subtitle",
            None,
            "none",
            options(&[("none", "None"), ("copy", "Copy"), ("upload", "Upload")]),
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

    params.push(heading("heading_audio", "Audio Options"));
    // Audio settings are hidden when the audio is removed.
    let audio_on = when("remove_audio", "false");
    for (format, _) in FORMATS {
        let c = container(format).expect("every listed format is known");
        params.push(select(
            "audio_codec",
            "Audio Codec",
            None,
            "auto",
            c.audio
                .iter()
                .map(|v| SelectOption {
                    value: (*v).into(),
                    label: audio_label(v).into(),
                })
                .collect(),
            vec![when("format", format), audio_on.clone()],
        ));
    }
    params.extend([
        ParamSpec {
            key: "volume".into(),
            visible_when: vec![audio_on.clone()],
            help: None,
            label: "Adjust Volume".into(),
            kind: ParamKind::Slider {
                default: 100.0,
                min: 0.0,
                max: 200.0,
                step: 1.0,
                help: String::new(),
            },
        },
        ParamSpec {
            key: "fade_in".into(),
            visible_when: vec![audio_on.clone()],
            help: None,
            label: "Fade In Audio".into(),
            kind: ParamKind::Toggle {
                default: false,
                help: String::new(),
            },
        },
        ParamSpec {
            key: "fade_out".into(),
            visible_when: vec![audio_on],
            help: None,
            label: "Fade Out Audio".into(),
            kind: ParamKind::Toggle {
                default: false,
                help: String::new(),
            },
        },
        toggle("remove_audio", "Remove Audio"),
    ]);

    params.push(heading("heading_trim", "Trim Settings"));
    params.extend([
        text_time("trim_start", "Trim Start"),
        text_time("trim_end", "Trim End"),
    ]);

    params.push(heading("heading_crop", "Video Crop Settings"));
    params.extend([
        number("crop_width", "Crop width (px)", None, Vec::new()),
        number("crop_height", "Crop height (px)", None, Vec::new()),
        number("crop_x", "Position-X", None, Vec::new()),
        number("crop_y", "Position-Y", None, Vec::new()),
    ]);
    params
}

// ---------------------------------------------------------- filter building

/// Rounds down to an even number, which the encoders need for width and height.
pub(crate) fn even(value: u32) -> u32 {
    value - value % 2
}

/// Reads a pixel value from the form, clamped to 0..=10000 and rounded.
fn pixels(req: &OperationRequest, key: &str) -> u32 {
    req.number(key, 0.0).clamp(0.0, MAX_PIXELS).round() as u32
}

/// Parses `SS`, `SS.mmm`, `MM:SS` or `HH:MM:SS.MS` into seconds.
pub(crate) fn parse_clock(text: &str) -> OpResult<f64> {
    let invalid = || OpError::InvalidInput(format!("'{text}' is not a time; use HH:MM:SS.MS"));
    let mut seconds = 0.0;
    let parts: Vec<&str> = text.trim().split(':').collect();
    if parts.len() > 3 {
        return Err(invalid());
    }
    for part in &parts {
        let value: f64 = part.trim().parse().map_err(|_| invalid())?;
        if value < 0.0 {
            return Err(invalid());
        }
        seconds = seconds * 60.0 + value;
    }
    Ok(seconds)
}

/// Crop rectangle. Zero means no crop, and both sides must be set together.
fn crop_filter(req: &OperationRequest) -> OpResult<Option<String>> {
    let (w, h) = (pixels(req, "crop_width"), pixels(req, "crop_height"));
    if w == 0 && h == 0 {
        return Ok(None);
    }
    if w == 0 || h == 0 {
        return Err(OpError::InvalidInput(
            "enter both the width and the height to crop".into(),
        ));
    }
    let (w, h) = (even(w), even(h));
    if w < 2 || h < 2 {
        return Err(OpError::InvalidInput(
            "the crop must be at least 2 pixels wide and high".into(),
        ));
    }
    let x = pixels(req, "crop_x");
    let y = pixels(req, "crop_y");
    Ok(Some(format!("crop={w}:{h}:{x}:{y}")))
}

/// Resolution, custom size or aspect ratio change. Only the chosen mode applies.
fn resize_filter(req: &OperationRequest) -> OpResult<Option<String>> {
    match req.text("resize", "none").as_str() {
        "none" => Ok(None),
        "resolution" => match req.text("resolution", "none").as_str() {
            "none" => Ok(None),
            "custom" => custom_resize(req),
            preset => {
                let (w, h) = preset.split_once('x').ok_or_else(|| {
                    OpError::InvalidInput(format!("unsupported resolution: {preset}"))
                })?;
                Ok(Some(format!(
                    "scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2"
                )))
            }
        },
        "aspect" => {
            let ratio = req.text("aspect", "none");
            if ratio == "none" {
                return Ok(None);
            }
            // The width is kept and the height is recalculated from width:height.
            let (a, b) = ratio.split_once(':').ok_or_else(|| {
                OpError::InvalidInput(format!("unsupported aspect ratio: {ratio}"))
            })?;
            let a: f64 = a
                .parse()
                .map_err(|_| OpError::InvalidInput(format!("unsupported aspect ratio: {ratio}")))?;
            let b: f64 = b
                .parse()
                .map_err(|_| OpError::InvalidInput(format!("unsupported aspect ratio: {ratio}")))?;
            Ok(Some(format!("scale=iw:trunc(iw*{b:.6}/{a:.6}/2)*2")))
        }
        other => Err(OpError::InvalidInput(format!(
            "unsupported resize option: {other}"
        ))),
    }
}

/// Custom width and height, fitted in one of five ways. A missing side (0) keeps
/// the video's own proportion for the exact-size fits, or means the source size
/// for the box fits.
fn custom_resize(req: &OperationRequest) -> OpResult<Option<String>> {
    let (w, h) = (pixels(req, "custom_width"), pixels(req, "custom_height"));
    if w == 0 && h == 0 {
        return Ok(None);
    }
    match req.text("fit", "none").as_str() {
        "none" | "scale" => {
            let w = if w > 0 {
                even(w).to_string()
            } else {
                "-2".into()
            };
            let h = if h > 0 {
                even(h).to_string()
            } else {
                "-2".into()
            };
            Ok(Some(format!("scale={w}:{h}")))
        }
        fit @ ("max" | "crop" | "pad") => {
            let bw = if w > 0 {
                even(w).to_string()
            } else {
                "iw".into()
            };
            let bh = if h > 0 {
                even(h).to_string()
            } else {
                "ih".into()
            };
            Ok(Some(match fit {
                // Fit inside the box, keeping the proportion.
                "max" => format!(
                    "scale={bw}:{bh}:force_original_aspect_ratio=decrease:force_divisible_by=2"
                ),
                // Fill the box, then trim the overflow.
                "crop" => format!(
                    "scale={bw}:{bh}:force_original_aspect_ratio=increase:force_divisible_by=2,crop={bw}:{bh}"
                ),
                // Fit inside the box, then add bars to fill it.
                _ => format!(
                    "scale={bw}:{bh}:force_original_aspect_ratio=decrease:force_divisible_by=2,pad={bw}:{bh}:(ow-iw)/2:(oh-ih)/2"
                ),
            }))
        }
        other => Err(OpError::InvalidInput(format!("unsupported fit: {other}"))),
    }
}

/// Rotation, clockwise. 180 is two quarter turns.
fn rotate_filters(req: &OperationRequest) -> OpResult<Vec<String>> {
    Ok(match req.text("rotate", "none").as_str() {
        "none" => Vec::new(),
        "90" => vec!["transpose=1".into()],
        "180" => vec!["transpose=1".into(), "transpose=1".into()],
        "270" => vec!["transpose=2".into()],
        other => {
            return Err(OpError::InvalidInput(format!(
                "unsupported rotation: {other}"
            )))
        }
    })
}

fn flip_filters(req: &OperationRequest) -> OpResult<Vec<String>> {
    Ok(match req.text("flip", "none").as_str() {
        "none" => Vec::new(),
        "horizontal" => vec!["hflip".into()],
        "vertical" => vec!["vflip".into()],
        other => return Err(OpError::InvalidInput(format!("unsupported flip: {other}"))),
    })
}

/// Output frame rate as FFmpeg reads it. None keeps the source rate.
fn frame_rate(req: &OperationRequest) -> OpResult<Option<String>> {
    let value = req.text("frame_rate", "none");
    Ok(match value.as_str() {
        "none" => None,
        // The NTSC rates are exact fractions.
        "23.976" => Some("24000/1001".into()),
        "29.97" => Some("30000/1001".into()),
        "59.94" => Some("60000/1001".into()),
        "1" | "2" | "5" | "10" | "12" | "15" | "20" | "25" | "50" => Some(value.clone()),
        other => {
            return Err(OpError::InvalidInput(format!(
                "unsupported frame rate: {other}"
            )))
        }
    })
}

/// Burns a subtitle file into the picture. The path is escaped for FFmpeg's filter syntax.
pub(crate) fn hard_subtitle_filter(path: &Path) -> String {
    let escaped = path
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace(':', "\\:")
        .replace('\'', "\\'");
    format!("subtitles=filename='{escaped}'")
}

/// Volume and fades. Each one changes the samples, so they need re-encoding.
fn audio_filters(req: &OperationRequest, duration: Option<f64>) -> OpResult<Vec<String>> {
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
    Ok(filters)
}

/// Trim start and end in seconds. A zero means that side is not trimmed.
fn trim_range(
    req: &OperationRequest,
    duration: Option<f64>,
) -> OpResult<(Option<f64>, Option<f64>)> {
    let start = parse_clock(&req.text("trim_start", "00:00:00.00"))?;
    let end = parse_clock(&req.text("trim_end", "00:00:00.00"))?;
    let end = (end > 0.0).then_some(end);
    if let Some(end) = end {
        if end <= start {
            return Err(OpError::InvalidInput(
                "the trim end must be after the trim start".into(),
            ));
        }
    }
    if let Some(total) = duration {
        if start >= total {
            return Err(OpError::InvalidInput(
                "the trim start is at or after the end of the video".into(),
            ));
        }
    }
    let start = (start > 0.0).then_some(start);
    Ok((start, end.map(|e| duration.map_or(e, |t| e.min(t)))))
}

// ------------------------------------------------------------------ running

/// Renders one video with every chosen setting applied in one FFmpeg run.
pub fn run(req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
    let input = req.single_input()?;
    validate_inputs(&req.inputs, VIDEO_EXTENSIONS, Some("video/"))?;
    let c = container(&req.text("format", "mp4"))?;
    let ff = Ffmpeg::locate()?;
    let duration = ff.duration(input)?;

    let (start, end) = trim_range(req, duration)?;

    // Video: the filter chain runs in this order: crop, resize, rotate, flip, hard subtitles.
    let video_codec = req.text("video_codec", "auto");
    let video_enc = video_encoder(&video_codec, &c)?;
    let mut vf: Vec<String> = Vec::new();
    vf.extend(crop_filter(req)?);
    vf.extend(resize_filter(req)?);
    vf.extend(rotate_filters(req)?);
    vf.extend(flip_filters(req)?);
    let fps = frame_rate(req)?;

    // Subtitles: "copy" keeps the source's subtitle streams; "upload" adds a file.
    let mut subtitle_input: Option<PathBuf> = None;
    let mut subtitle_map: Option<&str> = None;
    let mut subtitle_codec: Option<&str> = None;
    match req.text("add_subtitle", "none").as_str() {
        "none" => {}
        "copy" => {
            subtitle_codec = Some(c.soft_subs.ok_or_else(|| {
                OpError::InvalidInput(format!(
                    "{} cannot hold subtitles; choose another output format or turn subtitles off",
                    c.ext.to_uppercase()
                ))
            })?);
            subtitle_map = Some("0:s:0?");
        }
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
                subtitle_codec = Some(c.soft_subs.ok_or_else(|| {
                    OpError::InvalidInput(format!(
                        "{} cannot hold soft subtitles; choose Hard, or another output format",
                        c.ext.to_uppercase()
                    ))
                })?);
                subtitle_map = Some("1:s:0");
                subtitle_input = Some(path);
            } else {
                vf.push(hard_subtitle_filter(&path));
            }
        }
        other => {
            return Err(OpError::InvalidInput(format!(
                "unsupported subtitle option: {other}"
            )))
        }
    }

    // Audio: removing it drops the stream, so no audio setting applies.
    let remove_audio = req.flag("remove_audio", false);
    let (audio_enc, audio_args, af) = if remove_audio {
        ("", Args::new(), Vec::new())
    } else {
        let (enc, args) = audio_encoder(&req.text("audio_codec", "auto"), &c)?;
        (enc, args, audio_filters(req, duration)?)
    };

    // Copy stores the stream unchanged, so nothing may change it.
    if video_enc == "copy" && (!vf.is_empty() || fps.is_some()) {
        return Err(OpError::InvalidInput(
            "Copy keeps the video as-is, so it cannot be combined with resizing, cropping, rotating, flipping, a frame rate change or hard subtitles; choose another video codec or no change".into(),
        ));
    }
    if audio_enc == "copy" && !af.is_empty() {
        return Err(OpError::InvalidInput(
            "Copy keeps the audio as-is, so it cannot be combined with volume or fades; choose another audio codec".into(),
        ));
    }
    ensure_encoder(&ff, video_enc)?;
    if !remove_audio {
        ensure_encoder(&ff, audio_enc)?;
    }

    let out = reserve_file(
        &req.output_folder_for(input),
        &stem_of(input),
        "converted",
        c.ext,
    )?;
    let mut args = Args::new().pair("-i", input);
    if let Some(sub) = &subtitle_input {
        args = args.pair("-i", sub);
    }
    if let Some(start) = start {
        args = args.pair("-ss", format!("{start:.3}"));
    }
    if let Some(end) = end {
        args = args.pair("-to", format!("{end:.3}"));
    }
    // Explicit maps stop FFmpeg from choosing streams on its own.
    args = args.pair("-map", "0:v:0");
    if !remove_audio {
        args = args.pair("-map", "0:a:0?");
    }
    if let Some(map) = subtitle_map {
        args = args.pair("-map", map);
    }
    if !vf.is_empty() {
        args = args.pair("-vf", vf.join(","));
    }
    if !af.is_empty() {
        args = args.pair("-af", af.join(","));
    }
    args = args.pair("-c:v", video_enc).extend(video_args(video_enc));
    if let Some(rate) = fps {
        args = args.pair("-r", rate);
    }
    if !remove_audio {
        args = args.pair("-c:a", audio_enc).extend(audio_args);
    }
    if let Some(codec) = subtitle_codec {
        args = args.pair("-c:s", codec);
    }
    if c.ext == "mp4" {
        args = args.pair("-movflags", "+faststart");
    }
    let args = args.arg(out.path());

    let total = match (start, end, duration) {
        (_, Some(end), _) => Some(end - start.unwrap_or(0.0)),
        (_, None, Some(total)) => Some(total - start.unwrap_or(0.0)),
        _ => None,
    };
    ff.run_job(ctx, args, total, "encode", (5.0, 100.0))?;
    Ok(vec![out.commit()])
}
