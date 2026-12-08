//! Job system demo: the same work on one thread and on the pool, with the speed-up and each worker's load.
//!
//! Run with `cargo run -p fresnel_jobs --example jobs_demo --release --features profiling`.
//!
//! Each frame computes an image of the Mandelbrot set, pixel by pixel: rows in the middle cost much more
//! than rows at the edges, the kind of uneven work that work stealing balances. The demo times frames computed
//! sequentially, then with `parallel_for_mut`, then as a task graph (two halves, then a summary task that
//! depends on both), and prints how busy each worker was during the last frame.

#![allow(
    clippy::print_stdout,
    reason = "the demo prints its report on standard output"
)]

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use fresnel_core::profile::{FrameProfile, ThreadProfile, collect_frame};
use fresnel_jobs::{JobSystem, TaskGraph};

/// Image size, in pixels.
const WIDTH: usize = 1_024;
const HEIGHT: usize = 768;
/// Rows per batch of the parallel loop: 192 batches, enough to balance uneven rows over many workers.
const ROWS_PER_BATCH: usize = 4;
/// Frames timed per mode; the report shows the fastest, the least disturbed by the rest of the system.
const FRAME_COUNT: u32 = 10;
/// Iterations after which a point is considered inside the set: the cost of the darkest pixels.
const MAX_ITERATIONS: u32 = 256;
/// Squared magnitude beyond which a point escapes the set.
const ESCAPE_RADIUS_SQUARED: f64 = 4.0;
/// Region of the complex plane shown: left edge, top edge, width (the height follows the image ratio).
const VIEW_LEFT: f64 = -2.2;
const VIEW_TOP: f64 = 1.2;
const VIEW_WIDTH: f64 = 3.2;
/// Microseconds in a second, for the report.
const MICROS_PER_SEC: f64 = 1e6;
/// Nanoseconds in a microsecond, for the report.
const NANOS_PER_MICRO: f64 = 1e3;
/// A ratio expressed as a percentage.
const PERCENT: f64 = 100.0;

/// Iterations before the point of pixel (`x`, `y`) escapes, up to [`MAX_ITERATIONS`].
fn escape_time(x: usize, y: usize) -> u32 {
    let scale = VIEW_WIDTH / WIDTH as f64;
    let (c_re, c_im) = (VIEW_LEFT + x as f64 * scale, VIEW_TOP - y as f64 * scale);
    let (mut re, mut im) = (0.0_f64, 0.0_f64);
    for iteration in 0..MAX_ITERATIONS {
        if re * re + im * im > ESCAPE_RADIUS_SQUARED {
            return iteration;
        }
        (re, im) = (re * re - im * im + c_re, 2.0 * re * im + c_im);
    }
    MAX_ITERATIONS
}

/// Computes `rows`, which start at row `first_row` of the image.
fn shade_rows(first_row: usize, rows: &mut [u32]) {
    for (offset, pixel) in rows.iter_mut().enumerate() {
        let index = first_row * WIDTH + offset;
        *pixel = escape_time(index % WIDTH, index / WIDTH);
    }
}

/// Computes the half of the image starting at row `first_row` in parallel, and stores its pixels' sum.
fn shade_half(jobs: &JobSystem, half: &mut [u32], first_row: usize, sum: &AtomicU64) {
    jobs.parallel_for_mut(half, ROWS_PER_BATCH * WIDTH, |first_pixel, rows| {
        shade_rows(first_row + first_pixel / WIDTH, rows);
    });
    sum.store(pixel_sum(half), Ordering::Relaxed);
}

fn pixel_sum(pixels: &[u32]) -> u64 {
    pixels.iter().map(|&pixel| u64::from(pixel)).sum()
}

/// Runs `frame` [`FRAME_COUNT`] times and returns the fastest duration.
fn fastest(mut frame: impl FnMut()) -> Duration {
    (0..FRAME_COUNT)
        .map(|_| {
            let start = Instant::now();
            frame();
            start.elapsed()
        })
        .min()
        .unwrap_or_default()
}

fn print_mode(name: &str, duration: Duration, sequential: Duration) {
    let speed_up = sequential.as_secs_f64() / duration.as_secs_f64();
    println!(
        "  {name:<28} {:>8.0} µs   x{speed_up:.1}",
        duration.as_secs_f64() * MICROS_PER_SEC
    );
}

/// Total time of the zones named `name` on `thread`, in nanoseconds.
fn zone_total_nanos(thread: &ThreadProfile, name: &str) -> u64 {
    thread
        .zones()
        .iter()
        .filter(|zone| zone.name() == name)
        .map(|zone| zone.duration_nanos())
        .sum()
}

fn print_worker_load(frame: &FrameProfile, frame_duration: Duration) {
    println!("Worker load during the last task graph frame:");
    let frame_micros = frame_duration.as_secs_f64() * MICROS_PER_SEC;
    for thread in frame.threads() {
        let busy_nanos = zone_total_nanos(thread, "jobs.busy")
            .saturating_sub(zone_total_nanos(thread, "jobs.wait"));
        let busy_micros = busy_nanos as f64 / NANOS_PER_MICRO;
        let percent = PERCENT * busy_micros / frame_micros;
        println!(
            "  {:<20} busy {busy_micros:>8.0} µs ({percent:>3.0} %)",
            thread.label()
        );
    }
    for sample in frame.counters() {
        println!("  {:<20} {}", sample.name(), sample.value());
    }
}

fn main() {
    let jobs = JobSystem::new().expect("the OS can create the worker threads");
    let mut image = vec![0_u32; WIDTH * HEIGHT];
    println!(
        "{} workers, {WIDTH}x{HEIGHT} pixels, fastest of {FRAME_COUNT} frames:",
        jobs.worker_count()
    );

    let sequential = fastest(|| shade_rows(0, &mut image));
    let checksum = pixel_sum(&image);
    print_mode("sequential", sequential, sequential);

    let parallel = fastest(|| {
        jobs.parallel_for_mut(&mut image, ROWS_PER_BATCH * WIDTH, |first_pixel, rows| {
            shade_rows(first_pixel / WIDTH, rows);
        });
    });
    print_mode("parallel_for_mut", parallel, sequential);

    let mut profile = FrameProfile::new();
    let mut last_frame = Duration::ZERO;
    let (top_sum, bottom_sum, total) = (AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0));
    let graph_frame = fastest(|| {
        let (top, bottom) = image.split_at_mut(WIDTH * HEIGHT / 2);
        let mut graph = TaskGraph::new();
        let shade_top = graph
            .add(|| shade_half(&jobs, top, 0, &top_sum), &[])
            .expect("no dependency");
        let shade_bottom = graph
            .add(|| shade_half(&jobs, bottom, HEIGHT / 2, &bottom_sum), &[])
            .expect("no dependency");
        graph
            .add(
                || {
                    total.store(
                        top_sum.load(Ordering::Relaxed) + bottom_sum.load(Ordering::Relaxed),
                        Ordering::Relaxed,
                    )
                },
                &[shade_top, shade_bottom],
            )
            .expect("dependencies are in the graph");
        collect_frame(&mut profile);
        let start = Instant::now();
        jobs.run(&mut graph);
        last_frame = start.elapsed();
    });
    print_mode("task graph", graph_frame, sequential);
    assert_eq!(
        total.into_inner(),
        checksum,
        "every mode computes the same image"
    );

    // Stopping the workers closes their last zones, so the collection sees the whole frame.
    drop(jobs);
    collect_frame(&mut profile);
    print_worker_load(&profile, last_frame);
}
