//! Cost of a log call that is filtered out, the case every call site pays.
//!
//! Run with `cargo bench -p fresnel_core --bench filtered_log`.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use fresnel_core::log::{Filter, LevelFilter, LogConfig};

/// Value formatted by the measured calls, hidden from the optimizer so the arguments are not constant-folded.
const LOGGED_VALUE: u32 = 42;

fn filtered_log(criterion: &mut Criterion) {
    fresnel_core::log::init(LogConfig {
        filter: Filter::new(LevelFilter::Warn),
        ..LogConfig::default()
    })
    .expect("a logger without file output cannot fail to initialize");

    let mut group = criterion.benchmark_group("filtered_log");
    group.bench_function("baseline (empty iteration)", |bencher| {
        bencher.iter(|| {
            black_box(LOGGED_VALUE);
        });
    });
    group.bench_function("info! filtered out at runtime", |bencher| {
        bencher.iter(|| fresnel_core::info!("value {}", black_box(LOGGED_VALUE)));
    });
    group.bench_function("debug! (compiled out of release builds)", |bencher| {
        bencher.iter(|| fresnel_core::debug!("value {}", black_box(LOGGED_VALUE)));
    });
    group.finish();
}

criterion_group!(benches, filtered_log);
criterion_main!(benches);
