//! Video engine: MP4 conversion, compression (including two-pass fixed size),
//! frame and audio extraction, GIF creation, and Live Photo conversion.
//! All encoding runs through the FFmpeg adapter.

use anybento_core::{
    InputSpec, JobContext, OpError, OpResult, Operation, OperationDescriptor, OperationRequest,
    ParamKind, ParamSpec, Tone,
};
use anybento_ffmpeg::{Args, Ffmpeg};
use anybento_file_manager::{reserve_file, stem_of, validate_inputs, TempWorkspace};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const VIDEO_EXTENSIONS: &[&str] = &["mp4", "mov", "m4v", "mkv", "avi", "webm"];
const AUDIO_BITRATE_KBPS: f64 = 128.0;
/// Below this video bitrate the picture is unusable, so fixed-size encoding refuses.
const MIN_VIDEO_KBPS: f64 = 50.0;

pub fn operations() -> Vec<Arc<dyn Operation>> {
    vec![
        Arc::new(ConvertMp4),
        Arc::new(Compress),
        Arc::new(CompressFixed),
        Arc::new(ExtractPhoto),
        Arc::new(ExtractAudio),
        Arc::new(VideoToGif),
        Arc::new(LiveToGif),
        Arc::new(GifToMp4),
        Arc::new(LiveToMp4),
    ]
}

fn video_input(label: &str, extensions: &[&str]) -> InputSpec {
    InputSpec {
        label: label.into(),
        extensions: extensions.iter().map(|s| (*s).into()).collect(),
        multiple: false,
    }
}

fn number(key: &str, label: &str, default: f64, min: f64, max: f64, step: f64) -> ParamSpec {
    ParamSpec {
        key: key.into(),
        visible_when: Vec::new(),
        help: None,
        label: label.into(),
        kind: ParamKind::Number {
            default,
            min,
            max,
            step,
        },
    }
}

/// Input duration in seconds, from the container. Fails when unknown.
fn required_duration(ff: &Ffmpeg, input: &Path) -> OpResult<f64> {
    ff.duration(input)?.ok_or_else(|| {
        OpError::InvalidInput(format!("cannot read the length of {}", input.display()))
    })
}

/// H.264 + AAC MP4 arguments shared by convert and Live Photo conversion.
fn mp4_args(args: Args) -> Args {
    args.pair("-c:v", "libx264")
        .pair("-preset", "medium")
        .pair("-crf", "23")
        .pair("-pix_fmt", "yuv420p")
        .pair("-c:a", "aac")
        .pair("-b:a", "160k")
        .pair("-movflags", "+faststart")
}

fn mp4_convert(ctx: &JobContext, req: &OperationRequest, tag: &str) -> OpResult<Vec<PathBuf>> {
    let input = req.single_input()?;
    let ff = Ffmpeg::locate()?;
    let duration = ff.duration(input)?;
    let out = reserve_file(&req.output_folder_for(input), &stem_of(input), tag, "mp4")?;
    let args = mp4_args(Args::new().pair("-i", input)).arg(out.path());
    ff.run_job(ctx, args, duration, "encode", (5.0, 100.0))?;
    Ok(vec![out.commit()])
}

/// FFmpeg palette GIF: good colours in a small file.
fn gif_args(args: Args, fps: f64, width: f64) -> Args {
    let filter = format!(
        "fps={fps},scale={width}:-1:flags=lanczos,split[s0][s1];[s0]palettegen=stats_mode=diff[p];[s1][p]paletteuse=dither=bayer"
    );
    args.pair("-vf", filter).pair("-loop", "0")
}

fn gif_convert(ctx: &JobContext, req: &OperationRequest, tag: &str) -> OpResult<Vec<PathBuf>> {
    let input = req.single_input()?;
    let ff = Ffmpeg::locate()?;
    let duration = ff.duration(input)?;
    let fps = req.number("fps", 10.0).clamp(1.0, 30.0);
    let width = req.number("width", 480.0).clamp(16.0, 1920.0).round();
    let out = reserve_file(&req.output_folder_for(input), &stem_of(input), tag, "gif")?;
    let args = gif_args(Args::new().pair("-i", input), fps, width).arg(out.path());
    ff.run_job(ctx, args, duration, "encode", (5.0, 100.0))?;
    Ok(vec![out.commit()])
}

fn fps_width_params() -> Vec<ParamSpec> {
    vec![
        number("fps", "Frame rate (fps)", 10.0, 1.0, 30.0, 1.0),
        number("width", "Width (px)", 480.0, 16.0, 1920.0, 8.0),
    ]
}

// ---------------------------------------------------------- video.convert_mp4

struct ConvertMp4;

impl Operation for ConvertMp4 {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "video.convert_mp4".into(),
            label: "Convert to MP4".into(),
            group: "Video".into(),
            icon: "refresh-cw".into(),
            tone: Tone::Primary,
            input: video_input("Videos", VIDEO_EXTENSIONS),
            params: vec![],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        validate_inputs(&req.inputs, VIDEO_EXTENSIONS, Some("video/"))?;
        mp4_convert(ctx, req, "converted")
    }
}

// ------------------------------------------------------------ video.compress

struct Compress;

impl Operation for Compress {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "video.compress".into(),
            label: "Compress".into(),
            group: "Video".into(),
            icon: "maximize-2".into(),
            tone: Tone::Accent,
            input: video_input("Videos", VIDEO_EXTENSIONS),
            params: vec![number(
                "crf",
                "Quality (CRF, lower is better)",
                28.0,
                18.0,
                35.0,
                1.0,
            )],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, VIDEO_EXTENSIONS, Some("video/"))?;
        let crf = req.number("crf", 28.0).clamp(18.0, 35.0).round() as i64;
        let ff = Ffmpeg::locate()?;
        let duration = ff.duration(input)?;
        let out = reserve_file(
            &req.output_folder_for(input),
            &stem_of(input),
            "compressed",
            "mp4",
        )?;
        let args = Args::new()
            .pair("-i", input)
            .pair("-c:v", "libx264")
            .pair("-preset", "medium")
            .pair("-crf", crf.to_string())
            .pair("-c:a", "aac")
            .pair("-b:a", "128k")
            .pair("-movflags", "+faststart")
            .arg(out.path());
        ff.run_job(ctx, args, duration, "encode", (5.0, 100.0))?;
        Ok(vec![out.commit()])
    }
}

// ---------------------------------------------- video.compress_fixed (2-pass)

struct CompressFixed;

/// Video bitrate (kbps) that fits `target_mb` megabytes in `duration` seconds.
fn fixed_size_video_kbps(target_mb: f64, duration: f64) -> OpResult<f64> {
    let total_kbps = target_mb * 8_000.0 / duration;
    // A 3 % margin for the container overhead keeps the result under the target.
    let video_kbps = (total_kbps * 0.97) - AUDIO_BITRATE_KBPS;
    if video_kbps < MIN_VIDEO_KBPS {
        let min_mb = (MIN_VIDEO_KBPS + AUDIO_BITRATE_KBPS) * duration / 8_000.0 / 0.97;
        return Err(OpError::InvalidInput(format!(
            "a {target_mb:.1} MB target is too small for this {duration:.0} s video; try at least {min_mb:.1} MB"
        )));
    }
    Ok(video_kbps)
}

impl Operation for CompressFixed {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "video.compress_fixed".into(),
            label: "Compress to fixed size".into(),
            group: "Video".into(),
            icon: "frame".into(),
            tone: Tone::Accent,
            input: video_input("Videos", VIDEO_EXTENSIONS),
            params: vec![number(
                "target_mb",
                "Target size (MB)",
                25.0,
                1.0,
                100_000.0,
                1.0,
            )],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, VIDEO_EXTENSIONS, Some("video/"))?;
        let target_mb = req.number("target_mb", 25.0).max(1.0);
        let ff = Ffmpeg::locate()?;
        let duration = required_duration(&ff, input)?;
        let video_kbps = fixed_size_video_kbps(target_mb, duration)?;
        let bitrate = format!("{}k", video_kbps.round() as i64);

        let workspace = TempWorkspace::new()?;
        let passlog = workspace.path().join("pass");
        let passlog_arg = passlog.as_os_str();
        ctx.report(2.0, "pass 1", format!("Analysing at {bitrate}bps"));
        // First pass writes statistics only; FFmpeg's null muxer discards the video.
        let first = Args::new()
            .pair("-i", input)
            .pair("-c:v", "libx264")
            .pair("-b:v", &bitrate)
            .pair("-preset", "medium")
            .pair("-pass", "1")
            .pair("-passlogfile", passlog_arg)
            .arg("-an")
            .pair("-f", "null")
            .arg("-");
        ff.run_job(ctx, first, Some(duration), "pass 1", (2.0, 50.0))?;

        let out = reserve_file(
            &req.output_folder_for(input),
            &stem_of(input),
            "fixed-size",
            "mp4",
        )?;
        let second = Args::new()
            .pair("-i", input)
            .pair("-c:v", "libx264")
            .pair("-b:v", &bitrate)
            .pair("-preset", "medium")
            .pair("-pass", "2")
            .pair("-passlogfile", passlog_arg)
            .pair("-c:a", "aac")
            .pair("-b:a", "128k")
            .pair("-movflags", "+faststart")
            .arg(out.path());
        ff.run_job(ctx, second, Some(duration), "pass 2", (50.0, 100.0))?;

        let size = std::fs::metadata(out.path())?.len() as f64 / 1_000_000.0;
        if size > target_mb {
            ctx.report(
                100.0,
                "done",
                format!("Finished at {size:.1} MB, above the {target_mb:.1} MB target"),
            );
        } else {
            ctx.report(100.0, "done", format!("Finished at {size:.1} MB"));
        }
        Ok(vec![out.commit()])
    }
}

// --------------------------------------------------------- video.extract_photo

struct ExtractPhoto;

impl Operation for ExtractPhoto {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "video.extract_photo".into(),
            label: "Extract Photo".into(),
            group: "Video".into(),
            icon: "image".into(),
            tone: Tone::Neutral,
            input: video_input("Videos", VIDEO_EXTENSIONS),
            params: vec![number("time", "Time (seconds)", 0.0, 0.0, 1_000_000.0, 0.1)],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, VIDEO_EXTENSIONS, Some("video/"))?;
        let time = req.number("time", 0.0).max(0.0);
        let ff = Ffmpeg::locate()?;
        let out = reserve_file(
            &req.output_folder_for(input),
            &stem_of(input),
            "frame",
            "png",
        )?;
        let args = Args::new()
            .pair("-ss", format!("{time:.3}"))
            .pair("-i", input)
            .pair("-frames:v", "1")
            .arg(out.path());
        ff.run_job(ctx, args, None, "frame", (5.0, 100.0))?;
        Ok(vec![out.commit()])
    }
}

// --------------------------------------------------------- video.extract_audio

struct ExtractAudio;

impl Operation for ExtractAudio {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "video.extract_audio".into(),
            label: "Extract Audio".into(),
            group: "Video".into(),
            icon: "play-circle".into(),
            tone: Tone::Neutral,
            input: video_input("Videos", VIDEO_EXTENSIONS),
            params: vec![],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, VIDEO_EXTENSIONS, Some("video/"))?;
        let ff = Ffmpeg::locate()?;
        let duration = ff.duration(input)?;
        let out = reserve_file(
            &req.output_folder_for(input),
            &stem_of(input),
            "audio",
            "m4a",
        )?;
        // Copy the audio stream when it is already AAC; otherwise re-encode it.
        let copy = Args::new()
            .pair("-i", input)
            .arg("-vn")
            .pair("-c:a", "copy")
            .arg(out.path());
        match ff.run_job(ctx, copy, duration, "extract", (5.0, 100.0)) {
            Ok(()) => {}
            Err(OpError::Engine(_)) => {
                ctx.report(5.0, "extract", "Re-encoding audio to AAC");
                let encode = Args::new()
                    .pair("-i", input)
                    .arg("-vn")
                    .pair("-c:a", "aac")
                    .pair("-b:a", "192k")
                    .arg(out.path());
                ff.run_job(ctx, encode, duration, "extract", (5.0, 100.0))?;
            }
            Err(e) => return Err(e),
        }
        Ok(vec![out.commit()])
    }
}

// ----------------------------------------------------------- gif.video_to_gif

struct VideoToGif;

impl Operation for VideoToGif {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "gif.video_to_gif".into(),
            label: "Video to GIF".into(),
            group: "GIF".into(),
            icon: "film".into(),
            tone: Tone::Primary,
            input: video_input("Videos", VIDEO_EXTENSIONS),
            params: fps_width_params(),
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        validate_inputs(&req.inputs, VIDEO_EXTENSIONS, Some("video/"))?;
        gif_convert(ctx, req, "gif")
    }
}

// ----------------------------------------------------------- gif.live_to_gif

struct LiveToGif;

impl Operation for LiveToGif {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "gif.live_to_gif".into(),
            label: "Live Photo to GIF".into(),
            group: "GIF".into(),
            icon: "circle-dot".into(),
            tone: Tone::Primary,
            input: video_input("Live Photo videos (.mov)", &["mov"]),
            params: fps_width_params(),
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        validate_inputs(&req.inputs, &["mov"], Some("video/"))?;
        gif_convert(ctx, req, "live")
    }
}

// --------------------------------------------------------------- gif.to_mp4

struct GifToMp4;

impl Operation for GifToMp4 {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "gif.to_mp4".into(),
            label: "GIF to MP4".into(),
            group: "GIF".into(),
            icon: "arrow-right-from-line".into(),
            tone: Tone::Accent,
            input: video_input("GIFs", &["gif"]),
            params: vec![],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, &["gif"], Some("image/gif"))?;
        let ff = Ffmpeg::locate()?;
        let duration = ff.duration(input)?;
        let out = reserve_file(&req.output_folder_for(input), &stem_of(input), "mp4", "mp4")?;
        // H.264 needs even dimensions, so round the size down to a multiple of 2.
        let args = Args::new()
            .pair("-i", input)
            .pair("-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2")
            .pair("-c:v", "libx264")
            .pair("-crf", "23")
            .pair("-pix_fmt", "yuv420p")
            .pair("-movflags", "+faststart")
            .arg(out.path());
        ff.run_job(ctx, args, duration, "encode", (5.0, 100.0))?;
        Ok(vec![out.commit()])
    }
}

// ----------------------------------------------------------- photo.live_to_mp4

struct LiveToMp4;

impl Operation for LiveToMp4 {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "photo.live_to_mp4".into(),
            label: "Live Photo to MP4".into(),
            group: "Photo".into(),
            icon: "circle-dot".into(),
            tone: Tone::Neutral,
            input: video_input("Live Photo videos (.mov)", &["mov"]),
            params: vec![],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        validate_inputs(&req.inputs, &["mov"], Some("video/"))?;
        mp4_convert(ctx, req, "live")
    }
}

#[cfg(test)]
mod tests {
    use super::fixed_size_video_kbps;

    #[test]
    fn fixed_size_bitrate_fits_the_target() {
        // 25 MB over 600 s: 25 * 8000 / 600 = 333 kbps total, minus 128 kbps audio, with a 3 % margin.
        let kbps = fixed_size_video_kbps(25.0, 600.0).unwrap();
        assert!((kbps - (333.3 * 0.97 - 128.0)).abs() < 0.5, "got {kbps}");
    }

    #[test]
    fn fixed_size_refuses_targets_too_small_for_the_length() {
        let err = fixed_size_video_kbps(1.0, 3_600.0).unwrap_err().to_string();
        assert!(err.contains("too small"), "unexpected error: {err}");
    }
}
