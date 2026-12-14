//! Picture tools for video: mirror, stabilize, and removing a watermark from a selected area.

use crate::filtered::run_filter;
use crate::VIDEO_EXTENSIONS;
use anybento_core::{
    InputSpec, JobContext, OpError, OpResult, Operation, OperationDescriptor, OperationRequest,
    ParamKind, ParamSpec, SelectOption, Tone,
};
use anybento_ffmpeg::Ffmpeg;
use anybento_file_manager::validate_inputs;
use std::path::PathBuf;

fn video_input() -> InputSpec {
    InputSpec {
        label: "Videos".into(),
        extensions: VIDEO_EXTENSIONS.iter().map(|s| (*s).into()).collect(),
        multiple: false,
    }
}

fn hidden_text(key: &str) -> ParamSpec {
    ParamSpec {
        key: key.into(),
        visible_when: Vec::new(),
        help: None,
        label: key.into(),
        kind: ParamKind::Text {
            default: "0".into(),
            placeholder: String::new(),
        },
    }
}

// ----------------------------------------------------------------- video.mirror

pub struct Mirror;

impl Operation for Mirror {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "video.mirror".into(),
            label: "Mirror".into(),
            group: "Video".into(),
            icon: "flip-horizontal".into(),
            tone: Tone::Accent,
            input: video_input(),
            params: vec![ParamSpec {
                key: "direction".into(),
                visible_when: Vec::new(),
                help: None,
                label: "Direction".into(),
                kind: ParamKind::Select {
                    default: "horizontal".into(),
                    options: vec![
                        SelectOption {
                            value: "horizontal".into(),
                            label: "Horizontal (left and right)".into(),
                        },
                        SelectOption {
                            value: "vertical".into(),
                            label: "Vertical (top and bottom)".into(),
                        },
                    ],
                },
            }],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        validate_inputs(&req.inputs, VIDEO_EXTENSIONS, Some("video/"))?;
        let filter = match req.text("direction", "horizontal").as_str() {
            "horizontal" => "hflip",
            "vertical" => "vflip",
            _ => {
                return Err(OpError::InvalidInput(
                    "choose horizontal or vertical".into(),
                ))
            }
        };
        run_filter(ctx, req, filter, "mirrored")
    }
}

// ------------------------------------------------------ video.remove_watermark

pub struct RemoveWatermark;

impl Operation for RemoveWatermark {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "video.remove_watermark".into(),
            label: "Remove watermark".into(),
            group: "Video".into(),
            icon: "square-dashed".into(),
            tone: Tone::Accent,
            input: video_input(),
            // The area is drawn on the preview; these hold it as percentages of the frame.
            params: vec![
                hidden_text("rect_x"),
                hidden_text("rect_y"),
                hidden_text("rect_w"),
                hidden_text("rect_h"),
            ],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, VIDEO_EXTENSIONS, Some("video/"))?;
        let rect_x = req.number("rect_x", 0.0).clamp(0.0, 100.0);
        let rect_y = req.number("rect_y", 0.0).clamp(0.0, 100.0);
        let rect_w = req.number("rect_w", 0.0).clamp(0.0, 100.0);
        let rect_h = req.number("rect_h", 0.0).clamp(0.0, 100.0);
        if rect_w <= 0.0 || rect_h <= 0.0 {
            return Err(OpError::InvalidInput(
                "select the area that holds the watermark first".into(),
            ));
        }
        let ff = Ffmpeg::locate()?;
        let (video_w, video_h) = ff.video_size(input)?;
        // delogo needs the area to sit inside the frame, away from its first row and column.
        let x = ((video_w as f64 * rect_x / 100.0).round() as u32).max(1);
        let y = ((video_h as f64 * rect_y / 100.0).round() as u32).max(1);
        let w =
            ((video_w as f64 * rect_w / 100.0).round() as u32).min(video_w.saturating_sub(x + 1));
        let h =
            ((video_h as f64 * rect_h / 100.0).round() as u32).min(video_h.saturating_sub(y + 1));
        if w < 2 || h < 2 {
            return Err(OpError::InvalidInput(
                "the selected area is too small to remove".into(),
            ));
        }
        run_filter(
            ctx,
            req,
            &format!("delogo=x={x}:y={y}:w={w}:h={h}:show=0"),
            "unwatermarked",
        )
    }
}
