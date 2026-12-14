//! Adapter for FFmpeg and ffprobe. FFmpeg always runs as a managed child
//! process; it is never linked into the application.

use anybento_core::{CancelToken, JobContext, OpError, OpResult};
use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// Builder for an FFmpeg argument list.
#[derive(Debug, Default, Clone)]
pub struct Args(Vec<OsString>);

impl Args {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn arg(mut self, arg: impl AsRef<OsStr>) -> Self {
        self.0.push(arg.as_ref().to_os_string());
        self
    }

    pub fn pair(self, flag: &str, value: impl AsRef<OsStr>) -> Self {
        self.arg(flag).arg(value)
    }

    pub fn extend(mut self, other: Args) -> Self {
        self.0.extend(other.0);
        self
    }
}

#[derive(Debug, Clone)]
pub struct Ffmpeg {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
}

impl Ffmpeg {
    /// Finds `ffmpeg` and `ffprobe`. `ANYBENTO_FFMPEG` / `ANYBENTO_FFPROBE`
    /// override the search on `PATH`.
    pub fn locate() -> OpResult<Self> {
        let ffmpeg =
            find_tool("ANYBENTO_FFMPEG", "ffmpeg").ok_or(OpError::ToolMissing("ffmpeg"))?;
        let ffprobe =
            find_tool("ANYBENTO_FFPROBE", "ffprobe").ok_or(OpError::ToolMissing("ffprobe"))?;
        Ok(Self { ffmpeg, ffprobe })
    }

    /// Whether this FFmpeg build includes the named encoder (for example `libmp3lame`).
    pub fn has_encoder(&self, name: &str) -> OpResult<bool> {
        let output = Command::new(&self.ffmpeg)
            .args(["-hide_banner", "-encoders"])
            .stdin(Stdio::null())
            .output()?;
        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .any(|line| line.split_whitespace().nth(1) == Some(name)))
    }

    /// Duration in seconds from the container, or `None` when unknown.
    pub fn duration(&self, path: &Path) -> OpResult<Option<f64>> {
        let output = Command::new(&self.ffprobe)
            .args([
                "-v",
                "error",
                "-show_entries",
                "format=duration",
                "-of",
                "csv=p=0",
            ])
            .arg(path)
            .stdin(Stdio::null())
            .output()?;
        if !output.status.success() {
            return Err(OpError::InvalidInput(format!(
                "ffprobe could not read {}",
                path.display()
            )));
        }
        Ok(String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|d| *d > 0.0))
    }

    /// Whether the file has at least one audio stream.
    pub fn has_audio(&self, path: &Path) -> OpResult<bool> {
        let output = Command::new(&self.ffprobe)
            .args([
                "-v",
                "error",
                "-select_streams",
                "a",
                "-show_entries",
                "stream=codec_type",
                "-of",
                "csv=p=0",
            ])
            .arg(path)
            .stdin(Stdio::null())
            .output()?;
        if !output.status.success() {
            return Err(OpError::InvalidInput(format!(
                "ffprobe could not read {}",
                path.display()
            )));
        }
        Ok(!String::from_utf8_lossy(&output.stdout).trim().is_empty())
    }

    /// Width and height of the first video stream, in pixels.
    pub fn video_size(&self, path: &Path) -> OpResult<(u32, u32)> {
        let output = Command::new(&self.ffprobe)
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height",
                "-of",
                "csv=p=0",
            ])
            .arg(path)
            .stdin(Stdio::null())
            .output()?;
        let text = String::from_utf8_lossy(&output.stdout);
        let mut parts = text.trim().split(',').map(|p| p.trim().parse::<u32>());
        match (parts.next(), parts.next()) {
            (Some(Ok(w)), Some(Ok(h))) if w > 0 && h > 0 => Ok((w, h)),
            _ => Err(OpError::InvalidInput(format!(
                "cannot read the picture size of {}",
                path.display()
            ))),
        }
    }

    /// Frames per second of the first video stream, from its average frame rate.
    pub fn frame_rate(&self, path: &Path) -> OpResult<f64> {
        let output = Command::new(&self.ffprobe)
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=avg_frame_rate",
                "-of",
                "csv=p=0",
            ])
            .arg(path)
            .stdin(Stdio::null())
            .output()?;
        let text = String::from_utf8_lossy(&output.stdout);
        let rate = match text.trim().split_once('/') {
            Some((num, den)) => match (num.parse::<f64>(), den.parse::<f64>()) {
                (Ok(num), Ok(den)) if den > 0.0 && num > 0.0 => num / den,
                _ => 0.0,
            },
            None => text.trim().parse::<f64>().unwrap_or(0.0),
        };
        if rate > 0.0 {
            Ok(rate)
        } else {
            Err(OpError::InvalidInput(format!(
                "cannot read the frame rate of {}",
                path.display()
            )))
        }
    }

    /// The video's frames as raw 8-bit grayscale at `width` x `height`, one after another.
    pub fn gray_frames(&self, path: &Path, width: u32, height: u32) -> OpResult<Vec<u8>> {
        let output = Command::new(&self.ffmpeg)
            .args(["-v", "error", "-i"])
            .arg(path)
            .args(["-an", "-vf"])
            .arg(format!("scale={width}:{height},format=gray"))
            .args(["-f", "rawvideo", "-pix_fmt", "gray", "-"])
            .stdin(Stdio::null())
            .output()?;
        if !output.status.success() {
            return Err(OpError::Engine(
                String::from_utf8_lossy(&output.stderr).trim().to_string(),
            ));
        }
        Ok(output.stdout)
    }

    /// Runs FFmpeg with `args` (output path last). `-y` is always passed:
    /// output files are reserved as empty placeholders by the file manager. Progress is mapped into
    /// `range` (percent) and reported under `stage`. `duration` is the input
    /// length in seconds, used to compute progress.
    pub fn run_job(
        &self,
        ctx: &JobContext,
        args: Args,
        duration: Option<f64>,
        stage: &str,
        range: (f32, f32),
    ) -> OpResult<()> {
        let (lo, hi) = range;
        self.run(
            &ctx.cancel,
            args,
            |fraction| {
                ctx.report(
                    lo + (hi - lo) * fraction,
                    stage,
                    format!("{stage}: {:.0}%", fraction * 100.0),
                );
            },
            duration,
        )?;
        ctx.report(hi, stage, format!("{stage}: done"));
        Ok(())
    }

    fn run(
        &self,
        cancel: &CancelToken,
        args: Args,
        mut on_progress: impl FnMut(f32),
        duration: Option<f64>,
    ) -> OpResult<()> {
        let mut child = Command::new(&self.ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-nostdin",
                "-nostats",
                "-loglevel",
                "error",
                "-progress",
                "pipe:1",
            ])
            .args(&args.0)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;

        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| OpError::Engine("no stdout from ffmpeg".into()))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| OpError::Engine("no stderr from ffmpeg".into()))?;

        let (tx, rx) = mpsc::channel::<f64>();
        let progress_reader = thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(value) = line.strip_prefix("out_time_us=") {
                    if let Ok(us) = value.trim().parse::<i64>() {
                        let _ = tx.send(us as f64 / 1_000_000.0);
                    }
                }
            }
        });
        let error_reader = thread::spawn(move || {
            let mut text = String::new();
            let _ = BufReader::new(stderr).read_to_string(&mut text);
            text
        });

        let emit = |seconds: f64, on_progress: &mut dyn FnMut(f32)| {
            if let Some(total) = duration {
                on_progress((seconds / total).clamp(0.0, 1.0) as f32);
            }
        };

        loop {
            while let Ok(seconds) = rx.try_recv() {
                emit(seconds, &mut on_progress);
            }
            if cancel.is_cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(OpError::Cancelled);
            }
            if let Some(status) = child.try_wait()? {
                let _ = progress_reader.join();
                while let Ok(seconds) = rx.try_recv() {
                    emit(seconds, &mut on_progress);
                }
                let errors = error_reader.join().unwrap_or_default();
                return if status.success() {
                    on_progress(1.0);
                    Ok(())
                } else {
                    Err(OpError::Engine(last_lines(&errors, 6)))
                };
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
}

fn last_lines(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = lines[lines.len().saturating_sub(n)..].join("\n");
    if tail.is_empty() {
        "ffmpeg failed without an error message".into()
    } else {
        tail
    }
}

fn find_tool(env_var: &str, name: &str) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(env_var) {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

/// Whether the FFmpeg binaries can be found.
pub fn is_available() -> bool {
    Ffmpeg::locate().is_ok()
}
