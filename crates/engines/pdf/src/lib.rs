//! PDF engine: combines images into a PDF with one page per image, using lopdf.

use anybento_core::{
    InputSpec, JobContext, OpError, OpResult, Operation, OperationDescriptor, OperationRequest,
    Tone,
};
use anybento_file_manager::{reserve_file, stem_of, validate_inputs};
use image::{DynamicImage, Rgb, RgbImage};
use lopdf::{dictionary, Document, Object, Stream};
use std::path::PathBuf;
use std::sync::Arc;

const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff", "gif"];

pub fn operations() -> Vec<Arc<dyn Operation>> {
    vec![Arc::new(ImagesToPdf)]
}

/// Flattens transparency onto white so the PDF page has no alpha channel.
fn flatten_onto_white(img: DynamicImage) -> RgbImage {
    let rgba = img.to_rgba8();
    let mut out = RgbImage::from_pixel(rgba.width(), rgba.height(), Rgb([255, 255, 255]));
    for (x, y, px) in rgba.enumerate_pixels() {
        let a = px[3] as f32 / 255.0;
        let blend = |c: u8| (c as f32 * a + 255.0 * (1.0 - a)).round() as u8;
        out.put_pixel(x, y, Rgb([blend(px[0]), blend(px[1]), blend(px[2])]));
    }
    out
}

/// Builds the PDF in memory. Each image becomes one page sized to the image
/// (1 pixel = 1 point), so nothing is resampled.
fn build_pdf(images: Vec<RgbImage>, ctx: &JobContext) -> OpResult<Document> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let total = images.len();
    let mut kids: Vec<Object> = Vec::with_capacity(total);

    for (index, rgb) in images.into_iter().enumerate() {
        ctx.cancel.check()?;
        let (w, h) = rgb.dimensions();
        let name = format!("Im{index}");

        let mut image_stream = Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => w as i64,
                "Height" => h as i64,
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
            },
            rgb.into_raw(),
        );
        let _ = image_stream.compress();
        let image_id = doc.add_object(image_stream);

        let content = format!("q {w} 0 0 {h} 0 0 cm /{name} Do Q");
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));

        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), (w as i64).into(), (h as i64).into()],
            "Contents" => content_id,
            "Resources" => dictionary! {
                "XObject" => dictionary! { name => image_id },
            },
        });
        kids.push(page_id.into());
        ctx.report(
            5.0 + 85.0 * (index + 1) as f32 / total as f32,
            "pages",
            format!("Page {} of {total}", index + 1),
        );
    }

    let page_count = kids.len() as i64;
    doc.objects.insert(
        pages_id,
        dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => page_count,
        }
        .into(),
    );
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    Ok(doc)
}

struct ImagesToPdf;

impl Operation for ImagesToPdf {
    fn descriptor(&self) -> OperationDescriptor {
        OperationDescriptor {
            id: "pdf.from_images".into(),
            label: "Convert to PDF".into(),
            group: "PDF".into(),
            icon: "file-down".into(),
            tone: Tone::Primary,
            input: InputSpec {
                label: "Images".into(),
                extensions: IMAGE_EXTENSIONS.iter().map(|s| (*s).into()).collect(),
                multiple: true,
            },
            params: vec![],
        }
    }

    fn run(&self, req: &OperationRequest, ctx: &JobContext) -> OpResult<Vec<PathBuf>> {
        validate_inputs(&req.inputs, IMAGE_EXTENSIONS, Some("image/"))?;
        let first = &req.inputs[0];

        let mut images = Vec::with_capacity(req.inputs.len());
        for (index, path) in req.inputs.iter().enumerate() {
            ctx.cancel.check()?;
            ctx.report(
                5.0 * (index as f32 + 1.0) / req.inputs.len() as f32,
                "decode",
                format!("Reading {}", path.display()),
            );
            let img = image::open(path).map_err(|e| {
                OpError::InvalidInput(format!("cannot read {}: {e}", path.display()))
            })?;
            images.push(flatten_onto_white(img));
        }

        let mut doc = build_pdf(images, ctx)?;
        ctx.cancel.check()?;
        let out = reserve_file(&req.output_folder_for(first), &stem_of(first), "pdf", "pdf")?;
        doc.save(out.path())
            .map_err(|e| OpError::Engine(format!("cannot write PDF: {e}")))?;
        ctx.report(100.0, "done", "PDF written");
        Ok(vec![out.commit()])
    }
}
