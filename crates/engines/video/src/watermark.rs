//! Video Watermark: lays a still image over the video. The image's width is a share of the
//! video's width, and its X and Y sliders place it across the free space, as the preview shows.

use crate::convert::ensure_encoder;
use crate::VIDEO_EXTENSIONS;
use anybento_core::{
    InputSpec, JobContext, OpError, OpResult, Operation, OperationDescriptor, OperationRequest,
    ParamKind, ParamSpec, Tone,
};
use anybento_ffmpeg::{Args, Ffmpeg};
use anybento_file_manager::{extension_lower, reserve_file, stem_of, validate_inputs};
use std::path::PathBuf;

pub struct Watermark;

const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp"];

fn slider(key: &str, label: &str, default: f64, min: f64, max: f64) -> ParamSpec {
    ParamSpec {
        key: key.into(),
        visible_when: Vec::new(),
        help: None,
        label: label.into(),
        kind: ParamKind::Slider {
            default,
            min,
            max,
            step: 1.0,
            help: String::new(),
        },
    }
}

impl Operation for Watermark {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "video.watermark".into(),
            label: "Add watermark".into(),
            group: "Video".into(),
            icon: "image".into(),
            tone: Tone::Accent,
            input: InputSpec {
                label: "Videos".into(),
                extensions: VIDEO_EXTENSIONS.iter().map(|s| (*s).into()).collect(),
                multiple: false,
            },
            params: vec![
                ParamSpec {
                    key: "watermark".into(),
                    visible_when: Vec::new(),
                    help: None,
                    label: "Watermark image".into(),
                    kind: ParamKind::File {
                        default: String::new(),
                        extensions: IMAGE_EXTENSIONS.iter().map(|s| (*s).into()).collect(),
                    },
                },
                slider("size", "Image size (% of video width)", 20.0, 1.0, 100.0),
                slider("position_x", "Image X position (%)", 50.0, 0.0, 100.0),
                slider("position_y", "Image Y position (%)", 90.0, 0.0, 100.0),
            ],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, VIDEO_EXTENSIONS, Some("video/"))?;
        let image_text = req.text("watermark", "");
        if image_text.trim().is_empty() {
            return Err(OpError::InvalidInput(
                "choose an image to use as the watermark".into(),
            ));
        }
        let image = PathBuf::from(image_text.trim());
        if !image.is_file() {
            return Err(OpError::InvalidInput(
                "the watermark image could not be found".into(),
            ));
        }
        validate_inputs(
            std::slice::from_ref(&image),
            IMAGE_EXTENSIONS,
            Some("image/"),
        )?;
        let size = req.number("size", 20.0).clamp(1.0, 100.0);
        let share_x = req.number("position_x", 50.0).clamp(0.0, 100.0) / 100.0;
        let share_y = req.number("position_y", 90.0).clamp(0.0, 100.0) / 100.0;

        let ff = Ffmpeg::locate()?;
        ensure_encoder(&ff, "libx264")?;
        let (video_w, video_h) = ff.video_size(input)?;
        let (image_w, image_h) = ff.video_size(image.as_path())?;
        // Even width for the encoder; the height keeps the image's own proportions.
        let mark_w = (((video_w as f64 * size / 100.0) / 2.0).round() as u32 * 2).max(2);
        let mark_h = (image_h as f64 * mark_w as f64 / image_w as f64).round() as u32;
        let x = ((video_w.saturating_sub(mark_w)) as f64 * share_x).round() as u32;
        let y = ((video_h.saturating_sub(mark_h)) as f64 * share_y).round() as u32;

        let has_audio = ff.has_audio(input)?;
        let extension = extension_lower(input);
        let container = match extension.as_str() {
            "mp4" | "mov" | "mkv" => extension.as_str(),
            _ => "mp4",
        };
        let filter = format!(
            "[1:v]format=rgba,scale={mark_w}:-2[mark];[0:v][mark]overlay=x={x}:y={y}[outv]"
        );

        let out = reserve_file(
            &req.output_folder_for(input),
            &stem_of(input),
            "watermarked",
            container,
        )?;
        let mut args = Args::new()
            .pair("-i", input)
            .pair("-i", image.as_path())
            .pair("-filter_complex", filter)
            .pair("-map", "[outv]")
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
        args = args.arg(out.path());
        let duration = ff.duration(input)?;
        ff.run_job(ctx, args, duration, "watermark", (5.0, 100.0))?;
        Ok(vec![out.commit()])
    }
}
