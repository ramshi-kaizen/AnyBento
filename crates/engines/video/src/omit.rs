//! Video Omit: removes the selected part of a video and joins what is left into one file.
//! The result is re-encoded, so the joins are exact rather than on the nearest keyframe.

use crate::convert::{ensure_encoder, parse_clock};
use crate::VIDEO_EXTENSIONS;
use anybento_core::{
    InputSpec, JobContext, OpError, OpResult, Operation, OperationDescriptor, OperationRequest,
    ParamKind, ParamSpec, Tone,
};
use anybento_ffmpeg::{Args, Ffmpeg};
use anybento_file_manager::{extension_lower, reserve_file, stem_of, validate_inputs};
use std::path::PathBuf;

pub struct Omit;

fn text_param(key: &str, label: &str, default: &str, placeholder: &str) -> ParamSpec {
    ParamSpec {
        key: key.into(),
        visible_when: Vec::new(),
        help: None,
        label: label.into(),
        kind: ParamKind::Text {
            default: default.into(),
            placeholder: placeholder.into(),
        },
    }
}

impl Operation for Omit {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "video.omit".into(),
            label: "Omit".into(),
            group: "Video".into(),
            icon: "eraser".into(),
            tone: Tone::Accent,
            input: InputSpec {
                label: "Videos".into(),
                extensions: VIDEO_EXTENSIONS.iter().map(|s| (*s).into()).collect(),
                multiple: false,
            },
            params: vec![
                text_param("start", "Start", "00:00:00.00", "HH:MM:SS.MS"),
                text_param("end", "End", "", "HH:MM:SS.MS (empty = end)"),
            ],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, VIDEO_EXTENSIONS, Some("video/"))?;
        let start = parse_clock(&req.text("start", "00:00:00.00"))?;
        let ff = Ffmpeg::locate()?;
        ensure_encoder(&ff, "libx264")?;
        let duration = ff.duration(input)?;
        let end_text = req.text("end", "");
        let mut end = if end_text.trim().is_empty() {
            duration.ok_or_else(|| {
                OpError::InvalidInput(
                    "cannot read the length of this video; enter an end time".into(),
                )
            })?
        } else {
            parse_clock(&end_text)?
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
                "the selection covers the whole video, so nothing would be left".into(),
            ));
        }

        let has_audio = ff.has_audio(input)?;
        let extension = extension_lower(input);
        let container = match extension.as_str() {
            "mp4" | "mov" | "mkv" => extension.as_str(),
            _ => "mp4",
        };

        // One chain per kept piece, each restarted at zero, then joined in order.
        let mut pieces: Vec<(String, Option<String>)> = Vec::new();
        if keep_head {
            pieces.push((
                format!("trim=end={start:.3},setpts=PTS-STARTPTS"),
                has_audio.then(|| format!("atrim=end={start:.3},asetpts=PTS-STARTPTS")),
            ));
        }
        if keep_tail {
            pieces.push((
                format!("trim=start={end:.3},setpts=PTS-STARTPTS"),
                has_audio.then(|| format!("atrim=start={end:.3},asetpts=PTS-STARTPTS")),
            ));
        }
        let mut chains = Vec::new();
        let mut joins = String::new();
        for (i, (video, audio)) in pieces.iter().enumerate() {
            chains.push(format!("[0:v]{video}[v{i}]"));
            joins.push_str(&format!("[v{i}]"));
            if let Some(audio) = audio {
                chains.push(format!("[0:a]{audio}[a{i}]"));
                joins.push_str(&format!("[a{i}]"));
            }
        }
        let n = pieces.len();
        let concat = if has_audio {
            format!("{joins}concat=n={n}:v=1:a=1[outv][outa]")
        } else {
            format!("{joins}concat=n={n}:v=1:a=0[outv]")
        };
        let filter = format!("{};{concat}", chains.join(";"));

        // What is left: the whole length minus the removed part.
        let remaining = duration.map(|total| total - (end - start));
        let out = reserve_file(
            &req.output_folder_for(input),
            &stem_of(input),
            "omitted",
            container,
        )?;
        let mut args = Args::new()
            .pair("-i", input)
            .pair("-filter_complex", filter)
            .pair("-map", "[outv]")
            .pair("-c:v", "libx264")
            .pair("-preset", "medium")
            .pair("-crf", "23")
            .pair("-pix_fmt", "yuv420p");
        if has_audio {
            args = args
                .pair("-map", "[outa]")
                .pair("-c:a", "aac")
                .pair("-b:a", "160k");
        }
        if container == "mp4" {
            args = args.pair("-movflags", "+faststart");
        }
        args = args.arg(out.path());
        ff.run_job(ctx, args, remaining, "omit", (5.0, 100.0))?;
        Ok(vec![out.commit()])
    }
}
