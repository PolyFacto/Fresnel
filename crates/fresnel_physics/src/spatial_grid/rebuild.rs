//! The rebuild of a grid: a counting sort of the points by cell, split in two passes so that both run in
//! parallel, with the same result on any number of threads.
//!
//! 1. **Stage**: the points are cut into chunks of [`CHUNK_LEN`]. Each chunk, on its own, sorts its points by
//!    band (a range of whole rows of cells) into its part of a staging buffer.
//! 2. **Sort**: each band, on its own, gathers its points from every chunk, in chunk order, and sorts them by
//!    cell into its own range of the grid.
//!
//! Both sorts are stable, and chunks are visited in order: the points of a cell keep the order they were given
//! in, whatever thread sorted them. Each job writes only its own chunk or band, so no job waits for another, and
//! nothing is allocated once the buffers have grown.

use std::iter;

use fresnel_core::profile_scope;
use fresnel_jobs::{JobSystem, Splittable};

use super::layout::Layout;
use super::{GroundPoint, SpatialGrid};

/// Points per chunk of the stage pass: about 10 µs of work, the smallest batch worth a job
/// (`docs/architecture/jobs.md`).
const CHUNK_LEN: usize = 2_048;
/// Why a rebuild may panic: indices into the points are stored as `u32`.
const TOO_MANY_POINTS: &str = "a grid holds at most u32::MAX points";

/// A point with the index of its cell, as staged between the two passes.
#[derive(Clone, Copy, Default)]
struct Staged {
    cell: u32,
    point: GroundPoint,
}

/// The buffers of a rebuild, kept from one rebuild to the next so that they stop growing.
#[derive(Default)]
pub(super) struct Staging {
    /// The points of each chunk, grouped by band; one entry per input point.
    staged: Vec<Staged>,
    /// For each chunk, in order, the start of each band's points in the chunk's part of `staged`, plus one entry
    /// holding the chunk's length: with `bounds` a chunk's entries, its points of band `b` are
    /// `bounds[b]..bounds[b + 1]`.
    band_bounds: Vec<u32>,
    /// Index in the grid's points of each band's first point; one more entry than bands, the last holding the
    /// number of points.
    band_starts: Vec<u32>,
}

impl SpatialGrid {
    /// Replaces the grid's points with `points`, bucketed by cell, in parallel on `jobs`.
    ///
    /// The points of each cell keep their order in `points`: the result depends on `points` only, not on the
    /// number of workers. Nothing is allocated once the grid has held as many points. To bucket components of
    /// entities, gather them first with `Query::par_map_into`, in parallel too.
    ///
    /// # Panics
    ///
    /// If `points` holds more than `u32::MAX` points.
    pub fn rebuild(&mut self, jobs: &JobSystem, points: &[GroundPoint]) {
        let Self {
            layout,
            cell_starts,
            points: sorted,
            staging,
        } = self;
        let point_count = u32::try_from(points.len()).expect(TOO_MANY_POINTS);
        staging.stage(layout, jobs, points);
        sorted.resize(points.len(), GroundPoint::default());
        let cell_count = layout.cell_count();
        staging.sort(layout, jobs, &mut cell_starts[..cell_count], sorted);
        cell_starts[cell_count] = point_count;
    }
}

impl Staging {
    /// First pass: sorts each chunk of `points` by band, then counts the points of each band.
    fn stage(&mut self, layout: &Layout, jobs: &JobSystem, points: &[GroundPoint]) {
        profile_scope!("physics.grid_stage");
        let stride = layout.band_count() + 1;
        let chunk_count = points.len().div_ceil(CHUNK_LEN);
        self.staged.resize(points.len(), Staged::default());
        self.band_bounds.resize(chunk_count * stride, 0);
        let chunks = Chunks {
            input: points,
            staged: &mut self.staged,
            band_bounds: &mut self.band_bounds,
            stride,
        };
        // One chunk per job: a chunk is already the smallest batch worth a job.
        jobs.parallel_for_split(chunks, 1, |_, chunks| chunks.stage(layout));

        // A band starts after the points of the bands before it, in every chunk.
        self.band_starts.clear();
        self.band_starts.resize(stride, 0);
        for bounds in self.band_bounds.chunks(stride) {
            for (start, bound) in self.band_starts.iter_mut().zip(bounds) {
                *start += bound;
            }
        }
    }

    /// Second pass: sorts each band's points by cell into `points`, its range of cells of `cell_starts`
    /// receiving where each cell starts.
    fn sort(
        &self,
        layout: &Layout,
        jobs: &JobSystem,
        cell_starts: &mut [u32],
        points: &mut [GroundPoint],
    ) {
        profile_scope!("physics.grid_sort");
        let bands = Bands {
            cell_starts,
            points,
            band_starts: &self.band_starts,
            cells_per_band: layout.cells_per_band(),
        };
        // One band per job: there are few, and each holds many cells.
        jobs.parallel_for_split(bands, 1, |first_band, bands| {
            bands.sort(first_band, layout, self);
        });
    }

    /// The points of `band`: one run per chunk, in chunk order.
    fn band_runs(&self, band: usize, stride: usize) -> impl DoubleEndedIterator<Item = &[Staged]> {
        self.band_bounds
            .chunks(stride)
            .zip(self.staged.chunks(CHUNK_LEN))
            .map(move |(bounds, chunk)| &chunk[bounds[band] as usize..bounds[band + 1] as usize])
    }
}

/// Consecutive chunks of the stage pass: their input points, their part of the staging buffer and their band
/// bounds, cut together.
struct Chunks<'a> {
    input: &'a [GroundPoint],
    staged: &'a mut [Staged],
    band_bounds: &'a mut [u32],
    /// Band bounds per chunk: one more than bands.
    stride: usize,
}

impl Splittable for Chunks<'_> {
    fn item_count(&self) -> usize {
        self.input.len().div_ceil(CHUNK_LEN)
    }

    fn split_at(self, mid: usize) -> (Self, Self) {
        let (input_before, input_after) = self.input.split_at(mid * CHUNK_LEN);
        let (staged_before, staged_after) = self.staged.split_at_mut(mid * CHUNK_LEN);
        let (bounds_before, bounds_after) = self.band_bounds.split_at_mut(mid * self.stride);
        (
            Self {
                input: input_before,
                staged: staged_before,
                band_bounds: bounds_before,
                stride: self.stride,
            },
            Self {
                input: input_after,
                staged: staged_after,
                band_bounds: bounds_after,
                stride: self.stride,
            },
        )
    }
}

impl Chunks<'_> {
    /// Sorts each chunk's points by band.
    fn stage(self, layout: &Layout) {
        let chunks = self
            .input
            .chunks(CHUNK_LEN)
            .zip(self.staged.chunks_mut(CHUNK_LEN))
            .zip(self.band_bounds.chunks_mut(self.stride));
        for ((input, staged), bounds) in chunks {
            let (band_starts, chunk_len) = bounds.split_at_mut(bounds.len() - 1);
            counting_sort(
                || iter::once(input),
                |&point| layout.cell_and_band(point).1,
                |&point| Staged {
                    // Lossless: the layout has at most `u32::MAX` cells.
                    cell: layout.cell_and_band(point).0 as u32,
                    point,
                },
                0,
                band_starts,
                staged,
            );
            // Lossless: a chunk holds `CHUNK_LEN` points at most.
            chunk_len[0] = input.len() as u32;
        }
    }
}

/// Consecutive bands of the sort pass: their cells' starts and their points in the grid, cut together.
struct Bands<'a> {
    cell_starts: &'a mut [u32],
    points: &'a mut [GroundPoint],
    /// Start of each band's points in the grid, plus the end of the last band.
    band_starts: &'a [u32],
    cells_per_band: usize,
}

impl Splittable for Bands<'_> {
    fn item_count(&self) -> usize {
        self.band_starts.len() - 1
    }

    fn split_at(self, mid: usize) -> (Self, Self) {
        let (cells_before, cells_after) = self.cell_starts.split_at_mut(mid * self.cells_per_band);
        let points_mid = (self.band_starts[mid] - self.band_starts[0]) as usize;
        let (points_before, points_after) = self.points.split_at_mut(points_mid);
        (
            Self {
                cell_starts: cells_before,
                points: points_before,
                band_starts: &self.band_starts[..=mid],
                cells_per_band: self.cells_per_band,
            },
            Self {
                cell_starts: cells_after,
                points: points_after,
                band_starts: &self.band_starts[mid..],
                cells_per_band: self.cells_per_band,
            },
        )
    }
}

impl Bands<'_> {
    /// Sorts the points of each band, the first of which is band `first_band` of the grid, by cell.
    fn sort(self, first_band: usize, layout: &Layout, staging: &Staging) {
        let stride = layout.band_count() + 1;
        let mut points = self.points;
        let cell_starts = self.cell_starts.chunks_mut(self.cells_per_band);
        for ((band, cell_starts), bounds) in (first_band..)
            .zip(cell_starts)
            .zip(self.band_starts.windows(2))
        {
            let first_cell = band * self.cells_per_band;
            let (band_points, rest) = points.split_at_mut((bounds[1] - bounds[0]) as usize);
            points = rest;
            counting_sort(
                || staging.band_runs(band, stride),
                |staged| staged.cell as usize - first_cell,
                |staged| staged.point,
                bounds[0],
                cell_starts,
                band_points,
            );
        }
    }
}

/// Sorts the items of the runs `runs()` yields into `out` by key, keeping their order among equal keys (a
/// stable counting sort), and leaves in `starts` where each key's items start in `out`, plus `base`.
///
/// `runs()` yields the same runs at each call; `key` gives each item's key, below `starts.len()`; `value` gives
/// what `out` receives for it; `out` has one place per item.
fn counting_sort<'r, T: 'r, O, R>(
    runs: impl Fn() -> R,
    key: impl Fn(&T) -> usize,
    value: impl Fn(&T) -> O,
    base: u32,
    starts: &mut [u32],
    out: &mut [O],
) where
    R: DoubleEndedIterator<Item = &'r [T]>,
{
    // Count the items of each key...
    starts.fill(0);
    for item in runs().flatten() {
        starts[key(item)] += 1;
    }
    // ... turn the counts into the end of each key's range...
    let mut end = base;
    for start in starts.iter_mut() {
        end += *start;
        *start = end;
    }
    // ... then fill each range from its end, items taken backwards so that they keep their order: once filled,
    // each entry holds the start of its range.
    for run in runs().rev() {
        for item in run.iter().rev() {
            let start = &mut starts[key(item)];
            *start -= 1;
            out[(*start - base) as usize] = value(item);
        }
    }
}
