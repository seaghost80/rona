//! AI masks from small models built into the app (feature `ai-masks`, the Android build): sky,
//! subject, background and faces, on the CPU, with no download. The SAM 3 path (`segment`)
//! is for desktops; these models are a few megabytes, so a phone can carry and run them.
//!
//! Results are stored in the mask like any AI selection: sky, subject and background as a
//! `Prompt` shape with its segmentation (`seg`), faces as one radial shape per face. Rendering
//! and export never run a model.
//!
//! The models (`assets/ai-masks/`, provenance in `assets/ATTRIBUTION.md`): a U²-Net-small sky
//! segmenter (MIT), U²-Net-p salient-object segmentation for the subject (Apache-2.0) and the
//! YuNet face detector (MIT), run by `lightcraft_faces::segnet` and `lightcraft_faces::yunet`.

use lightcraft_catalog::PhotoId;
use lightcraft_develop::{MaskShape, SegMask};
use lightcraft_geom::Point;

use crate::Session;

/// What to select.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Sky,
    Subject,
    Background,
    Faces,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Kind> {
        Some(match s {
            "sky" => Kind::Sky,
            "subject" => Kind::Subject,
            "background" => Kind::Background,
            "faces" | "face" => Kind::Faces,
            _ => return None,
        })
    }

    /// The default name of a new mask of this kind (English; the UI translates).
    pub fn name(self) -> &'static str {
        match self {
            Kind::Sky => "Sky",
            Kind::Subject => "Subject",
            Kind::Background => "Background",
            Kind::Faces => "Faces",
        }
    }

    /// The mask tool name whose last effect a new mask of this kind starts with.
    pub fn tool(self) -> &'static str {
        match self {
            Kind::Sky => "sky",
            Kind::Subject => "subject",
            Kind::Background => "background",
            Kind::Faces => "faces",
        }
    }
}

/// Whether this build carries the models.
pub fn available() -> bool {
    cfg!(feature = "ai-masks")
}

/// Long edge of the render the models see (they stretch it to their own square).
#[cfg(feature = "ai-masks")]
const EDGE: usize = 768;
/// A selection covering less than this share of the photo counts as "nothing found".
#[cfg(feature = "ai-masks")]
const MIN_COVER: f32 = 0.003;

#[cfg(feature = "ai-masks")]
mod models {
    use std::sync::OnceLock;

    use lightcraft_faces::segnet::SegNet;
    use lightcraft_faces::yunet::Detector;

    static SKY_ONNX: &[u8] = include_bytes!("../../../assets/ai-masks/sky-384.onnx");
    static SUBJECT_ONNX: &[u8] = include_bytes!("../../../assets/ai-masks/subject-320.onnx");
    static FACE_ONNX: &[u8] = include_bytes!("../../../assets/ai-masks/face-yunet-2023mar.onnx");

    static SKY: OnceLock<Result<SegNet, String>> = OnceLock::new();
    static SUBJECT: OnceLock<Result<SegNet, String>> = OnceLock::new();
    static FACE: OnceLock<Result<std::sync::Arc<Detector>, String>> = OnceLock::new();

    pub fn sky() -> Result<&'static SegNet, String> {
        SKY.get_or_init(|| SegNet::new(SKY_ONNX).map_err(|e| e.to_string())).as_ref().map_err(Clone::clone)
    }

    pub fn subject() -> Result<&'static SegNet, String> {
        SUBJECT.get_or_init(|| SegNet::new(SUBJECT_ONNX).map_err(|e| e.to_string())).as_ref().map_err(Clone::clone)
    }

    pub fn face() -> Result<std::sync::Arc<Detector>, String> {
        FACE.get_or_init(|| Detector::new(FACE_ONNX).map(std::sync::Arc::new).map_err(|e| e.to_string())).clone()
    }
}

/// The built-in YuNet face detector, for features that otherwise need it downloaded (finding
/// blemishes); `None` in builds without the models.
pub(crate) fn built_in_face_detector() -> Option<std::sync::Arc<lightcraft_faces::yunet::Detector>> {
    #[cfg(feature = "ai-masks")]
    {
        models::face().ok()
    }
    #[cfg(not(feature = "ai-masks"))]
    {
        None
    }
}

/// Logits for stored probabilities (the mask samples the sigmoid of the logit).
#[cfg_attr(not(feature = "ai-masks"), allow(dead_code))]
fn logits(probs: &[f32], negate: bool) -> Vec<f32> {
    probs
        .iter()
        .map(|&p| {
            let p = p.clamp(1e-6, 1.0 - 1e-6);
            let l = (p / (1.0 - p)).ln();
            if negate { -l } else { l }
        })
        .collect()
}

/// Radial shapes covering detected faces (boxes as fractions of width and height) on a
/// `w × h` photo; radii are fractions of the long edge, a little wider than the box so the
/// whole face, hairline and chin are inside the feathered edge.
#[cfg_attr(not(feature = "ai-masks"), allow(dead_code))]
fn face_shapes(faces: &[(f32, f32, f32, f32)], w: usize, h: usize) -> Vec<MaskShape> {
    let long = w.max(h).max(1) as f64;
    faces
        .iter()
        .map(|&(x0, y0, x1, y1)| {
            let (x0, y0, x1, y1) = (f64::from(x0), f64::from(y0), f64::from(x1), f64::from(y1));
            MaskShape::Radial {
                center: Point::new((x0 + x1) / 2.0, (y0 + y1) / 2.0),
                rx: (x1 - x0) * w as f64 / long * 0.6,
                ry: (y1 - y0) * h as f64 / long * 0.65,
                angle: 0.0,
                feather: 45.0,
                invert: false,
            }
        })
        .collect()
}

impl Session {
    /// The shapes of an AI mask of `kind` for photo `id`, computed by the built-in models.
    #[cfg(feature = "ai-masks")]
    pub fn ai_mask_shapes(&mut self, id: PhotoId, kind: Kind) -> Result<Vec<MaskShape>, String> {
        let (_, d) = self.segment_key(id).ok_or("no such photo")?;
        let job = self.preview_job(id, EDGE, EDGE, false, &d).ok_or("no such photo")?;
        let img = job.run().rendered.map_err(|e| format!("couldn't render the photo for AI masks: {e}"))?.image;
        let (w, h) = (img.width, img.height);
        let rgb: Vec<u8> = img.data.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
        let seg = |net: &lightcraft_faces::segnet::SegNet, negate: bool| -> Result<SegMask, String> {
            let (side, probs) = net.run(&rgb, w, h).map_err(|e| e.to_string())?;
            let cover = probs.iter().sum::<f32>() / probs.len().max(1) as f32;
            if cover < MIN_COVER {
                return Err(match kind {
                    Kind::Sky => "No sky was found in this photo".into(),
                    _ => "No subject was found in this photo".into(),
                });
            }
            Ok(SegMask::from_logits(side, &logits(&probs, negate)))
        };
        let prompt = |text: &str, s: SegMask| MaskShape::Prompt { text: text.into(), seg: Some(s), detail: Vec::new(), edge: 0.0 };
        Ok(match kind {
            Kind::Sky => vec![prompt("sky", seg(models::sky()?, false)?)],
            Kind::Subject => vec![prompt("subject", seg(models::subject()?, false)?)],
            Kind::Background => vec![prompt("background", seg(models::subject()?, true)?)],
            Kind::Faces => {
                let det = models::face()?;
                let found = det.detect(&rgb, w, h, &lightcraft_faces::yunet::Options::default()).map_err(|e| e.to_string())?;
                if found.is_empty() {
                    return Err("No faces were found in this photo".into());
                }
                face_shapes(&found.iter().map(|f| (f.x0, f.y0, f.x1, f.y1)).collect::<Vec<_>>(), w, h)
            }
        })
    }

    /// Without the built-in models: say so.
    #[cfg(not(feature = "ai-masks"))]
    pub fn ai_mask_shapes(&mut self, _id: PhotoId, _kind: Kind) -> Result<Vec<MaskShape>, String> {
        Err("this version of LightCraft has no built-in AI mask models".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logits_round_trip_and_background_is_the_opposite() {
        let probs = [0.02f32, 0.5, 0.97];
        let l = logits(&probs, false);
        let back: Vec<f32> = l.iter().map(|v| 1.0 / (1.0 + (-v).exp())).collect();
        for (a, b) in probs.iter().zip(&back) {
            assert!((a - b).abs() < 1e-4);
        }
        let n = logits(&probs, true);
        // what the subject holds, the background doesn't
        assert!(n[2] < 0.0 && n[0] > 0.0);
    }

    #[test]
    fn a_face_ellipse_covers_its_box_on_a_portrait_photo() {
        // a face box in the upper middle of a tall photo
        let shapes = face_shapes(&[(0.4, 0.2, 0.6, 0.35)], 600, 900);
        let MaskShape::Radial { center, rx, ry, .. } = &shapes[0] else { panic!("radial") };
        // centred on the box (given in f32, so as close as f32 gets)
        assert!((center.x - 0.5).abs() < 1e-6 && (center.y - 0.275).abs() < 1e-6, "{center:?}");
        // half the box's width and height in long-edge fractions, the ellipse reaches past them
        assert!(*rx > 0.2 * 600.0 / 900.0 / 2.0);
        assert!(*ry > 0.15 / 2.0);
    }
}
