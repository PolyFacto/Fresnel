//! Cost of calling scripts at each tick of the simulation.
//!
//! ```text
//! cargo bench -p fresnel_script --bench script_call
//! ```
//!
//! Each benchmark runs one tick of an app (`App::run_ticks(1)`), on one worker, its scripts loaded beforehand:
//!
//! - `script_call/no_script`: scripting added, its only script without functions: the baseline, the app's tick
//!   and the scripts system with nothing to call.
//! - `script_call/empty_tick/<count>`: `count` scripts whose `tick` does nothing: the cost of a call into a script,
//!   times `count`, over the baseline.
//! - `script_call/loop_tick/<iterations>`: one script whose `tick` adds up `iterations` numbers in a loop: what
//!   Luau code itself costs, the watchdog adding nothing to its loops.
//! - `script_call/position_each/<count>`: one script moving `count` entities, `Position[entity] += step` for each:
//!   the cost of reading and writing a component, times `count`.
//! - `script_call/position_many/<count>`: the same move with `Position.get_many` and `Position.set_many`: what
//!   batching saves (ADR 0060).

use std::fs;
use std::hint::black_box;
use std::num::NonZeroUsize;
use std::path::PathBuf;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use fresnel_app::{App, AppSettings, Position};
use fresnel_assets::{VirtualFileSystem, VirtualPath};
use fresnel_core::math::Vec3;
use fresnel_jobs::JobSystem;
use fresnel_script::{ScriptStatus, Scripts, Simulation, Tags, add_script};

/// Seed of the benchmarks' apps.
const SEED: u64 = 7;
/// Script counts of `empty_tick`.
const SCRIPT_COUNTS: [usize; 3] = [1, 10, 100];
/// Loop lengths of `loop_tick`.
const LOOP_ITERATIONS: [u32; 2] = [100, 10_000];
/// A script without functions.
const NO_FUNCTIONS: &str = "return {}";
/// A script whose `tick` does nothing.
const EMPTY_TICK: &str = "return { tick = function(state) end }";

/// Entity counts of `position_each` and `position_many`.
const ENTITY_COUNTS: [usize; 2] = [10, 1_000];
/// The tag of the entities the `position_*` scripts move.
const MOVED: &str = "moved";
/// A script moving every entity tagged `moved` one by one.
const POSITION_EACH: &str = r#"return {
    start = function(state) state.moved = world.tagged("moved") end,
    tick = function(state)
        for _, entity in state.moved do
            Position[entity] += vector.create(0.01, 0, 0)
        end
    end,
}"#;
/// A script moving every entity tagged `moved` in one batch.
const POSITION_MANY: &str = r#"return {
    start = function(state) state.moved = world.tagged("moved") end,
    tick = function(state)
        local points = Position.get_many(state.moved)
        for index, point in points do
            points[index] = point + vector.create(0.01, 0, 0)
        end
        Position.set_many(state.moved, points)
    end,
}"#;

/// A script whose `tick` adds up `iterations` numbers.
fn loop_tick(iterations: u32) -> String {
    format!(
        "return {{ tick = function(state)\n    local sum = 0\n    for i = 1, {iterations} do sum += i end\n    state.sum = sum\nend }}"
    )
}

/// An app running `count` copies of `source`, written to the benchmark's own directory, once they are all loaded,
/// with `entities` entities tagged `moved`.
fn app_running(name: &str, source: &str, count: usize, entities: usize, jobs: &JobSystem) -> App {
    let root = std::env::temp_dir().join("fresnel_script_bench").join(name);
    let paths: Vec<VirtualPath> = (0..count)
        .map(|index| {
            let file = format!("script_{index}.luau");
            let physical: PathBuf = root.join(&file);
            fs::create_dir_all(&root).expect("the benchmark's directory can be created");
            fs::write(physical, source).expect("the benchmark's scripts can be written");
            VirtualPath::new(file).expect("the scripts' paths are valid")
        })
        .collect();
    let mut files = VirtualFileSystem::new();
    files
        .mount_directory("bench", &root)
        .expect("the benchmark's scripts can be mounted");
    let mut app = App::new(AppSettings::new(SEED));
    app.world_mut().insert_resource(files);
    for _ in 0..entities {
        app.world_mut()
            .spawn((Position::new(Vec3::ZERO), Tags(vec![MOVED.to_owned()])));
    }
    for path in &paths {
        add_script(&mut app, path).expect("scripting can be set up");
    }
    let is_running = |app: &App| {
        let scripts: &Scripts<Simulation> = app.world().resource().expect("scripting was added");
        paths
            .iter()
            .all(|path| scripts.status(path) == Some(ScriptStatus::Running))
    };
    while !is_running(&app) {
        app.run_ticks(1, jobs).expect("the app holds its resources");
    }
    app
}

fn bench_tick(c: &mut Criterion) {
    let jobs = JobSystem::with_worker_count(NonZeroUsize::MIN).expect("the OS creates a worker");
    let mut group = c.benchmark_group("script_call");
    let tick = |app: &mut App| app.run_ticks(black_box(1), &jobs).expect("a tick runs");

    let mut app = app_running("no_script", NO_FUNCTIONS, 1, 0, &jobs);
    group.bench_function("no_script", |b| b.iter(|| tick(&mut app)));
    for count in SCRIPT_COUNTS {
        let mut app = app_running(&format!("empty_{count}"), EMPTY_TICK, count, 0, &jobs);
        group.bench_function(BenchmarkId::new("empty_tick", count), |b| {
            b.iter(|| tick(&mut app));
        });
    }
    for iterations in LOOP_ITERATIONS {
        let mut app = app_running(
            &format!("loop_{iterations}"),
            &loop_tick(iterations),
            1,
            0,
            &jobs,
        );
        group.bench_function(BenchmarkId::new("loop_tick", iterations), |b| {
            b.iter(|| tick(&mut app));
        });
    }
    for (name, source) in [
        ("position_each", POSITION_EACH),
        ("position_many", POSITION_MANY),
    ] {
        for count in ENTITY_COUNTS {
            let mut app = app_running(&format!("{name}_{count}"), source, 1, count, &jobs);
            group.bench_function(BenchmarkId::new(name, count), |b| {
                b.iter(|| tick(&mut app));
            });
        }
    }
    group.finish();
}

criterion_group!(benches, bench_tick);
criterion_main!(benches);
