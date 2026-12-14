//! Runs one FFmpeg video filter over an input and writes the result, re-encoded to H.264 with
//! AAC audio when there is sound. Shared by the picture tools (mirror, stabilize, remove area).

use crate::convert::ensure_encoder;
use anybento_core::{JobContext, OpResult, OperationRequest};
use anybento_ffmpeg::{Args, Ffmpeg};
use anybento_file_manager::{extension_lower, reserve_file, stem_of};
use std::path::PathBuf;

/// Applies `filter` to the single input. MP4, MOV and MKV keep their container; other inputs
/// are written as MP4. The output is named `<stem>-<tag>`.
pub(crate) fn run_filter(
    ctx: &JobContext,
    req: &OperationRequest,
    filter: &str,
    tag: &str,
) -> OpResult<Vec<PathBuf>> {
    let input = req.single_input()?;
    let ff = Ffmpeg::locate()?;
    ensure_encoder(&ff, "libx264")?;
    let has_audio = ff.has_audio(input)?;
    let extension = extension_lower(input);
    let container = match extension.as_str() {
        "mp4" | "mov" | "mkv" => extension.as_str(),
        _ => "mp4",
    };
    let out = reserve_file(
        &req.output_folder_for(input),
        &stem_of(input),
        tag,
        container,
    )?;
    let mut args = Args::new()
        .pair("-i", input)
        .pair("-vf", filter)
        .pair("-c:v", "libx264")
        .pair("-preset", "medium")
        .pair("-crf", "23")
        .pair("-pix_fmt", "yuv420p");
    if has_audio {
        args = args.pair("-c:a", "aac").pair("-b:a", "160k");
    }
    if container == "mp4" {
        args = args.pair("-movflags", "+faststart");
    }
    args = args.arg(out.path());
    let duration = ff.duration(input)?;
    ff.run_job(ctx, args, duration, tag, (5.0, 100.0))?;
    Ok(vec![out.commit()])
}
