//! Video Join: joins several videos into one, in the order listed. Like Audio
//! Merge, each file can keep only a part of itself. Every clip is brought to the
//! first clip's picture size, frame rate and audio format, so the joined parts match.

use crate::VIDEO_EXTENSIONS;
use anybento_core::{
    InputSpec, JobContext, OpError, OpResult, Operation, OperationDescriptor, OperationRequest,
    ParamKind, ParamSpec, SelectOption, Tone,
};
use anybento_ffmpeg::{Args, Ffmpeg};
use anybento_file_manager::{reserve_file, stem_of, validate_inputs};
use std::path::PathBuf;

/// Output containers for the joined video: (value, label). All hold H.264 and AAC.
const JOIN_FORMATS: &[(&str, &str)] = &[("mp4", "MP4"), ("mov", "MOV"), ("mkv", "MKV")];

/// Frame rate every clip is brought to before joining.
const JOIN_FRAME_RATE: u32 = 30;
/// Sample rate every clip's audio is brought to before joining.
const JOIN_SAMPLE_RATE: u32 = 48_000;

/// A part of one input to keep, in seconds.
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

/// What to cut from one file: where it starts, and how long it plays (None = unknown).
struct Part {
    start: Option<f64>,
    length: Option<f64>,
}

pub struct Join;

impl Operation for Join {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "video.join".into(),
            label: "Join".into(),
            group: "Video".into(),
            icon: "link".into(),
            tone: Tone::Neutral,
            input: InputSpec {
                label: "Videos".into(),
                extensions: VIDEO_EXTENSIONS.iter().map(|s| (*s).into()).collect(),
                multiple: true,
            },
            params: vec![ParamSpec {
                key: "format".into(),
                visible_when: Vec::new(),
                help: None,
                label: "Output format".into(),
                kind: ParamKind::Select {
                    default: "mp4".into(),
                    options: JOIN_FORMATS
                        .iter()
                        .map(|(value, label)| SelectOption {
                            value: (*value).into(),
                            label: (*label).into(),
                        })
                        .collect(),
                },
            }],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        validate_inputs(&req.inputs, VIDEO_EXTENSIONS, Some("video/"))?;
        if req.inputs.len() < 2 {
            return Err(OpError::InvalidInput(
                "choose at least two videos to join".into(),
            ));
        }
        let segments = parse_segments(&req.text("ranges", ""), req.inputs.len())?;
        let format = req.text("format", "mp4");
        let extension = JOIN_FORMATS
            .iter()
            .find(|(value, _)| *value == format)
            .map(|(value, _)| *value)
            .ok_or_else(|| OpError::InvalidInput(format!("unsupported output format: {format}")))?;
        let ff = Ffmpeg::locate()?;

        // A clip without audio gets silence of its own length, so the audio stays in step.
        let audio: Vec<bool> = req
            .inputs
            .iter()
            .map(|path| ff.has_audio(path))
            .collect::<OpResult<_>>()?;
        let with_audio = audio.iter().any(|has| *has);

        // Every clip is scaled and padded to the first clip's size, rounded to even numbers.
        let (w, h) = ff.video_size(&req.inputs[0])?;
        let (w, h) = ((w & !1).max(2), (h & !1).max(2));

        let mut parts = Vec::with_capacity(req.inputs.len());
        for (path, segment) in req.inputs.iter().zip(segments) {
            let duration = ff.duration(path)?;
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

        let first = &req.inputs[0];
        let out = reserve_file(
            &req.output_folder_for(first),
            &stem_of(first),
            "joined",
            extension,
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

        // Each clip: picture scaled and padded to one size, one frame rate and one
        // pixel format; audio at one sample rate and layout. Then concatenate.
        let count = req.inputs.len();
        let mut filter = String::new();
        for i in 0..count {
            filter.push_str(&format!(
                "[{i}:v]scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps={JOIN_FRAME_RATE},format=yuv420p[v{i}];"
            ));
            if with_audio {
                if audio[i] {
                    filter.push_str(&format!(
                        "[{i}:a]aresample={JOIN_SAMPLE_RATE},aformat=channel_layouts=stereo[a{i}];"
                    ));
                } else {
                    let length = parts[i].length.ok_or_else(|| {
                        OpError::InvalidInput(format!(
                            "cannot read the length of {}, so its silence cannot be sized",
                            req.inputs[i].display()
                        ))
                    })?;
                    filter.push_str(&format!(
                        "anullsrc=r={JOIN_SAMPLE_RATE}:cl=stereo,atrim=duration={length:.3},asetpts=N/SR/TB[a{i}];"
                    ));
                }
            }
        }
        for i in 0..count {
            filter.push_str(&format!("[v{i}]"));
            if with_audio {
                filter.push_str(&format!("[a{i}]"));
            }
        }
        filter.push_str(&format!(
            "concat=n={count}:v=1:a={}[v][a]",
            if with_audio { 1 } else { 0 }
        ));

        args = args
            .pair("-filter_complex", filter)
            .pair("-map", "[v]")
            .pair("-c:v", "libx264")
            .pair("-preset", "medium")
            .pair("-crf", "23")
            .pair("-pix_fmt", "yuv420p");
        if with_audio {
            args = args
                .pair("-map", "[a]")
                .pair("-c:a", "aac")
                .pair("-b:a", "160k");
        }
        if extension == "mp4" {
            args = args.pair("-movflags", "+faststart");
        }
        let args = args.arg(out.path());
        ff.run_job(ctx, args, total, "join", (5.0, 100.0))?;
        Ok(vec![out.commit()])
    }
}
