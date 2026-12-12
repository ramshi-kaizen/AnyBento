//! Video Split: cuts one video in two at a chosen point. Both parts are re-encoded,
//! so each one starts exactly at the split rather than at the nearest keyframe.

use crate::convert::{ensure_encoder, parse_clock};
use crate::VIDEO_EXTENSIONS;
use anybento_core::{
    InputSpec, JobContext, OpError, OpResult, Operation, OperationDescriptor, OperationRequest,
    ParamKind, ParamSpec, Tone,
};
use anybento_ffmpeg::{Args, Ffmpeg};
use anybento_file_manager::{extension_lower, reserve_file, stem_of, validate_inputs};
use std::path::PathBuf;

pub struct Split;

/// Output settings for one part: the picture and sound re-encoded to H.264 and AAC.
/// MP4, MOV and MKV keep their own container; other inputs are written as MP4.
fn encode(args: Args, has_audio: bool, container: &str) -> Args {
    let mut args = args
        .pair("-map", "0:v:0")
        .pair("-c:v", "libx264")
        .pair("-preset", "medium")
        .pair("-crf", "23")
        .pair("-pix_fmt", "yuv420p");
    if has_audio {
        args = args
            .pair("-map", "0:a:0")
            .pair("-c:a", "aac")
            .pair("-b:a", "160k");
    }
    if container == "mp4" {
        args = args.pair("-movflags", "+faststart");
    }
    args
}

impl Operation for Split {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "video.split".into(),
            label: "Split".into(),
            group: "Video".into(),
            icon: "scissors".into(),
            tone: Tone::Accent,
            input: InputSpec {
                label: "Videos".into(),
                extensions: VIDEO_EXTENSIONS.iter().map(|s| (*s).into()).collect(),
                multiple: false,
            },
            params: vec![ParamSpec {
                key: "point".into(),
                visible_when: Vec::new(),
                help: None,
                label: "Split point".into(),
                kind: ParamKind::Text {
                    default: "00:00:00.00".into(),
                    placeholder: "HH:MM:SS.MS".into(),
                },
            }],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, VIDEO_EXTENSIONS, Some("video/"))?;
        let point = parse_clock(&req.text("point", "00:00:00.00"))?;
        let ff = Ffmpeg::locate()?;
        ensure_encoder(&ff, "libx264")?;
        let total = ff.duration(input)?.ok_or_else(|| {
            OpError::InvalidInput(format!(
                "cannot read the length of {}, so the split point cannot be checked",
                input.display()
            ))
        })?;
        if point <= 0.0005 || point >= total - 0.0005 {
            return Err(OpError::InvalidInput(
                "the split point must be inside the video, not at its start or end".into(),
            ));
        }
        let has_audio = ff.has_audio(input)?;
        let extension = extension_lower(input);
        let container = match extension.as_str() {
            "mp4" | "mov" | "mkv" => extension.as_str(),
            _ => "mp4",
        };

        let folder = req.output_folder_for(input);
        let first = reserve_file(&folder, &stem_of(input), "part-1", container)?;
        let second = reserve_file(&folder, &stem_of(input), "part-2", container)?;
        // One FFmpeg run writes both parts: the first ends at the point, the second starts there.
        let args = Args::new()
            .pair("-i", input)
            .extend(encode(
                Args::new().pair("-t", format!("{point:.3}")),
                has_audio,
                container,
            ))
            .arg(first.path())
            .extend(encode(
                Args::new().pair("-ss", format!("{point:.3}")),
                has_audio,
                container,
            ))
            .arg(second.path());
        ff.run_job(ctx, args, Some(total), "split", (5.0, 100.0))?;
        Ok(vec![first.commit(), second.commit()])
    }
}
