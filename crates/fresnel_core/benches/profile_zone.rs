//! Cost of profiling zones and counters at their call sites.
//!
//! Run with and without the feature:
//!
//! ```text
//! cargo bench -p fresnel_core --bench profile_zone --features profiling
//! cargo bench -p fresnel_core --bench profile_zone
//! ```
//!
//! Each case measures one simulated frame: [`CALLS_PER_FRAME`] calls, then a collection as the main loop will do,
//! so the cost includes collection. Without the feature, every case must cost the same as the baseline. The two
//! configurations are reported under different group names, so each keeps its own history for comparisons.

use std::hint::black_box;

use criterion::measurement::WallTime;
use criterion::{BenchmarkGroup, Criterion, criterion_group, criterion_main};
use fresnel_core::{profile_count, profile_scope};

/// Calls per simulated frame: in the range of the zones a busy frame records.
const CALLS_PER_FRAME: u32 = 1_000;

/// Collects frames like the main loop; does nothing without the `profiling` feature.
#[derive(Default)]
struct FrameCollector {
    #[cfg(feature = "profiling")]
    frame: fresnel_core::profile::FrameProfile,
}

impl FrameCollector {
    fn end_frame(&mut self) {
        #[cfg(feature = "profiling")]
        fresnel_core::profile::collect_frame(&mut self.frame);
    }
}

/// Measures one frame made of [`CALLS_PER_FRAME`] calls to `call` followed by a collection.
fn bench_frame(group: &mut BenchmarkGroup<'_, WallTime>, name: &str, call: impl Fn(u32)) {
    let mut collector = FrameCollector::default();
    group.bench_function(name, |bencher| {
        bencher.iter(|| {
            for index in 0..CALLS_PER_FRAME {
                call(black_box(index));
            }
            collector.end_frame();
        });
    });
}

fn profile_zone(criterion: &mut Criterion) {
    let group_name = if cfg!(feature = "profiling") {
        "profile_zone (profiling enabled)"
    } else {
        "profile_zone (profiling disabled)"
    };
    let mut group = criterion.benchmark_group(group_name);

    bench_frame(&mut group, "baseline (empty loop)", |index| {
        black_box(index);
    });
    bench_frame(&mut group, "profile_scope!", |index| {
        profile_scope!("bench.zone");
        black_box(index);
    });
    bench_frame(&mut group, "profile_scope! with a nested zone", |index| {
        profile_scope!("bench.outer");
        {
            profile_scope!("bench.inner");
            black_box(index);
        }
    });
    bench_frame(&mut group, "profile_count!", |index| {
        profile_count!("bench.counter", u64::from(index));
    });
    group.finish();
}

criterion_group!(benches, profile_zone);
criterion_main!(benches);
