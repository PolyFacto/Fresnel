//! The `steadiness` command: how much a run of frames captured from a demo changes where nothing should
//! (docs/architecture/rendering.md#steadiness): the light test's `--capture-run` writes such runs, of a still scene
//! seen by a still camera or by one panning evenly between two frames.
//!
//! The frames are the PNG files of a directory, in the order of their names. Each is first moved back by what the
//! camera panned since the first, so that a steady renderer gives the same frame every time: exactly when the pan is
//! a whole number of pixels. By a fraction of a pixel (a drift: the frames then see what the renderer does between
//! two pixels, where rays at half the resolution fall on other pixels), each frame is moved back between its pixels,
//! blending the two nearest: the picture's own edges then vary a little too, and a run is read against another of
//! the same pan (without the effect, or before a change). The command then logs
//! how much each pixel's luma varies over the run, in levels of 255, and can write a picture of where. `--region`
//! keeps a rectangle of what every frame shows: what one effect does (a light's cone in the mist), apart from the
//! rest of the picture.

use std::fmt;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use fresnel_core::info;

use crate::cli::{Region, SteadinessRequest};
use crate::error::Error;
use crate::frame::{ALPHA, LEVELS, LUMA_WEIGHTS, RGBA, read_frame};
use crate::image::{Image, LayerFormat};

/// The extension of a run's frames.
const FRAME_EXTENSION: &str = "png";
/// Levels of 255 of luma: the shares of the pixels varying by each or more over the run are reported. 4 levels are
/// seen on a still picture by an eye looking for them, 16 by anyone.
const VARIATION_LEVELS: [f32; 4] = [4.0, 8.0, 16.0, 32.0];
/// The share of the pixels steadier than the high deviation reported: all but the hundredth least steady.
const HIGH_DEVIATION_RANK: f32 = 0.99;
/// How much the heat map amplifies a pixel's variation: one of an eighth of the whole range shows at full strength.
const HEATMAP_GAIN: f32 = 8.0;
/// The share of the picture's brightness the heat map keeps beneath the variation, to tell where it lies.
const HEATMAP_PICTURE_SHARE: f32 = 0.5;

/// Measures the run of frames of the request, logs it, and writes its heat map if asked.
///
/// # Errors
///
/// [`Error::ReadCaptures`] if the directory cannot be read or holds fewer than two frames; [`Error::ReadFrame`],
/// [`Error::InvalidFrame`] if a frame cannot be read, differs in size from the first, or if the camera panned
/// farther than the frames are wide, or if the region reaches beyond what every frame shows;
/// [`Error::WriteOutput`] if the heat map cannot be written.
pub(crate) fn run(request: &SteadinessRequest) -> Result<(), Error> {
    let frames = list_frames(&request.frames)?;
    let last = frames.len() - 1;
    // Pixels out of what every frame shows: what the camera panned over the run, a started pixel counting whole.
    let panned_px = (request.pan_px * last as f32).ceil() as usize;
    let mut size = (0, 0);
    let mut measured_size = (0, 0);
    let mut run: Option<Run> = None;
    for (index, path) in frames.iter().enumerate() {
        let frame = read_frame(path)?;
        let invalid = |problem: String| Error::InvalidFrame {
            path: path.clone(),
            problem,
        };
        let (width, height) = frame.size();
        if run.is_none() {
            size = (width, height);
        } else if size != (width, height) {
            return Err(invalid(format!(
                "{width}×{height} px, where the first frame is {}×{} px",
                size.0, size.1
            )));
        }
        let kept_px = (width as usize)
            .checked_sub(panned_px)
            .filter(|kept| *kept > 0);
        let kept_px = kept_px.ok_or_else(|| {
            invalid(format!(
                "{width} px wide, where the camera panned {panned_px} px over the run: nothing shows in every frame"
            ))
        })?;
        let shown = Region {
            x: 0,
            y: 0,
            width: kept_px as u32,
            height,
        };
        let region = request.region.unwrap_or(shown);
        let columns = region.x as usize..(region.x + region.width) as usize;
        let rows = region.y as usize..(region.y + region.height) as usize;
        if columns.end > kept_px || rows.end > height as usize {
            return Err(invalid(format!(
                "the region reaches {}×{} px, where every frame shows {kept_px}×{height} px",
                columns.end, rows.end
            )));
        }
        measured_size = (region.width, region.height);
        // The camera pans right, the picture moves left: what the last frame shows from its left edge, the first
        // shows what the camera panned since farther right.
        let ahead_px = request.pan_px * (last - index) as f32;
        let start_px = ahead_px.floor() as usize;
        let columns = start_px + columns.start..start_px + columns.end;
        let lumas = aligned_lumas(
            &frame.values(),
            width as usize,
            (columns, ahead_px.fract()),
            rows,
        );
        run.get_or_insert_with(|| Run::new(lumas.len())).add(&lumas);
    }
    let run = run.expect("`list_frames` gives two frames at least");
    let measured = run.measure();
    info!("{}", measured.steadiness);
    if let Some(path) = &request.heatmap {
        let (width, height) = measured_size;
        let heatmap = Image::from_values(LayerFormat::rgba8(), width, height, &measured.heatmap());
        fs::write(path, heatmap.encode()).map_err(|source| Error::WriteOutput {
            path: path.clone(),
            source,
        })?;
        info!("heat map written: `{}`", path.display());
    }
    Ok(())
}

/// The frames in `directory`: its PNG files, sorted by name, two at least.
fn list_frames(directory: &Path) -> Result<Vec<PathBuf>, Error> {
    let read_error = |problem: String| Error::ReadCaptures {
        path: directory.to_path_buf(),
        problem,
    };
    let mut frames: Vec<PathBuf> = fs::read_dir(directory)
        .map_err(|error| read_error(error.to_string()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == FRAME_EXTENSION)
        })
        .collect();
    if frames.len() < 2 {
        return Err(read_error(format!(
            "{} frame (`*.{FRAME_EXTENSION}`), where a run is two at least: capture one first, with the light test \
             demo's `--capture-run`",
            frames.len()
        )));
    }
    frames.sort();
    Ok(frames)
}

/// The luma, in levels of 255, of the pixels of a frame `width` pixels wide whose RGBA `values` go from 0 to 1: of
/// each of its `rows`, the pixels of `columns`, each blended with the pixel on its right by `toward_next`, from 0 to
/// 1: the picture moved left by that fraction of a pixel.
fn aligned_lumas(
    values: &[f32],
    width: usize,
    (columns, toward_next): (Range<usize>, f32),
    rows: Range<usize>,
) -> Vec<f32> {
    let luma = |pixel: &[f32; RGBA]| {
        let luma: f32 = pixel
            .iter()
            .zip(LUMA_WEIGHTS)
            .map(|(value, weight)| value * weight)
            .sum();
        luma * LEVELS
    };
    values
        .as_chunks::<RGBA>()
        .0
        .chunks_exact(width)
        .skip(rows.start)
        .take(rows.len())
        .flat_map(|row| {
            columns.clone().map(move |column| {
                let here = luma(&row[column]);
                // A whole pan reads no neighbor: the last column kept may be the frame's last.
                if toward_next > 0.0 {
                    here + (luma(&row[column + 1]) - here) * toward_next
                } else {
                    here
                }
            })
        })
        .collect()
}

/// The frames of a run seen so far: what each pixel's luma did, in levels of 255.
struct Run {
    frames: usize,
    least: Vec<f32>,
    most: Vec<f32>,
    /// In double precision: the deviation is the small difference of two large sums.
    sums: Vec<f64>,
    square_sums: Vec<f64>,
    /// The frame added last.
    last: Vec<f32>,
    /// The sum, over every pixel and every frame but the first, of how far the luma is from the frame before.
    step_sum: f64,
}

impl Run {
    /// A run of frames of `pixels` pixels, none seen yet.
    fn new(pixels: usize) -> Self {
        Self {
            frames: 0,
            least: vec![f32::INFINITY; pixels],
            most: vec![f32::NEG_INFINITY; pixels],
            sums: vec![0.0; pixels],
            square_sums: vec![0.0; pixels],
            last: Vec::new(),
            step_sum: 0.0,
        }
    }

    /// Adds the next frame, of pixels' luma `lumas`.
    fn add(&mut self, lumas: &[f32]) {
        for (index, &luma) in lumas.iter().enumerate() {
            self.least[index] = self.least[index].min(luma);
            self.most[index] = self.most[index].max(luma);
            self.sums[index] += f64::from(luma);
            self.square_sums[index] += f64::from(luma) * f64::from(luma);
        }
        let steps = self.last.iter().zip(lumas);
        self.step_sum += steps
            .map(|(last, luma)| f64::from((luma - last).abs()))
            .sum::<f64>();
        self.last.clear();
        self.last.extend_from_slice(lumas);
        self.frames += 1;
    }

    /// How steady the run was, and what each pixel did.
    fn measure(&self) -> Measured {
        let frames = self.frames.max(1) as f64;
        let pixels = self.sums.len().max(1) as f32;
        let means: Vec<f32> = self.sums.iter().map(|sum| (sum / frames) as f32).collect();
        let ranges: Vec<f32> = self
            .most
            .iter()
            .zip(&self.least)
            .map(|(most, least)| most - least)
            .collect();
        let mut deviations: Vec<f32> = self
            .sums
            .iter()
            .zip(&self.square_sums)
            .map(|(sum, square_sum)| {
                let mean = sum / frames;
                (square_sum / frames - mean * mean).max(0.0).sqrt() as f32
            })
            .collect();
        deviations.sort_by(f32::total_cmp);
        let high_rank =
            (HIGH_DEVIATION_RANK * (deviations.len().max(1) - 1) as f32).round() as usize;
        let steps = (self.frames.max(2) - 1) as f64 * f64::from(pixels);
        let steadiness = Steadiness {
            frames: self.frames,
            mean_deviation: deviations.iter().sum::<f32>() / pixels,
            high_deviation: deviations.get(high_rank).copied().unwrap_or(0.0),
            most_deviation: deviations.last().copied().unwrap_or(0.0),
            varying_shares: VARIATION_LEVELS.map(|levels| {
                ranges.iter().filter(|range| **range >= levels).count() as f32 / pixels
            }),
            mean_step: (self.step_sum / steps) as f32,
        };
        Measured {
            steadiness,
            means,
            ranges,
        }
    }
}

/// A run, measured: how steady it was, and each pixel's mean luma and the range of its luma, in levels of 255.
struct Measured {
    steadiness: Steadiness,
    means: Vec<f32>,
    ranges: Vec<f32>,
}

impl Measured {
    /// The RGBA values, from 0 to 1, of the picture of where the run varies: the frames' mean, dimmed and gray, red
    /// where the luma varies, [`HEATMAP_GAIN`] times its range.
    fn heatmap(&self) -> Vec<f32> {
        let mut values = vec![0.0; self.means.len() * RGBA];
        let pixels = self.means.iter().zip(&self.ranges);
        for ((mean, range), shown) in pixels.zip(values.as_chunks_mut::<RGBA>().0) {
            let picture = mean / LEVELS * HEATMAP_PICTURE_SHARE;
            let heat = (range / LEVELS * HEATMAP_GAIN).min(1.0);
            *shown = [picture.max(heat), picture, picture, 0.0];
            shown[ALPHA] = 1.0;
        }
        values
    }
}

/// How steady a run of frames is: how its pixels' luma varies over it, in levels of 255.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Steadiness {
    frames: usize,
    /// The mean, over the pixels, of the standard deviation of their luma over the run.
    mean_deviation: f32,
    /// The deviation of the pixel steadier than all but a hundredth ([`HIGH_DEVIATION_RANK`]).
    high_deviation: f32,
    /// The deviation of the least steady pixel.
    most_deviation: f32,
    /// The shares of the pixels, from 0 to 1, whose luma varies by each of [`VARIATION_LEVELS`] or more.
    varying_shares: [f32; VARIATION_LEVELS.len()],
    /// The mean, over the pixels and the frames, of how far the luma is from the frame before: what the eye reads
    /// as shimmer.
    mean_step: f32,
}

impl fmt::Display for Steadiness {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} frames, luma in levels of 255. Deviation: mean {:.2}, 99th percentile {:.2}, most {:.1}. Pixels \
             varying by",
            self.frames, self.mean_deviation, self.high_deviation, self.most_deviation
        )?;
        for (levels, share) in VARIATION_LEVELS.iter().zip(self.varying_shares) {
            write!(f, " {levels} levels or more: {:.2} %,", share * 100.0)?;
        }
        write!(
            f,
            " mean change from a frame to the next: {:.2}",
            self.mean_step
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TemporaryDirectory;

    /// A gray pixel of `luma` levels of 255.
    fn gray(luma: f32) -> [f32; RGBA] {
        let value = luma / LEVELS;
        [value, value, value, 1.0]
    }

    /// A frame of gray pixels of `lumas`, as a PNG file.
    fn frame_file(lumas: &[f32], width: u32) -> Vec<u8> {
        let values: Vec<f32> = lumas.iter().flat_map(|luma| gray(*luma)).collect();
        let height = lumas.len() as u32 / width;
        Image::from_values(LayerFormat::rgba8(), width, height, &values).encode()
    }

    fn measure(frames: &[&[f32]]) -> Measured {
        let mut run = Run::new(frames[0].len());
        for frame in frames {
            run.add(frame);
        }
        run.measure()
    }

    #[test]
    fn a_still_run_is_steady() {
        let frame = [10.0, 200.0, 37.0];
        let steadiness = measure(&[&frame, &frame, &frame]).steadiness;
        assert_eq!(steadiness.frames, 3);
        assert_eq!(steadiness.most_deviation, 0.0);
        assert_eq!(steadiness.varying_shares, [0.0; 4]);
        assert_eq!(steadiness.mean_step, 0.0);
    }

    #[test]
    fn a_pulsing_pixel_is_counted_by_how_far_it_varies() {
        // One pixel of two goes from 10 to 30 and back: 20 levels of range, 10 of deviation.
        let measured = measure(&[&[10.0, 50.0], &[30.0, 50.0], &[10.0, 50.0], &[30.0, 50.0]]);
        let steadiness = measured.steadiness;
        assert_eq!(steadiness.varying_shares, [0.5, 0.5, 0.5, 0.0]);
        assert!((steadiness.most_deviation - 10.0).abs() < 1e-4);
        assert!((steadiness.mean_deviation - 5.0).abs() < 1e-4);
        assert!(
            (steadiness.mean_step - 10.0).abs() < 1e-4,
            "20 levels for one pixel of two"
        );
        assert_eq!(measured.ranges, [20.0, 0.0]);
        assert_eq!(measured.means, [20.0, 50.0]);
    }

    #[test]
    fn the_heat_map_is_red_where_the_run_varies() {
        let heatmap = measure(&[&[0.0, 102.0], &[51.0, 102.0]]).heatmap();
        // 51 levels of range, a fifth of the whole, at full strength once amplified; beneath, a mean of 25.5.
        assert_eq!(heatmap[..RGBA], [1.0, 0.05, 0.05, 1.0]);
        assert_eq!(heatmap[RGBA..], [0.2, 0.2, 0.2, 1.0]);
    }

    #[test]
    fn panned_frames_are_moved_back_before_they_are_compared() {
        // The camera pans a pixel right between two frames: the picture moves a pixel left.
        let directory = TemporaryDirectory::new("steadiness_pan");
        directory.write(
            Path::new("000.png"),
            &frame_file(&[10.0, 20.0, 30.0, 40.0], 4),
        );
        directory.write(
            Path::new("001.png"),
            &frame_file(&[20.0, 30.0, 40.0, 50.0], 4),
        );
        directory.write(
            Path::new("002.png"),
            &frame_file(&[30.0, 40.0, 50.0, 60.0], 4),
        );
        directory.write(Path::new("notes.txt"), b"not a frame");
        let heatmap = directory.path().join("heat").join("map.png");
        fs::create_dir_all(heatmap.parent().expect("in a directory")).expect("created");
        let mut request = SteadinessRequest {
            frames: directory.path().to_path_buf(),
            pan_px: 1.0,
            region: None,
            heatmap: Some(heatmap.clone()),
        };
        run(&request).expect("three frames of the same size");
        let written = read_frame(&heatmap).expect("the heat map is written");
        assert_eq!(written.size(), (2, 1), "what every frame shows");
        // 30 and 40 in every frame: nothing varies, the picture alone shows.
        assert!(
            written
                .values()
                .as_chunks::<RGBA>()
                .0
                .iter()
                .all(|pixel| pixel[0] == pixel[1])
        );

        request.pan_px = 2.0;
        let problem = run(&request)
            .expect_err("nothing shows in every frame")
            .to_string();
        assert!(
            problem.contains("the camera panned 4 px over the run"),
            "{problem}"
        );
    }

    #[test]
    fn a_drift_moves_the_frames_back_between_their_pixels() {
        // A ramp of 10 levels a pixel, the camera drifting half a pixel right between two frames: the picture moves
        // half a pixel left, 5 levels more at every pixel.
        let directory = TemporaryDirectory::new("steadiness_drift");
        directory.write(
            Path::new("000.png"),
            &frame_file(&[10.0, 20.0, 30.0, 40.0], 4),
        );
        directory.write(
            Path::new("001.png"),
            &frame_file(&[15.0, 25.0, 35.0, 45.0], 4),
        );
        directory.write(
            Path::new("002.png"),
            &frame_file(&[20.0, 30.0, 40.0, 50.0], 4),
        );
        let heatmap = directory.path().join("map.png");
        let request = SteadinessRequest {
            frames: directory.path().to_path_buf(),
            pan_px: 0.5,
            region: None,
            heatmap: Some(heatmap.clone()),
        };
        run(&request).expect("three frames of the same size");
        let written = read_frame(&heatmap).expect("the heat map is written");
        assert_eq!(written.size(), (3, 1), "a pixel panned over the run");
        // 20, 30 and 40 in every frame once moved back: nothing varies.
        assert!(
            written
                .values()
                .as_chunks::<RGBA>()
                .0
                .iter()
                .all(|pixel| pixel[0] == pixel[1])
        );
    }

    #[test]
    fn a_region_is_measured_alone() {
        // Two rows of three pixels; the last of the first row alone varies.
        let directory = TemporaryDirectory::new("steadiness_region");
        directory.write(
            Path::new("000.png"),
            &frame_file(&[10.0, 20.0, 30.0, 40.0, 50.0, 60.0], 3),
        );
        directory.write(
            Path::new("001.png"),
            &frame_file(&[10.0, 20.0, 90.0, 40.0, 50.0, 60.0], 3),
        );
        let heatmap = directory.path().join("map.png");
        let mut request = SteadinessRequest {
            frames: directory.path().to_path_buf(),
            pan_px: 0.0,
            region: Some(Region {
                x: 1,
                y: 0,
                width: 2,
                height: 1,
            }),
            heatmap: Some(heatmap.clone()),
        };
        run(&request).expect("the region lies within the frames");
        let written = read_frame(&heatmap).expect("the heat map is written");
        assert_eq!(written.size(), (2, 1), "the region's");
        let values = written.values();
        let pixels = values.as_chunks::<RGBA>().0;
        assert_eq!(pixels[0][0], pixels[0][1], "20 in both frames");
        assert!(pixels[1][0] > pixels[1][1], "30 then 90: red");

        request.region = Some(Region {
            x: 1,
            y: 1,
            width: 2,
            height: 2,
        });
        let problem = run(&request)
            .expect_err("the region reaches below the frames")
            .to_string();
        assert!(
            problem.contains("the region reaches 3×3 px, where every frame shows 3×2 px"),
            "{problem}"
        );
    }

    #[test]
    fn a_run_is_two_frames_at_least_of_one_size() {
        let directory = TemporaryDirectory::new("steadiness_frames");
        directory.write(Path::new("000.png"), &frame_file(&[10.0, 20.0], 2));
        let request = SteadinessRequest {
            frames: directory.path().to_path_buf(),
            pan_px: 0.0,
            region: None,
            heatmap: None,
        };
        let problem = run(&request).expect_err("one frame is no run").to_string();
        assert!(problem.contains("1 frame"), "{problem}");
        directory.write(Path::new("001.png"), &frame_file(&[10.0, 20.0], 1));
        let problem = run(&request)
            .expect_err("the frames differ in size")
            .to_string();
        assert!(
            problem.contains("1×2 px, where the first frame is 2×1 px"),
            "{problem}"
        );
    }
}
