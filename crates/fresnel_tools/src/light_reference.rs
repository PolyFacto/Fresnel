//! The `light-reference` command: what the light test demo captured, rendered again in Blender (Cycles, direct light
//! only, the same camera, lights and exposure), then compared (docs/architecture/rendering.md#light-test).
//!
//! Each capture is a directory holding `fresnel.png`, the demo's frame, and `shot.json`, its description. Blender
//! writes `blender.png` beside them (`blender/light_reference.py`); the tool then writes `comparison.png`, Fresnel's
//! frame, Blender's and their difference side by side, and logs how far they differ, into `comparison.txt` of the
//! captures' directory too.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use fresnel_core::info;

use crate::blender::{Blender, Script};
use crate::cli::LightReferenceRequest;
use crate::error::Error;
use crate::image::{Image, LayerFormat, Rect};

/// The files of a capture, as the demo and the script name them.
const DESCRIPTION_FILE: &str = "shot.json";
const FRESNEL_FILE: &str = "fresnel.png";
const BLENDER_FILE: &str = "blender.png";
/// What the tool writes: into each capture, and into the captures' directory.
const COMPARISON_FILE: &str = "comparison.png";
const REPORT_FILE: &str = "comparison.txt";

/// Levels of 255 of an 8-bit sRGB value.
const LEVELS: f32 = 255.0;
/// How much the difference image amplifies the difference: a difference of a sixteenth shows at full strength.
const DIFFERENCE_GAIN: f32 = 16.0;
/// A difference of this many levels of luma, or more, is one the eye sees side by side.
const VISIBLE_LEVELS: f32 = 8.0;
/// Rec. 709's luma weights, applied to sRGB-encoded values: the brightness of a pixel as shown.
const LUMA_WEIGHTS: [f32; 3] = [0.2126, 0.7152, 0.0722];
/// Channels of an RGBA pixel, and the index of its alpha.
const RGBA: usize = 4;
const ALPHA: usize = 3;

/// Renders every capture of the request in Blender, then compares each with Fresnel's frame.
///
/// # Errors
///
/// [`Error::ReadCaptures`] if the captures' directory cannot be read or holds none; those of
/// [`Blender::run`]; [`Error::ReadFrame`], [`Error::InvalidFrame`] if a frame cannot be read, or the two of a
/// capture differ in size; [`Error::WriteOutput`] if a comparison cannot be written.
pub(crate) fn run(request: &LightReferenceRequest) -> Result<(), Error> {
    let captures = list_captures(&request.captures)?;
    let absolute = |path: &Path| std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut arguments = vec![OsString::from(absolute(&request.models))];
    arguments.extend(
        captures
            .iter()
            .map(|capture| absolute(capture).into_os_string()),
    );
    Blender::locate(request.blender.clone()).run(Script::LightReference, None, &arguments)?;
    let mut report = format!(
        "capture: mean difference of luma, Fresnel less Blender (levels of 255); mean of its absolute value; \
         share of the pixels differing by {VISIBLE_LEVELS} levels or more; mean difference of red, green and blue\n",
    );
    for capture in &captures {
        let difference = compare(capture)?;
        let name = capture
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let line = format!("{name}: {difference}");
        info!("{line}");
        let _ = writeln!(report, "{line}");
    }
    let path = request.captures.join(REPORT_FILE);
    fs::write(&path, report).map_err(|source| Error::WriteOutput { path, source })?;
    Ok(())
}

/// The captures in `directory`: its subdirectories holding a description, sorted by name.
fn list_captures(directory: &Path) -> Result<Vec<PathBuf>, Error> {
    let read_error = |problem: String| Error::ReadCaptures {
        path: directory.to_path_buf(),
        problem,
    };
    let mut captures: Vec<PathBuf> = fs::read_dir(directory)
        .map_err(|error| read_error(error.to_string()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.join(DESCRIPTION_FILE).is_file())
        .collect();
    if captures.is_empty() {
        return Err(read_error(format!(
            "no capture: run the light test demo first, which writes `<capture>/{DESCRIPTION_FILE}`"
        )));
    }
    captures.sort();
    Ok(captures)
}

/// Writes the comparison of `capture`'s frames, and returns how far they differ.
fn compare(capture: &Path) -> Result<Difference, Error> {
    let fresnel = read_frame(&capture.join(FRESNEL_FILE))?;
    let blender_path = capture.join(BLENDER_FILE);
    let blender = read_frame(&blender_path)?;
    let (width, height) = fresnel.size();
    if blender.size() != (width, height) {
        return Err(Error::InvalidFrame {
            path: blender_path,
            problem: format!(
                "{:?} px, where Fresnel's frame is {width}×{height} px",
                blender.size()
            ),
        });
    }
    let (difference, image) = Difference::of(&fresnel.values(), &blender.values());
    let image = Image::from_values(LayerFormat::rgba8(), width, height, &image);
    let shown = [&fresnel, &blender, &image];
    let mut comparison = Image::empty(LayerFormat::rgba8(), shown.len() as u32 * width, height);
    let whole = Rect {
        x: 0,
        y: 0,
        width,
        height,
    };
    for (column, frame) in shown.into_iter().enumerate() {
        comparison.copy(frame, whole, column as u32 * width, 0);
    }
    let path = capture.join(COMPARISON_FILE);
    fs::write(&path, comparison.encode()).map_err(|source| Error::WriteOutput { path, source })?;
    Ok(difference)
}

/// A frame of a capture, 8-bit RGBA.
fn read_frame(path: &Path) -> Result<Image, Error> {
    let bytes = fs::read(path).map_err(|source| Error::ReadFrame {
        path: path.to_path_buf(),
        source,
    })?;
    Image::decode(&bytes, LayerFormat::rgba8()).map_err(|problem| Error::InvalidFrame {
        path: path.to_path_buf(),
        problem,
    })
}

/// How far Fresnel's frame differs from Blender's, in levels of 255 of their sRGB-encoded values.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Difference {
    /// The mean of Fresnel's luma less Blender's: above 0, Fresnel is brighter.
    mean: f32,
    /// The mean of its absolute value.
    mean_absolute: f32,
    /// The share of the pixels whose luma differs by [`VISIBLE_LEVELS`] or more, from 0 to 1.
    visible_share: f32,
    /// The mean of Fresnel's red, green and blue less Blender's: how the colors drift.
    mean_channels: [f32; 3],
}

impl Difference {
    /// How far the RGBA `fresnel` values (from 0 to 1) differ from `blender`'s, and the image of the difference:
    /// red where Fresnel is brighter, blue where it is darker, amplified [`DIFFERENCE_GAIN`] times, black where they
    /// agree.
    fn of(fresnel: &[f32], blender: &[f32]) -> (Self, Vec<f32>) {
        let pixels = fresnel.len() / RGBA;
        let mut sums = Self {
            mean: 0.0,
            mean_absolute: 0.0,
            visible_share: 0.0,
            mean_channels: [0.0; 3],
        };
        let mut image = vec![0.0; fresnel.len()];
        let pairs = fresnel
            .as_chunks::<RGBA>()
            .0
            .iter()
            .zip(blender.as_chunks::<RGBA>().0);
        for ((fresnel, blender), shown) in pairs.zip(image.as_chunks_mut::<RGBA>().0) {
            let mut luma = 0.0;
            for channel in 0..3 {
                let difference = fresnel[channel] - blender[channel];
                sums.mean_channels[channel] += difference;
                luma += difference * LUMA_WEIGHTS[channel];
            }
            sums.mean += luma;
            sums.mean_absolute += luma.abs();
            if luma.abs() * LEVELS >= VISIBLE_LEVELS {
                sums.visible_share += 1.0;
            }
            let strength = (luma.abs() * DIFFERENCE_GAIN).min(1.0);
            let channel = if luma > 0.0 { 0 } else { 2 };
            shown[channel] = strength;
            shown[ALPHA] = 1.0;
        }
        let count = pixels.max(1) as f32;
        let difference = Self {
            mean: sums.mean / count * LEVELS,
            mean_absolute: sums.mean_absolute / count * LEVELS,
            visible_share: sums.visible_share / count,
            mean_channels: sums.mean_channels.map(|sum| sum / count * LEVELS),
        };
        (difference, image)
    }
}

impl std::fmt::Display for Difference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [red, green, blue] = self.mean_channels;
        write!(
            f,
            "{:+.1}; {:.1}; {:.0} %; {red:+.1} {green:+.1} {blue:+.1}",
            self.mean,
            self.mean_absolute,
            self.visible_share * 100.0
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(red: f32, green: f32, blue: f32) -> [f32; RGBA] {
        [red, green, blue, 1.0]
    }

    #[test]
    fn equal_frames_do_not_differ() {
        let frame = [pixel(0.2, 0.4, 0.6), pixel(1.0, 1.0, 1.0)].concat();
        let (difference, image) = Difference::of(&frame, &frame);
        assert_eq!(difference.mean, 0.0);
        assert_eq!(difference.visible_share, 0.0);
        assert_eq!(image, [pixel(0.0, 0.0, 0.0), pixel(0.0, 0.0, 0.0)].concat());
    }

    #[test]
    fn brighter_shows_red_darker_blue() {
        let fresnel = [pixel(0.5, 0.5, 0.5), pixel(0.5, 0.5, 0.5)].concat();
        let blender = [pixel(0.4, 0.4, 0.4), pixel(0.52, 0.52, 0.52)].concat();
        let (difference, image) = Difference::of(&fresnel, &blender);
        // +0.1 and -0.02 of the whole: +0.04 on average, 0.06 absolute.
        assert!((difference.mean - 0.04 * LEVELS).abs() < 1e-3);
        assert!((difference.mean_absolute - 0.06 * LEVELS).abs() < 1e-3);
        assert_eq!(
            difference.visible_share, 0.5,
            "only 25 levels are seen; 5 are not"
        );
        assert!(image[0] == 1.0 && image[2] == 0.0, "red, at full strength");
        assert!(
            image[RGBA] == 0.0 && (image[RGBA + 2] - 0.32).abs() < 1e-4,
            "blue"
        );
    }

    #[test]
    fn captures_are_the_directories_holding_a_description() {
        let directory =
            std::env::temp_dir().join(format!("fresnel_light_reference_{}", std::process::id()));
        for (capture, has_description) in [("02_sun", true), ("01_ambient", true), ("notes", false)]
        {
            let path = directory.join(capture);
            fs::create_dir_all(&path).expect("the temporary directory is writable");
            if has_description {
                fs::write(path.join(DESCRIPTION_FILE), "{}").expect("written");
            }
        }
        let captures = list_captures(&directory).expect("two captures");
        let _ = fs::remove_dir_all(&directory);
        assert_eq!(
            captures,
            [directory.join("01_ambient"), directory.join("02_sun")]
        );
    }
}
