//! Image engine: photo convert, compress and scale, resize to fixed size,
//! and extracting a frame from a GIF. Uses the `image` crate, and libvips
//! for scaling when it is installed.

use anybento_core::{
    InputSpec, JobContext, OpError, OpResult, Operation, OperationDescriptor, OperationRequest,
    ParamKind, ParamSpec, SelectOption, Tone,
};
use anybento_file_manager::{reserve_file, stem_of, validate_inputs};
use anybento_libvips as libvips;
use image::codecs::gif::GifDecoder;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{self, FilterType};
use image::{AnimationDecoder, DynamicImage, ImageFormat, ImageReader, Rgb, RgbImage, RgbaImage};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const PHOTO_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff"];
const PHOTO_OUTPUTS: &[(&str, &str)] = &[
    ("jpg", "JPEG"),
    ("png", "PNG"),
    ("webp", "WebP"),
    ("bmp", "BMP"),
    ("tiff", "TIFF"),
];

pub fn operations() -> Vec<Arc<dyn Operation>> {
    vec![
        Arc::new(PhotoConvert),
        Arc::new(PhotoCompressScale),
        Arc::new(PhotoResizeFixed),
        Arc::new(GifExtractPhoto),
    ]
}

/// Opens an image and detects its format from the content.
fn open(path: &Path) -> OpResult<DynamicImage> {
    ImageReader::open(path)?
        .with_guessed_format()?
        .decode()
        .map_err(|e| OpError::InvalidInput(format!("cannot read {}: {e}", path.display())))
}

/// Saves an image in the format implied by `path`'s extension.
/// JPEG has no alpha channel, so it is flattened to RGB first.
fn save_for_extension(img: &DynamicImage, path: &Path) -> OpResult<()> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let result = if matches!(ext.as_str(), "jpg" | "jpeg") {
        img.to_rgb8().save(path)
    } else {
        img.save(path)
    };
    result.map_err(|e| OpError::Engine(format!("cannot write {}: {e}", path.display())))
}

fn format_param() -> ParamSpec {
    ParamSpec {
        key: "format".into(),
        visible_when: Vec::new(),
        help: None,
        label: "Output format".into(),
        kind: ParamKind::Select {
            default: "png".into(),
            options: PHOTO_OUTPUTS
                .iter()
                .map(|(value, label)| SelectOption {
                    value: (*value).into(),
                    label: (*label).into(),
                })
                .collect(),
        },
    }
}

fn photo_input(label: &str) -> InputSpec {
    InputSpec {
        label: label.into(),
        extensions: PHOTO_EXTENSIONS.iter().map(|s| (*s).into()).collect(),
        multiple: false,
    }
}

// ---------------------------------------------------------------- photo.convert

struct PhotoConvert;

impl Operation for PhotoConvert {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "photo.convert".into(),
            label: "Convert".into(),
            group: "Photo".into(),
            icon: "refresh-cw".into(),
            tone: Tone::Primary,
            input: photo_input("Photos"),
            params: vec![format_param()],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, PHOTO_EXTENSIONS, Some("image/"))?;
        let ext = req.text("format", "png");
        ctx.report(10.0, "decode", "Reading image");
        let img = open(input)?;
        ctx.cancel.check()?;
        let out = reserve_file(
            &req.output_folder_for(input),
            &stem_of(input),
            "converted",
            &ext,
        )?;
        ctx.report(60.0, "encode", "Writing image");
        save_for_extension(&img, out.path())?;
        ctx.report(100.0, "done", "Converted");
        Ok(vec![out.commit()])
    }
}

// ------------------------------------------------------- photo.compress_scale

struct PhotoCompressScale;

impl Operation for PhotoCompressScale {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "photo.compress_scale".into(),
            label: "Compress and scale".into(),
            group: "Photo".into(),
            icon: "maximize-2".into(),
            tone: Tone::Accent,
            input: photo_input("Photos"),
            params: vec![
                ParamSpec {
                    key: "scale".into(),
                    visible_when: Vec::new(),
                    help: None,
                    label: "Scale (%)".into(),
                    kind: ParamKind::Number {
                        default: 50.0,
                        min: 1.0,
                        max: 100.0,
                        step: 1.0,
                    },
                },
                ParamSpec {
                    key: "quality".into(),
                    visible_when: Vec::new(),
                    help: None,
                    label: "JPEG quality".into(),
                    kind: ParamKind::Number {
                        default: 75.0,
                        min: 1.0,
                        max: 100.0,
                        step: 1.0,
                    },
                },
            ],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, PHOTO_EXTENSIONS, Some("image/"))?;
        let scale = req.number("scale", 50.0).clamp(1.0, 100.0) / 100.0;
        let quality = req.number("quality", 75.0).clamp(1.0, 100.0) as u8;
        let out = reserve_file(
            &req.output_folder_for(input),
            &stem_of(input),
            "compressed",
            "jpg",
        )?;

        let (w, h) = image::image_dimensions(input)
            .map_err(|e| OpError::InvalidInput(format!("cannot read {}: {e}", input.display())))?;
        let new_w = ((w as f64 * scale).round() as u32).max(1);
        let new_h = ((h as f64 * scale).round() as u32).max(1);
        ctx.report(20.0, "scale", format!("Scaling to {new_w} x {new_h}"));

        let used_vips = libvips::is_available()
            && match libvips::resize_width(input, out.path(), new_w, quality) {
                Ok(()) => true,
                Err(e) => {
                    tracing::warn!("libvips failed, falling back to image crate: {e}");
                    false
                }
            };
        if !used_vips {
            let img = open(input)?
                .resize(new_w, new_h, FilterType::Lanczos3)
                .to_rgb8();
            ctx.cancel.check()?;
            let file = File::create(out.path())?;
            JpegEncoder::new_with_quality(std::io::BufWriter::new(file), quality)
                .encode_image(&img)
                .map_err(|e| OpError::Engine(format!("JPEG encoding failed: {e}")))?;
        }
        ctx.report(100.0, "done", "Compressed");
        Ok(vec![out.commit()])
    }
}

// -------------------------------------------------------- photo.resize_fixed

struct PhotoResizeFixed;

impl Operation for PhotoResizeFixed {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "photo.resize_fixed".into(),
            label: "Resize to fixed size".into(),
            group: "Photo".into(),
            icon: "frame".into(),
            tone: Tone::Accent,
            input: photo_input("Photos"),
            params: vec![
                ParamSpec {
                    key: "width".into(),
                    visible_when: Vec::new(),
                    help: None,
                    label: "Width (px)".into(),
                    kind: ParamKind::Number {
                        default: 1080.0,
                        min: 1.0,
                        max: 10_000.0,
                        step: 1.0,
                    },
                },
                ParamSpec {
                    key: "height".into(),
                    visible_when: Vec::new(),
                    help: None,
                    label: "Height (px)".into(),
                    kind: ParamKind::Number {
                        default: 1080.0,
                        min: 1.0,
                        max: 10_000.0,
                        step: 1.0,
                    },
                },
            ],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, PHOTO_EXTENSIONS, Some("image/"))?;
        let width = req.number("width", 1080.0).clamp(1.0, 10_000.0) as u32;
        let height = req.number("height", 1080.0).clamp(1.0, 10_000.0) as u32;
        let ext = input
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_else(|| "png".into());

        ctx.report(20.0, "decode", "Reading image");
        let img = open(input)?;
        // Fit inside the box keeping the aspect ratio, then centre on a black canvas.
        let fitted = img.resize(width, height, FilterType::Lanczos3).to_rgba8();
        ctx.report(60.0, "fit", format!("Fitting to {width} x {height}"));
        let canvas = letterbox(&fitted, width, height);
        ctx.cancel.check()?;

        let out = reserve_file(
            &req.output_folder_for(input),
            &stem_of(input),
            "fixed",
            &ext,
        )?;
        save_for_extension(&DynamicImage::ImageRgb8(canvas), out.path())?;
        ctx.report(100.0, "done", "Resized");
        Ok(vec![out.commit()])
    }
}

fn letterbox(fitted: &RgbaImage, width: u32, height: u32) -> RgbImage {
    let mut canvas = RgbImage::from_pixel(width, height, Rgb([0, 0, 0]));
    let x = (width - fitted.width().min(width)) / 2;
    let y = (height - fitted.height().min(height)) / 2;
    let flattened = DynamicImage::ImageRgba8(fitted.clone()).to_rgb8();
    imageops::replace(&mut canvas, &flattened, x as i64, y as i64);
    canvas
}

// ------------------------------------------------------- gif.extract_photo

struct GifExtractPhoto;

impl Operation for GifExtractPhoto {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "gif.extract_photo".into(),
            label: "Extract Photo".into(),
            group: "GIF".into(),
            icon: "image".into(),
            tone: Tone::Neutral,
            input: InputSpec {
                label: "GIFs".into(),
                extensions: vec!["gif".into()],
                multiple: false,
            },
            params: vec![ParamSpec {
                key: "frame".into(),
                visible_when: Vec::new(),
                help: None,
                label: "Frame number (starts at 0)".into(),
                kind: ParamKind::Number {
                    default: 0.0,
                    min: 0.0,
                    max: 100_000.0,
                    step: 1.0,
                },
            }],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        let input = req.single_input()?;
        validate_inputs(&req.inputs, &["gif"], Some("image/gif"))?;
        let index = req.number("frame", 0.0).max(0.0) as usize;

        ctx.report(20.0, "decode", "Reading GIF frames");
        let decoder = GifDecoder::new(BufReader::new(File::open(input)?))
            .map_err(|e| OpError::InvalidInput(format!("cannot read GIF: {e}")))?;
        let frame = decoder
            .into_frames()
            .nth(index)
            .ok_or_else(|| OpError::InvalidInput(format!("the GIF has no frame {index}")))?
            .map_err(|e| OpError::InvalidInput(format!("cannot decode frame {index}: {e}")))?;
        ctx.cancel.check()?;

        let out = reserve_file(
            &req.output_folder_for(input),
            &stem_of(input),
            "frame",
            "png",
        )?;
        frame
            .into_buffer()
            .save_with_format(out.path(), ImageFormat::Png)
            .map_err(|e| OpError::Engine(format!("cannot write PNG: {e}")))?;
        ctx.report(100.0, "done", "Frame extracted");
        Ok(vec![out.commit()])
    }
}
