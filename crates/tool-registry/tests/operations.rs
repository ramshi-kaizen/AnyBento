//! Runs every operation through the registry on real sample files.
//! FFmpeg-based tests are skipped with a message when FFmpeg is not installed.

use anybento_core::{CancelToken, JobContext, OperationRequest, Progress};
use anybento_file_manager::TempWorkspace;
use anybento_tool_registry::default_registry;
use image::{Rgb, RgbImage};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

fn ffmpeg_available() -> bool {
    let ok = Command::new("ffmpeg")
        .arg("-version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !ok {
        eprintln!("skipping: ffmpeg is not installed");
    }
    ok
}

fn ffmpeg(args: &[&str]) {
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(args)
        .status()
        .expect("ffmpeg runs");
    assert!(status.success(), "ffmpeg failed to create sample {args:?}");
}

/// Creates small sample media in `dir`.
fn make_media(dir: &Path) {
    let mp4 = dir.join("sample.mp4");
    let mov = dir.join("sample.mov");
    let video = [
        "-f",
        "lavfi",
        "-i",
        "testsrc=duration=2:size=320x240:rate=10",
        "-f",
        "lavfi",
        "-i",
        "sine=duration=2",
    ];
    for target in [&mp4, &mov] {
        let mut args: Vec<&str> = video.to_vec();
        args.extend([
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ]);
        args.push(target.to_str().unwrap());
        ffmpeg(&args);
    }
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc=duration=1:size=160x120:rate=8",
        dir.join("sample.gif").to_str().unwrap(),
    ]);
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "sine=duration=2",
        dir.join("sample.wav").to_str().unwrap(),
    ]);
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=880:duration=1",
        dir.join("sample2.wav").to_str().unwrap(),
    ]);
}

/// Creates a small gradient image as PNG and JPEG.
fn make_images(dir: &Path) {
    let img = RgbImage::from_fn(120, 80, |x, y| Rgb([(x * 2) as u8, (y * 3) as u8, 128]));
    img.save(dir.join("sample.png")).unwrap();
    img.save(dir.join("sample.jpg")).unwrap();
    img.save(dir.join("sample2.png")).unwrap();
}

fn request(inputs: &[PathBuf], output_dir: &Path, params: Value) -> OperationRequest {
    OperationRequest {
        inputs: inputs.to_vec(),
        output_dir: Some(output_dir.to_path_buf()),
        params: params.as_object().cloned().unwrap_or_default(),
    }
}

/// Runs an operation and checks that every output exists and is not empty.
fn run(id: &str, req: OperationRequest) -> Vec<PathBuf> {
    let registry = default_registry();
    let operation = registry
        .get(id)
        .unwrap_or_else(|| panic!("{id} is not registered"));
    let ctx = JobContext::new(CancelToken::new(), Arc::new(|_: Progress| {}));
    let outputs = operation
        .run(&req, &ctx)
        .unwrap_or_else(|e| panic!("{id} failed: {e}"));
    assert!(!outputs.is_empty(), "{id} produced no outputs");
    for output in &outputs {
        if output.is_dir() {
            continue;
        }
        let size = fs::metadata(output)
            .unwrap_or_else(|_| panic!("{id} did not write {}", output.display()))
            .len();
        assert!(size > 0, "{id} wrote an empty file: {}", output.display());
    }
    outputs
}

fn ext_of(path: &Path) -> String {
    path.extension().unwrap().to_string_lossy().into_owned()
}

#[test]
fn registry_holds_every_operation_once() {
    let registry = default_registry();
    let descriptors = registry.descriptors();
    assert_eq!(descriptors.len(), 27);
    let ids: HashSet<_> = descriptors.iter().map(|d| d.id.clone()).collect();
    assert_eq!(ids.len(), 27, "operation ids must be unique");

    let mut per_group = std::collections::BTreeMap::new();
    for d in &descriptors {
        *per_group.entry(d.group.as_str()).or_insert(0) += 1;
    }
    assert_eq!(per_group["Video"], 7);
    assert_eq!(per_group["Audio"], 9);
    assert_eq!(per_group["PDF"], 1);
    assert_eq!(per_group["Archive"], 2);
    assert_eq!(per_group["Photo"], 4);
    assert_eq!(per_group["GIF"], 4);
}

/// Reads one ffprobe value of the first stream of a kind, such as "width" of "v".
fn probe(path: &Path, stream: &str, entry: &str) -> String {
    let output = std::process::Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", stream, "-show_entries"])
        .arg(format!("stream={entry}"))
        .args(["-of", "csv=p=0"])
        .arg(path)
        .output()
        .expect("ffprobe runs");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

#[test]
fn video_convert_defaults_to_mp4() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let out = run(
        "video.convert",
        request(&[ws.path().join("sample.mov")], ws.path(), json!({})),
    );
    assert_eq!(ext_of(&out[0]), "mp4");
}

#[test]
fn video_convert_writes_each_container() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let input = vec![ws.path().join("sample.mov")];
    for format in ["mkv", "avi", "mov", "flv", "webm", "3gp"] {
        let out = run(
            "video.convert",
            request(&input, ws.path(), json!({ "format": format })),
        );
        assert_eq!(ext_of(&out[0]), format, "{format}");
    }
}

#[test]
fn video_convert_custom_size_and_removed_audio() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let input = vec![ws.path().join("sample.mov")];
    let out = run(
        "video.convert",
        request(
            &input,
            ws.path(),
            json!({
                "resize": "resolution",
                "resolution": "custom",
                "custom_width": 320,
                "custom_height": 240,
                "fit": "scale",
                "remove_audio": true,
            }),
        ),
    );
    assert_eq!(probe(&out[0], "v:0", "width"), "320");
    assert_eq!(probe(&out[0], "v:0", "height"), "240");
    assert_eq!(
        probe(&out[0], "a", "codec_name"),
        "",
        "audio was not removed"
    );
}

#[test]
fn video_convert_trims_and_refuses_copy_with_changes() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let input = vec![ws.path().join("sample.mov")];
    let out = run(
        "video.convert",
        request(
            &input,
            ws.path(),
            json!({ "trim_start": "00:00:00.50", "trim_end": "00:00:01.50" }),
        ),
    );
    let len: f64 = probe(&out[0], "v:0", "duration").parse().unwrap_or(0.0);
    assert!((len - 1.0).abs() < 0.15, "trim gave {len:.2}s");

    let registry = default_registry();
    let op = registry.get("video.convert").unwrap();
    let ctx = JobContext::new(CancelToken::new(), Arc::new(|_: Progress| {}));
    let refused = op.run(
        &request(
            &input,
            ws.path(),
            json!({ "video_codec": "copy", "rotate": "90" }),
        ),
        &ctx,
    );
    assert!(refused.is_err(), "copy with rotation should be refused");
}

#[test]
fn video_compress() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    run(
        "video.compress",
        request(
            &[ws.path().join("sample.mp4")],
            ws.path(),
            json!({ "crf": "30" }),
        ),
    );
}

#[test]
fn video_extract_photo() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let out = run(
        "video.extract_photo",
        request(
            &[ws.path().join("sample.mp4")],
            ws.path(),
            json!({ "time": 0.5 }),
        ),
    );
    assert_eq!(ext_of(&out[0]), "png");
}

#[test]
fn video_extract_audio() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    run(
        "video.extract_audio",
        request(&[ws.path().join("sample.mp4")], ws.path(), json!({})),
    );
}

#[test]
fn gif_video_to_gif() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let out = run(
        "gif.video_to_gif",
        request(
            &[ws.path().join("sample.mp4")],
            ws.path(),
            json!({ "fps": 5, "width": 160 }),
        ),
    );
    assert_eq!(ext_of(&out[0]), "gif");
}

#[test]
fn gif_live_photo_to_gif() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    run(
        "gif.live_to_gif",
        request(&[ws.path().join("sample.mov")], ws.path(), json!({})),
    );
}

#[test]
fn gif_to_mp4() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let out = run(
        "gif.to_mp4",
        request(&[ws.path().join("sample.gif")], ws.path(), json!({})),
    );
    assert_eq!(ext_of(&out[0]), "mp4");
}

#[test]
fn photo_live_photo_to_mp4() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    run(
        "photo.live_to_mp4",
        request(&[ws.path().join("sample.mov")], ws.path(), json!({})),
    );
}

#[test]
fn photo_convert() {
    let ws = TempWorkspace::new().unwrap();
    make_images(ws.path());
    let out = run(
        "photo.convert",
        request(
            &[ws.path().join("sample.png")],
            ws.path(),
            json!({ "format": "jpg" }),
        ),
    );
    assert_eq!(ext_of(&out[0]), "jpg");
}

#[test]
fn photo_compress_and_scale() {
    let ws = TempWorkspace::new().unwrap();
    make_images(ws.path());
    let out = run(
        "photo.compress_scale",
        request(
            &[ws.path().join("sample.jpg")],
            ws.path(),
            json!({ "scale": 50, "quality": 70 }),
        ),
    );
    let (w, h) = image::image_dimensions(&out[0]).unwrap();
    assert_eq!((w, h), (60, 40));
}

#[test]
fn photo_resize_to_fixed_size() {
    let ws = TempWorkspace::new().unwrap();
    make_images(ws.path());
    let out = run(
        "photo.resize_fixed",
        request(
            &[ws.path().join("sample.png")],
            ws.path(),
            json!({ "width": 100, "height": 100 }),
        ),
    );
    assert_eq!(image::image_dimensions(&out[0]).unwrap(), (100, 100));
}

#[test]
fn gif_extract_photo() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let out = run(
        "gif.extract_photo",
        request(
            &[ws.path().join("sample.gif")],
            ws.path(),
            json!({ "frame": 2 }),
        ),
    );
    assert_eq!(ext_of(&out[0]), "png");
}

#[test]
fn audio_convert() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let out = run(
        "audio.convert",
        request(
            &[ws.path().join("sample.wav")],
            ws.path(),
            json!({ "format": "mp3" }),
        ),
    );
    assert_eq!(ext_of(&out[0]), "mp3");
}

#[test]
fn audio_trim() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let out = run(
        "audio.trim",
        request(
            &[ws.path().join("sample.wav")],
            ws.path(),
            json!({ "start": "0.2", "end": "00:00:01" }),
        ),
    );
    assert_eq!(ext_of(&out[0]), "wav");
}

#[test]
fn audio_concat() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let inputs = [ws.path().join("sample.wav"), ws.path().join("sample2.wav")];
    let out = run(
        "audio.concat",
        request(&inputs, ws.path(), json!({ "format": "wav" })),
    );
    assert_eq!(ext_of(&out[0]), "wav");
}

#[test]
fn pdf_from_images_makes_one_page_per_image() {
    let ws = TempWorkspace::new().unwrap();
    make_images(ws.path());
    let inputs = [ws.path().join("sample.png"), ws.path().join("sample.jpg")];
    let out = run("pdf.from_images", request(&inputs, ws.path(), json!({})));
    let doc = lopdf::Document::load(&out[0]).expect("output is a readable PDF");
    assert_eq!(doc.get_pages().len(), 2);
}

#[test]
fn archive_archive_then_unzip_round_trip() {
    let ws = TempWorkspace::new().unwrap();
    make_images(ws.path());
    let inputs = [ws.path().join("sample.png"), ws.path().join("sample.jpg")];
    let zip_out = run(
        "archive.archive",
        request(&inputs, ws.path(), json!({ "name": "bundle" })),
    );
    assert_eq!(zip_out[0].file_name().unwrap(), "bundle.zip");

    let extracted = run("archive.unzip", request(&zip_out, ws.path(), json!({})));
    assert!(extracted[0].join("sample.png").is_file());
    assert!(extracted[0].join("sample.jpg").is_file());
}

#[test]
fn archive_unzip_tar_zstd() {
    let ws = TempWorkspace::new().unwrap();
    make_images(ws.path());
    let archive_path = ws.path().join("bundle.tar.zst");
    {
        let encoder =
            zstd::stream::write::Encoder::new(File::create(&archive_path).unwrap(), 3).unwrap();
        let mut builder = tar::Builder::new(encoder);
        builder
            .append_path_with_name(ws.path().join("sample.png"), "inner/sample.png")
            .unwrap();
        builder.into_inner().unwrap().finish().unwrap();
    }
    let extracted = run(
        "archive.unzip",
        request(&[archive_path], ws.path(), json!({})),
    );
    assert!(extracted[0].join("inner").join("sample.png").is_file());
}

#[test]
fn archive_unzip_refuses_paths_that_escape_the_folder() {
    let ws = TempWorkspace::new().unwrap();
    let archive_path = ws.path().join("evil.zip");
    {
        let mut writer = zip::ZipWriter::new(File::create(&archive_path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file("../escaped.txt", options).unwrap();
        std::io::Write::write_all(&mut writer, b"nope").unwrap();
        writer.finish().unwrap();
    }
    let registry = default_registry();
    let op = registry.get("archive.unzip").unwrap();
    let ctx = JobContext::new(CancelToken::new(), Arc::new(|_: Progress| {}));
    let req = request(&[archive_path], ws.path(), json!({}));
    assert!(op.run(&req, &ctx).is_err(), "unsafe entry must be refused");
    assert!(!ws.path().parent().unwrap().join("escaped.txt").exists());
    assert!(!ws.path().join("escaped.txt").exists());
}

#[test]
fn outputs_never_overwrite_existing_files() {
    let ws = TempWorkspace::new().unwrap();
    make_images(ws.path());
    let first = run(
        "photo.convert",
        request(
            &[ws.path().join("sample.png")],
            ws.path(),
            json!({ "format": "jpg" }),
        ),
    );
    let second = run(
        "photo.convert",
        request(
            &[ws.path().join("sample.png")],
            ws.path(),
            json!({ "format": "jpg" }),
        ),
    );
    assert_ne!(first[0], second[0]);
    assert!(first[0].is_file() && second[0].is_file());
}

#[test]
fn audio_convert_every_offered_format() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let formats = [
        ("aac", "aac"),
        ("aiff", "aiff"),
        ("alac", "m4a"),
        ("amr", "amr"),
        ("flac", "flac"),
        ("m4a", "m4a"),
        ("mp3", "mp3"),
        ("ogg", "ogg"),
        ("wav", "wav"),
        ("wma", "wma"),
    ];
    for (format, ext) in formats {
        let registry = default_registry();
        let op = registry.get("audio.convert").unwrap();
        let ctx = JobContext::new(CancelToken::new(), Arc::new(|_: Progress| {}));
        let req = request(
            &[ws.path().join("sample.wav")],
            ws.path(),
            json!({ "format": format }),
        );
        match op.run(&req, &ctx) {
            Ok(out) => assert_eq!(ext_of(&out[0]), ext, "wrong extension for {format}"),
            // AMR-NB needs an FFmpeg built with libopencore-amrnb; the app must say so clearly.
            Err(e) => {
                let message = e.to_string();
                assert!(
                    format == "amr" && message.contains("libopencore_amrnb"),
                    "{format} failed: {message}"
                );
            }
        }
    }
}

#[test]
fn audio_convert_with_volume_fades_and_reverse() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let out = run(
        "audio.convert",
        request(
            &[ws.path().join("sample.wav")],
            ws.path(),
            json!({
                "format": "wav",
                "codec": "pcm_s24le",
                "volume": 50,
                "fade_in": true,
                "fade_out": true,
                "reverse": true
            }),
        ),
    );
    assert_eq!(ext_of(&out[0]), "wav");
}

#[test]
fn audio_convert_copy_refuses_effects() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let registry = default_registry();
    let op = registry.get("audio.convert").unwrap();
    let ctx = JobContext::new(CancelToken::new(), Arc::new(|_: Progress| {}));
    let req = request(
        &[ws.path().join("sample.wav")],
        ws.path(),
        json!({ "format": "wav", "codec": "copy", "volume": 50 }),
    );
    let err = op.run(&req, &ctx).unwrap_err().to_string();
    assert!(err.contains("Copy"), "unexpected error: {err}");
}

#[test]
fn audio_compressor_mp3_targets_a_share_of_the_size() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let mp3 = ws.path().join("sample.mp3");
    ffmpeg(&[
        "-i",
        ws.path().join("sample.wav").to_str().unwrap(),
        "-b:a",
        "320k",
        mp3.to_str().unwrap(),
    ]);
    let input_size = fs::metadata(&mp3).unwrap().len();
    let out = run(
        "audio.compress",
        request(
            &[mp3],
            ws.path(),
            json!({ "input_type": "mp3", "percentage": 40 }),
        ),
    );
    assert_eq!(ext_of(&out[0]), "mp3");
    assert!(
        fs::metadata(&out[0]).unwrap().len() < input_size,
        "output should be smaller than the input"
    );
}

#[test]
fn audio_compressor_wav_writes_flac() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let wav = ws.path().join("sample.wav");
    let input_size = fs::metadata(&wav).unwrap().len();
    let out = run(
        "audio.compress",
        request(
            &[wav],
            ws.path(),
            json!({ "input_type": "wav", "level": "strong" }),
        ),
    );
    assert_eq!(ext_of(&out[0]), "flac");
    assert!(fs::metadata(&out[0]).unwrap().len() < input_size);
}

#[test]
fn audio_compressor_mp3_targets_a_size_in_mb() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let mp3 = ws.path().join("sample.mp3");
    ffmpeg(&[
        "-i",
        ws.path().join("sample.wav").to_str().unwrap(),
        "-b:a",
        "320k",
        mp3.to_str().unwrap(),
    ]);
    let input_size = fs::metadata(&mp3).unwrap().len();
    let out = run(
        "audio.compress",
        request(
            &[mp3],
            ws.path(),
            json!({ "input_type": "mp3", "method": "size_mb", "size_mb": "0.02" }),
        ),
    );
    assert!(fs::metadata(&out[0]).unwrap().len() < input_size);
}

#[test]
fn audio_compressor_mp3_quality_levels() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let mp3 = ws.path().join("sample.mp3");
    ffmpeg(&[
        "-i",
        ws.path().join("sample.wav").to_str().unwrap(),
        mp3.to_str().unwrap(),
    ]);
    for quality in ["high", "medium", "low"] {
        let out = run(
            "audio.compress",
            request(
                std::slice::from_ref(&mp3),
                ws.path(),
                json!({ "input_type": "mp3", "method": "quality", "quality": quality }),
            ),
        );
        assert_eq!(ext_of(&out[0]), "mp3");
    }
}

#[test]
fn audio_compressor_mb_target_requires_a_value() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let mp3 = ws.path().join("sample.mp3");
    ffmpeg(&[
        "-i",
        ws.path().join("sample.wav").to_str().unwrap(),
        mp3.to_str().unwrap(),
    ]);
    let registry = default_registry();
    let op = registry.get("audio.compress").unwrap();
    let ctx = JobContext::new(CancelToken::new(), Arc::new(|_: Progress| {}));
    let req = request(
        &[mp3],
        ws.path(),
        json!({ "input_type": "mp3", "method": "size_mb", "size_mb": "" }),
    );
    let err = op.run(&req, &ctx).unwrap_err().to_string();
    assert!(
        err.contains("enter the target size"),
        "unexpected error: {err}"
    );
}

#[test]
fn audio_waveform_reports_length_and_peaks() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let wave = anybento_engine_audio::waveform(&ws.path().join("sample.wav"), 64).unwrap();
    assert!(
        (wave.duration - 2.0).abs() < 0.05,
        "duration was {}",
        wave.duration
    );
    assert_eq!(wave.peaks.len(), 64);
    let top = wave.peaks.iter().copied().fold(0.0f32, f32::max);
    assert!(
        (top - 1.0).abs() < 1e-6,
        "peaks should be normalised, top was {top}"
    );
}

#[test]
fn audio_merge_cuts_each_selection_before_joining() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let inputs = [ws.path().join("sample.wav"), ws.path().join("sample2.wav")];
    // First file: 0.5 s to 1.5 s (1 s). Second file: whole (1 s). Total about 2 s.
    let out = run(
        "audio.concat",
        request(
            &inputs,
            ws.path(),
            json!({ "format": "wav", "ranges": "[{\"start\":0.5,\"end\":1.5},null]" }),
        ),
    );
    let wave = anybento_engine_audio::waveform(&out[0], 16).unwrap();
    assert!(
        (wave.duration - 2.0).abs() < 0.1,
        "merged length was {}",
        wave.duration
    );
}

#[test]
fn audio_merge_refuses_an_empty_selection() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let inputs = [ws.path().join("sample.wav"), ws.path().join("sample2.wav")];
    let registry = default_registry();
    let op = registry.get("audio.concat").unwrap();
    let ctx = JobContext::new(CancelToken::new(), Arc::new(|_: Progress| {}));
    let req = request(
        &inputs,
        ws.path(),
        json!({ "format": "wav", "ranges": "[{\"start\":1.5,\"end\":0.5},null]" }),
    );
    let err = op.run(&req, &ctx).unwrap_err().to_string();
    assert!(err.contains("empty"), "unexpected error: {err}");
}

/// Length of an audio file in seconds, read with ffprobe.
fn audio_seconds(path: &Path) -> f64 {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .expect("ffprobe runs");
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .expect("duration")
}

#[test]
fn audio_speed_changes_length_and_keeps_format() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let input = vec![ws.path().join("sample.wav")];
    for (speed, expected) in [(2.0, 1.0), (3.0, 2.0 / 3.0), (0.5, 4.0), (1.0, 2.0)] {
        let out = run(
            "audio.speed",
            request(
                &input,
                ws.path(),
                json!({ "format": "wav", "speed": speed }),
            ),
        );
        let len = audio_seconds(&out[0]);
        assert!(
            (len - expected).abs() < 0.05,
            "speed {speed}: expected {expected:.2}s, got {len:.2}s"
        );
        assert_eq!(ext_of(&out[0]), "wav");
    }
}

#[test]
fn audio_pitch_keeps_length() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let input = vec![ws.path().join("sample.wav")];
    for pitch in [-100.0, -50.0, 0.0, 50.0, 100.0] {
        let out = run(
            "audio.pitch",
            request(
                &input,
                ws.path(),
                json!({ "format": "mp3", "pitch": pitch }),
            ),
        );
        let len = audio_seconds(&out[0]);
        assert!(
            (len - 2.0).abs() < 0.1,
            "pitch {pitch}: expected 2.00s, got {len:.2}s"
        );
        assert_eq!(ext_of(&out[0]), "mp3");
    }
}

#[test]
fn audio_split_makes_two_parts_at_the_point() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let input = vec![ws.path().join("sample.wav")];
    // The file is 2 s long.
    let out = run(
        "audio.split",
        request(&input, ws.path(), json!({ "point": "0.5" })),
    );
    assert_eq!(out.len(), 2, "a split makes two files");
    assert!((audio_seconds(&out[0]) - 0.5).abs() < 0.08);
    assert!((audio_seconds(&out[1]) - 1.5).abs() < 0.08);
    assert_eq!(ext_of(&out[0]), "wav");
}

#[test]
fn audio_split_refuses_points_at_the_edges() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let input = vec![ws.path().join("sample.wav")];
    let registry = default_registry();
    let op = registry.get("audio.split").unwrap();
    let ctx = JobContext::new(CancelToken::new(), Arc::new(|_: Progress| {}));
    for point in ["0", "2", "5"] {
        assert!(
            op.run(&request(&input, ws.path(), json!({ "point": point })), &ctx)
                .is_err(),
            "point {point} should be refused"
        );
    }
}

#[test]
fn audio_bitrate_rounds_to_a_standard_mp3_rate() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    // Make an MP3 to re-encode.
    let source = run(
        "audio.convert",
        request(
            &[ws.path().join("sample.wav")],
            ws.path(),
            json!({ "format": "mp3" }),
        ),
    );
    let out = run(
        "audio.bitrate",
        request(&source, ws.path(), json!({ "bitrate": 136 })),
    );
    assert_eq!(ext_of(&out[0]), "mp3");
    assert!(
        out[0].to_string_lossy().contains("128kbps"),
        "136 kb/s should round down to 128: {}",
        out[0].display()
    );
}

#[test]
fn audio_omit_removes_the_selection_and_keeps_the_rest() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let input = vec![ws.path().join("sample.wav")];
    // (start, end, expected remaining seconds): the file is 2 s long.
    for (start, end, expected) in [
        ("0.5", "1.5", 1.0),
        ("0", "0.5", 1.5),
        ("1.5", "", 1.5),
        ("0.8", "1.2", 1.6),
    ] {
        let out = run(
            "audio.omit",
            request(&input, ws.path(), json!({ "start": start, "end": end })),
        );
        let len = audio_seconds(&out[0]);
        assert!(
            (len - expected).abs() < 0.08,
            "omit {start}-{end}: expected {expected:.2}s left, got {len:.2}s"
        );
        assert_eq!(ext_of(&out[0]), "wav");
    }
}

#[test]
fn audio_omit_refuses_empty_and_whole_file_selections() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let input = vec![ws.path().join("sample.wav")];
    let registry = default_registry();
    let op = registry.get("audio.omit").unwrap();
    let ctx = JobContext::new(CancelToken::new(), Arc::new(|_: Progress| {}));
    for params in [
        json!({ "start": "1.5", "end": "0.5" }),
        json!({ "start": "0", "end": "" }),
    ] {
        let err = op
            .run(&request(&input, ws.path(), params.clone()), &ctx)
            .expect_err("should be refused");
        assert!(
            !err.to_string().is_empty(),
            "{params} gave an empty message"
        );
    }
}

#[test]
fn video_compress_methods_apply_their_setting() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let input = vec![ws.path().join("sample.mp4")];

    // Resolution by width keeps the aspect ratio: 320 wide gives 240 high for 4:3 media.
    let out = run(
        "video.compress",
        request(
            &input,
            ws.path(),
            json!({
                "compression_method": "resolution",
                "resize_mode": "width",
                "width": 320,
            }),
        ),
    );
    assert_eq!(probe(&out[0], "v:0", "width"), "320");

    // Preset: 240p fits inside the box, so 352x240 media stays 352x240 at most.
    let out = run(
        "video.compress",
        request(
            &input,
            ws.path(),
            json!({ "compression_method": "resolution", "resize_mode": "preset", "preset": "240p" }),
        ),
    );
    let width: i64 = probe(&out[0], "v:0", "width").parse().unwrap();
    assert!(width <= 352, "preset 240p gave width {width}");

    // A capped bitrate is accepted and writes an MP4.
    let out = run(
        "video.compress",
        request(
            &input,
            ws.path(),
            json!({ "compression_method": "max_bitrate", "crf": "23", "max_bitrate": 500, "bufsize": 1000 }),
        ),
    );
    assert_eq!(ext_of(&out[0]), "mp4");

    // The sample is too small for a percentage target: the engine refuses it clearly.
    let registry = default_registry();
    let op = registry.get("video.compress").unwrap();
    let ctx = JobContext::new(CancelToken::new(), Arc::new(|_: Progress| {}));
    let refused = op
        .run(
            &request(
                &input,
                ws.path(),
                json!({ "compression_method": "percentage", "percentage": 50 }),
            ),
            &ctx,
        )
        .expect_err("a too-small target should be refused")
        .to_string();
    assert!(refused.contains("too small"), "{refused}");
}

#[test]
fn video_extract_audio_refuses_a_video_without_audio() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    let silent = ws.path().join("silent.mp4");
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=1:size=160x120:rate=10",
            "-an",
            "-c:v",
            "libx264",
        ])
        .arg(&silent)
        .status()
        .expect("ffmpeg runs");
    assert!(status.success());
    let registry = default_registry();
    let op = registry.get("video.extract_audio").unwrap();
    let ctx = JobContext::new(CancelToken::new(), Arc::new(|_: Progress| {}));
    let err = op
        .run(&request(&[silent], ws.path(), json!({})), &ctx)
        .expect_err("a silent video has no audio to extract")
        .to_string();
    assert!(err.contains("no audio track"), "{err}");
}

#[test]
fn video_extract_audio_writes_each_format() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let input = vec![ws.path().join("sample.mp4")];
    for format in ["m4a", "mp3", "aac", "wav", "flac", "ogg"] {
        let out = run(
            "video.extract_audio",
            request(&input, ws.path(), json!({ "format": format })),
        );
        assert_eq!(ext_of(&out[0]), format, "{format}");
        assert_eq!(
            probe(&out[0], "a:0", "codec_type"),
            "audio",
            "{format} has no audio stream"
        );
    }
}

#[test]
fn video_join_appends_clips_and_honours_ranges() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let inputs = vec![ws.path().join("sample.mp4"), ws.path().join("sample.mp4")];
    // Two whole 2 s clips join to about 4 s.
    let out = run(
        "video.join",
        request(&inputs, ws.path(), json!({ "format": "mp4" })),
    );
    let len: f64 = probe(&out[0], "v:0", "duration").parse().unwrap();
    assert!((len - 4.0).abs() < 0.2, "joined {len:.2}s");
    assert_eq!(probe(&out[0], "a:0", "codec_type"), "audio");

    // A 0.5 s to 1.5 s selection from the first clip, and the whole second clip: about 3 s.
    let mut params = json!({ "format": "mp4" });
    params["ranges"] = json!(r#"[{"start":0.5,"end":1.5},null]"#);
    let out = run("video.join", request(&inputs, ws.path(), params));
    let len: f64 = probe(&out[0], "v:0", "duration").parse().unwrap();
    assert!((len - 3.0).abs() < 0.2, "ranged join {len:.2}s");
}

#[test]
fn video_join_fills_silence_for_a_clip_without_audio() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let silent = ws.path().join("silent.mp4");
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=1:size=320x240:rate=10",
            "-an",
            "-c:v",
            "libx264",
        ])
        .arg(&silent)
        .status()
        .expect("ffmpeg runs");
    assert!(status.success());
    // A 2 s clip with audio, then a 1 s clip without: about 3 s, with an audio stream.
    let inputs = vec![ws.path().join("sample.mp4"), silent];
    let out = run("video.join", request(&inputs, ws.path(), json!({})));
    let len: f64 = probe(&out[0], "v:0", "duration").parse().unwrap();
    assert!((len - 3.0).abs() < 0.2, "joined {len:.2}s");
    assert_eq!(probe(&out[0], "a:0", "codec_type"), "audio");
}

#[test]
fn video_split_makes_two_parts_at_the_point() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let input = vec![ws.path().join("sample.mp4")];
    // The sample is 2 s long; split at 0.5 s.
    let out = run(
        "video.split",
        request(&input, ws.path(), json!({ "point": "0.5" })),
    );
    assert_eq!(out.len(), 2, "a split makes two files");
    let first: f64 = probe(&out[0], "v:0", "duration").parse().unwrap();
    let second: f64 = probe(&out[1], "v:0", "duration").parse().unwrap();
    assert!((first - 0.5).abs() < 0.1, "first part {first:.2}s");
    assert!((second - 1.5).abs() < 0.1, "second part {second:.2}s");
    assert_eq!(ext_of(&out[0]), "mp4");
}

#[test]
fn video_omit_removes_the_middle_and_joins_the_rest() {
    if !ffmpeg_available() {
        return;
    }
    let ws = TempWorkspace::new().unwrap();
    make_media(ws.path());
    let input = vec![ws.path().join("sample.mp4")];
    // The sample is 2 s long; remove 0.5 s to 1.0 s, leaving about 1.5 s.
    let out = run(
        "video.omit",
        request(&input, ws.path(), json!({ "start": "0.5", "end": "1.0" })),
    );
    assert_eq!(out.len(), 1);
    let length: f64 = probe(&out[0], "v:0", "duration").parse().unwrap();
    assert!((length - 1.5).abs() < 0.1, "omitted video is {length:.2}s");
    assert_eq!(ext_of(&out[0]), "mp4");
}
