//! Video Stabilize. Measures how far the picture moves from one frame to the next, smooths that
//! path, and moves each frame onto the smooth path with a per-frame crop. The edges are cropped
//! a little to hide the moves, and the result is scaled back to the original size.

use crate::filtered::run_filter;
use crate::VIDEO_EXTENSIONS;
use anybento_core::{
    InputSpec, JobContext, OpError, OpResult, Operation, OperationDescriptor, OperationRequest,
    Tone,
};
use anybento_ffmpeg::Ffmpeg;
use anybento_file_manager::validate_inputs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Width of the frames used to measure motion. The motion is found at half this size first,
/// then refined at this size, which keeps the search fast and the result precise.
const ANALYSIS_WIDTH: u32 = 240;
/// Largest shift searched for at half size, in those pixels, in each direction.
const COARSE_SEARCH: i32 = 6;
/// Search around the coarse result at full analysis size, in pixels.
const FINE_SEARCH: i32 = 3;
/// Frames on each side of a frame that the smooth path averages over.
const SMOOTH_RADIUS: usize = 15;

pub struct Stabilize;

impl Operation for Stabilize {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "video.stabilize".into(),
            label: "Stabilize".into(),
            group: "Video".into(),
            icon: "crosshair".into(),
            tone: Tone::Accent,
            input: InputSpec {
                label: "Videos".into(),
                extensions: VIDEO_EXTENSIONS.iter().map(|s| (*s).into()).collect(),
                multiple: false,
            },
            params: Vec::new(),
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, VIDEO_EXTENSIONS, Some("video/"))?;
        let ff = Ffmpeg::locate()?;
        let (width, height) = ff.video_size(input)?;
        let fps = ff.frame_rate(input)?;

        // Even analysis height, so the half-size frames line up exactly.
        let fine_h = ((ANALYSIS_WIDTH as f64 * height as f64 / width as f64 / 4.0).round() as u32
            * 4)
        .max(4);
        ctx.report(5.0, "stabilize", "Measuring the camera movement");
        let fine = ff.gray_frames(input, ANALYSIS_WIDTH, fine_h)?;
        let fine_size = (ANALYSIS_WIDTH * fine_h) as usize;
        let count = fine.len() / fine_size;
        if count < 2 {
            return Err(OpError::InvalidInput(
                "the video is too short to stabilize".into(),
            ));
        }
        let coarse_w = ANALYSIS_WIDTH / 2;
        let coarse_h = fine_h / 2;
        let coarse: Vec<Vec<u8>> = (0..count)
            .map(|i| {
                half_size(
                    &fine[i * fine_size..(i + 1) * fine_size],
                    ANALYSIS_WIDTH as usize,
                    fine_h as usize,
                )
            })
            .collect();

        let path = camera_path(
            &fine,
            &coarse,
            count,
            (ANALYSIS_WIDTH as usize, fine_h as usize),
            (coarse_w as usize, coarse_h as usize),
        );
        let smooth = smooth_path(&path, SMOOTH_RADIUS);
        // How far each frame moves, in full-size pixels, to sit on the smooth path.
        let scale = width as f64 / ANALYSIS_WIDTH as f64;
        let moves: Vec<(f64, f64)> = path
            .iter()
            .zip(&smooth)
            .map(|((px, py), (sx, sy))| ((sx - px) * scale, (sy - py) * scale))
            .collect();

        // The crop must hold the largest move on each axis; the frame is cut back by that much.
        let cap = (width.min(height) as f64 / 4.0).floor();
        let margin_x = (moves
            .iter()
            .map(|(x, _)| x.abs())
            .fold(0.0, f64::max)
            .min(cap)
            .ceil() as u32)
            + 2;
        let margin_y = (moves
            .iter()
            .map(|(_, y)| y.abs())
            .fold(0.0, f64::max)
            .min(cap)
            .ceil() as u32)
            + 2;
        let crop_w = (width.saturating_sub(2 * margin_x)) & !1;
        let crop_h = (height.saturating_sub(2 * margin_y)) & !1;
        if crop_w < 2 || crop_h < 2 {
            return Err(OpError::InvalidInput(
                "the picture is too small to stabilize".into(),
            ));
        }
        let max_x = width - crop_w;
        let max_y = height - crop_h;

        // One crop position per frame, applied at that frame's time.
        let mut commands = String::new();
        for (i, (dx, dy)) in moves.iter().enumerate() {
            let time = i as f64 / fps;
            let x = ((max_x as f64 / 2.0) + dx).round().clamp(0.0, max_x as f64) as u32;
            let y = ((max_y as f64 / 2.0) + dy).round().clamp(0.0, max_y as f64) as u32;
            commands.push_str(&format!("{time:.4} crop x {x};\n{time:.4} crop y {y};\n"));
        }
        let command_file = TempFile::new(commands)?;
        ctx.report(40.0, "stabilize", "Stabilizing the picture");
        let filter = format!(
            "sendcmd=f={},crop=w={crop_w}:h={crop_h}:x={}:y={},scale={width}:{height}",
            command_file.path.display(),
            max_x / 2,
            max_y / 2,
        );
        run_filter(ctx, req, &filter, "stabilized")
    }
}

/// Halves a grayscale frame in each direction by averaging 2x2 blocks.
fn half_size(frame: &[u8], width: usize, height: usize) -> Vec<u8> {
    let (w, h) = (width / 2, height / 2);
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let at = |dx: usize, dy: usize| frame[(2 * y + dy) * width + 2 * x + dx] as u16;
            out.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4) as u8);
        }
    }
    out
}

/// Shifts from frame to frame, added up into a path, in full analysis pixels. The first frame
/// sits at the origin.
fn camera_path(
    fine: &[u8],
    coarse: &[Vec<u8>],
    count: usize,
    (fine_w, fine_h): (usize, usize),
    (coarse_w, coarse_h): (usize, usize),
) -> Vec<(f64, f64)> {
    let mut path = Vec::with_capacity(count);
    let (mut x, mut y) = (0.0f64, 0.0f64);
    path.push((x, y));
    let fine_size = fine_w * fine_h;
    for i in 1..count {
        // Coarse search finds the rough move; the fine search refines it at full analysis size.
        let (cx, cy) = best_shift(
            &coarse[i - 1],
            &coarse[i],
            coarse_w,
            coarse_h,
            (0, 0),
            COARSE_SEARCH,
            8,
        );
        let centre = ((cx * 2.0).round() as i32, (cy * 2.0).round() as i32);
        let prev = &fine[(i - 1) * fine_size..i * fine_size];
        let cur = &fine[i * fine_size..(i + 1) * fine_size];
        let (dx, dy) = best_shift(prev, cur, fine_w, fine_h, centre, FINE_SEARCH, 16);
        x += dx;
        y += dy;
        path.push((x, y));
    }
    path
}

/// The shift (dx, dy) that best matches `cur` to `prev`: cur(x, y) is near prev(x + dx, y + dy).
/// Searches the shifts within `radius` of `centre`, and refines the best to a fraction of a
/// pixel from the match cost around it. Compares only pixels at least `margin` from the edges,
/// so every shift searched stays inside the frame.
fn best_shift(
    prev: &[u8],
    cur: &[u8],
    width: usize,
    height: usize,
    centre: (i32, i32),
    radius: i32,
    margin: i32,
) -> (f64, f64) {
    let (w, h) = (width as i32, height as i32);
    let cost = |dx: i32, dy: i32| -> f64 {
        let mut total = 0u64;
        for y in margin..(h - margin) {
            for x in margin..(w - margin) {
                let a = cur[(y * w + x) as usize];
                let b = prev[((y + dy) * w + x + dx) as usize];
                total += a.abs_diff(b) as u64;
            }
        }
        total as f64
    };
    let (mut best_x, mut best_y) = centre;
    let mut best = f64::MAX;
    for dy in centre.1 - radius..=centre.1 + radius {
        for dx in centre.0 - radius..=centre.0 + radius {
            let c = cost(dx, dy);
            if c < best {
                best = c;
                best_x = dx;
                best_y = dy;
            }
        }
    }
    // A parabola through the best cost and its neighbours on each axis gives the fraction.
    let refine = |minus: f64, centre: f64, plus: f64| {
        let curve = minus - 2.0 * centre + plus;
        if curve > 0.0 {
            ((minus - plus) / (2.0 * curve)).clamp(-0.5, 0.5)
        } else {
            0.0
        }
    };
    let fx = refine(cost(best_x - 1, best_y), best, cost(best_x + 1, best_y));
    let fy = refine(cost(best_x, best_y - 1), best, cost(best_x, best_y + 1));
    (best_x as f64 + fx, best_y as f64 + fy)
}

/// The path averaged over a window of frames on each side of every frame.
fn smooth_path(path: &[(f64, f64)], radius: usize) -> Vec<(f64, f64)> {
    (0..path.len())
        .map(|i| {
            let start = i.saturating_sub(radius);
            let end = (i + radius + 1).min(path.len());
            let window = &path[start..end];
            let n = window.len() as f64;
            let (sx, sy) = window
                .iter()
                .fold((0.0, 0.0), |(ax, ay), (x, y)| (ax + x, ay + y));
            (sx / n, sy / n)
        })
        .collect()
}

/// A temporary sendcmd file, removed when it goes out of scope.
struct TempFile {
    path: PathBuf,
}

impl TempFile {
    fn new(contents: String) -> OpResult<Self> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "anybento-stabilize-{}-{nanos}.cmd",
            std::process::id()
        ));
        std::fs::write(&path, contents)?;
        Ok(Self { path })
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn best_shift_finds_a_known_move() {
        let (w, h) = (40usize, 30usize);
        // A pattern with no repeats, so only the true shift matches well.
        let mut seed = 7u32;
        let prev: Vec<u8> = (0..w * h)
            .map(|_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (seed >> 16) as u8
            })
            .collect();
        // cur(x, y) = prev(x + 2, y - 1)
        let mut cur = vec![0u8; w * h];
        for y in 0..h {
            for x in 0..w {
                let (sx, sy) = (x as i32 + 2, y as i32 - 1);
                if (0..w as i32).contains(&sx) && (0..h as i32).contains(&sy) {
                    cur[y * w + x] = prev[sy as usize * w + sx as usize];
                }
            }
        }
        let (dx, dy) = best_shift(&prev, &cur, w, h, (0, 0), 4, 4);
        assert!(
            (dx - 2.0).abs() < 0.3 && (dy + 1.0).abs() < 0.3,
            "shift was ({dx:.2}, {dy:.2})"
        );
    }
}
