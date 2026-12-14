//! Where the overlay puts what it shows: a translucent panel in the window's top-left corner, with a table of
//! the frame's times, a graph of the last frames, the rendering's settings, and lists of zones, passes and
//! counters.
//!
//! Positions are in font pixels ([`Hud`]).

use std::fmt::{self, Write};

use fresnel_core::math::{Vec2, Vec3};
use fresnel_ecs::World;
use fresnel_script::Tags;
use fresnel_volumes::{Volume, VolumeWeights};

use super::history::{FrameHistory, HISTORY_LEN, Stats};
use super::summary::{Entry, Report};
use crate::color::Color;
use crate::hud::{CHAR_ADVANCE, Hud, LINE_HEIGHT};
use crate::output_pass::DebugView;
use crate::quality::RenderQuality;

/// Font pixels from the window's corner to the panel, and from the panel's edges to what it holds.
const MARGIN: f32 = 4.0;
const PADDING: f32 = 4.0;
/// Font pixels between two parts of the panel.
const GAP: f32 = 4.0;
/// Characters of a column of the lists: a name, then its value right-aligned.
const COLUMN_CHARS: usize = 34;
/// Characters of the name in a column; longer names are cut.
const NAME_CHARS: usize = 23;
/// Characters between the two columns of the lists.
const COLUMN_GAP_CHARS: usize = 2;
/// Counters listed at most; the others are counted on a last line.
const MAX_COUNTERS: usize = 18;

/// Volumes listed at most; the others are counted on a last line.
const MAX_VOLUMES: usize = 8;
/// Characters of a volume's shape, after its name.
const SHAPE_CHARS: usize = 11;

/// Averages of counters below this show a decimal.
const SMALL_COUNT: f64 = 100.0;

/// Font pixels across a frame's bar in the graph, and up the graph.
const BAR_WIDTH: f32 = 1.0;
const GRAPH_HEIGHT: f32 = 36.0;
/// The frame time of 60 frames per second, the usual target, marked across the graph, in nanoseconds.
const TARGET_FRAME_NANOS: f64 = 1e9 / 60.0;
/// Times the top of the graph may take, in nanoseconds: the smallest above every time shown. Further steps
/// multiply these by ten.
const GRAPH_STEPS_NANOS: [u64; 3] = [1_000_000, 2_000_000, 5_000_000];
/// The highest top of the graph: a minute. A frame longer than that is cut.
const MAX_GRAPH_TOP_NANOS: u64 = 60_000_000_000;
/// Nanoseconds in a millisecond, the unit times are shown in.
const NANOS_PER_MILLI: f64 = 1e6;

/// Colors, linear.
const BACKGROUND: Color = Color::new(0.0, 0.0, 0.0);
const TEXT: Color = Color::new(0.9, 0.9, 0.9);
const HEADING: Color = Color::new(0.55, 0.55, 0.6);
const CPU_COLOR: Color = Color::new(0.15, 0.75, 0.25);
const GPU_COLOR: Color = Color::new(1.0, 0.45, 0.08);
const GUIDE_COLOR: Color = Color::new(0.35, 0.35, 0.4);

/// Lines of the table of times: its headings, the frame, the CPU and the GPU.
const TABLE_LINES: usize = 4;
/// Lines of the rendering's settings: the quality, the shadows', the volumetric fog's, the reflections' and the view
/// shown.
const SETTINGS_LINES: usize = 5;

/// What the overlay shows of a frame: the frame's `quality`, the `view` it shows (the picture or a debug view), and
/// its `world`, whose volumes' weights it lists.
#[derive(Clone, Copy)]
pub(crate) struct Shown<'a> {
    pub(crate) quality: &'a RenderQuality,
    pub(crate) view: DebugView,
    pub(crate) world: &'a World,
}

/// Draws the overlay into `hud`: the `report`'s text, the `history`'s graph, and what it is `shown` of the frame.
/// `text` is a buffer to format lines in, kept from frame to frame.
pub(crate) fn draw_overlay(
    hud: &mut Hud,
    report: &Report,
    history: &FrameHistory,
    shown: Shown<'_>,
    text: &mut String,
) {
    let Shown {
        quality,
        view,
        world,
    } = shown;
    let weights = world.resource::<VolumeWeights>();
    let column_width = COLUMN_CHARS as f32 * CHAR_ADVANCE;
    let width = 2.0 * column_width + COLUMN_GAP_CHARS as f32 * CHAR_ADVANCE;
    let list_lines = left_column_lines(report).max(right_column_lines(report));
    let height = TABLE_LINES as f32 * LINE_HEIGHT
        + GAP
        + GRAPH_HEIGHT
        + GAP
        + SETTINGS_LINES as f32 * LINE_HEIGHT
        + GAP
        + volume_lines(weights) as f32 * LINE_HEIGHT
        + GAP
        + list_lines as f32 * LINE_HEIGHT;
    let panel = Vec2::splat(MARGIN);
    hud.shade(panel, Vec2::new(width, height) + 2.0 * PADDING, BACKGROUND);

    let mut at = panel + PADDING;
    draw_table(hud, report, text, at);
    at.y += TABLE_LINES as f32 * LINE_HEIGHT + GAP;
    draw_graph(hud, history, text, at);
    at.y += GRAPH_HEIGHT + GAP;
    write_line(hud, text, at, TEXT, format_args!("Quality: {quality}"));
    let line = |index: u8| at + Vec2::new(0.0, f32::from(index) * LINE_HEIGHT);
    match quality.shadows {
        Some(shadows) => write_line(hud, text, line(1), TEXT, format_args!("Shadows: {shadows}")),
        None => write_line(hud, text, line(1), TEXT, format_args!("Shadows: off")),
    };
    match quality.volumetric_fog {
        Some(fog) => write_line(
            hud,
            text,
            line(2),
            TEXT,
            format_args!("Volumetric fog: {fog}"),
        ),
        None => write_line(
            hud,
            text,
            line(2),
            TEXT,
            format_args!("Volumetric fog: off"),
        ),
    };
    match quality.reflections {
        Some(reflections) => write_line(
            hud,
            text,
            line(3),
            TEXT,
            format_args!("Reflections: {reflections}"),
        ),
        None => write_line(hud, text, line(3), TEXT, format_args!("Reflections: off")),
    };
    write_line(
        hud,
        text,
        line(4),
        TEXT,
        format_args!("View: {}", view.name()),
    );
    at.y += SETTINGS_LINES as f32 * LINE_HEIGHT + GAP;
    draw_volumes(hud, text, at, (weights, world));
    at.y += volume_lines(weights) as f32 * LINE_HEIGHT + GAP;
    draw_left_column(hud, report, text, at);
    let right = Vec2::new(
        at.x + column_width + COLUMN_GAP_CHARS as f32 * CHAR_ADVANCE,
        at.y,
    );
    draw_counters(hud, report, text, right);
}

/// Writes `args` in `color` from `at`; returns where the next character would go.
fn write_line(
    hud: &mut Hud,
    text: &mut String,
    at: Vec2,
    color: Color,
    args: fmt::Arguments<'_>,
) -> Vec2 {
    text.clear();
    text.write_fmt(args)
        .expect("formatting into a `String` cannot fail");
    hud.text(at, text, color)
}

/// Milliseconds of `nanos`.
fn millis(nanos: f64) -> f64 {
    nanos / NANOS_PER_MILLI
}

/// The table of the frame's, the CPU's and the GPU's current, average and worst times; the labels of the CPU
/// and the GPU in their colors in the graph.
fn draw_table(hud: &mut Hud, report: &Report, text: &mut String, at: Vec2) {
    let line = |index: usize| at + Vec2::new(0.0, index as f32 * LINE_HEIGHT);
    write_line(
        hud,
        text,
        line(0),
        HEADING,
        format_args!("{:<6}{:>9}{:>9}{:>9}", "ms", "now", "avg", "worst"),
    );
    let rows = [
        ("Frame", TEXT, Some(report.frame)),
        ("CPU", CPU_COLOR, Some(report.cpu)),
        ("GPU", GPU_COLOR, report.gpu),
    ];
    for (index, (label, color, stats)) in rows.into_iter().enumerate() {
        let after_label = write_line(
            hud,
            text,
            line(index + 1),
            color,
            format_args!("{label:<6}"),
        );
        let after = match stats {
            Some(Stats {
                current,
                average,
                worst,
            }) => write_line(
                hud,
                text,
                after_label,
                TEXT,
                format_args!(
                    "{:>9.2}{:>9.2}{:>9.2}",
                    millis(current as f64),
                    millis(average as f64),
                    millis(worst as f64)
                ),
            ),
            None => write_line(
                hud,
                text,
                after_label,
                HEADING,
                format_args!("{:>27}", "unavailable"),
            ),
        };
        if index == 0 {
            write_line(
                hud,
                text,
                after,
                TEXT,
                format_args!("{:>9.0} FPS", report.frames_per_second),
            );
        }
    }
}

/// The smallest of the graph's steps that every time of `history` fits under.
fn graph_top_nanos(history: &FrameHistory) -> u64 {
    let worst = history
        .samples()
        .map(|sample| sample.cpu.max(sample.gpu.unwrap_or_default()))
        .max()
        .unwrap_or_default();
    let mut decade = 1;
    loop {
        for step in GRAPH_STEPS_NANOS {
            let top = step.saturating_mul(decade);
            if top >= worst || top >= MAX_GRAPH_TOP_NANOS {
                return top.min(MAX_GRAPH_TOP_NANOS);
            }
        }
        decade *= 10;
    }
}

/// The graph of the last frames, the newest on the right: a CPU bar per frame, the GPU's time as a mark over it,
/// and the 60 FPS frame time across it when it fits; its top's time on its right.
fn draw_graph(hud: &mut Hud, history: &FrameHistory, text: &mut String, at: Vec2) {
    let width = HISTORY_LEN as f32 * BAR_WIDTH;
    let top_nanos = graph_top_nanos(history) as f64;
    let height_of = |nanos: u64| (nanos as f64 / top_nanos).min(1.0) as f32 * GRAPH_HEIGHT;
    let bottom = at.y + GRAPH_HEIGHT;
    let first_x = at.x + width - history.samples().count() as f32 * BAR_WIDTH;
    for (index, sample) in history.samples().enumerate() {
        let x = first_x + index as f32 * BAR_WIDTH;
        let cpu = height_of(sample.cpu);
        hud.fill(
            Vec2::new(x, bottom - cpu),
            Vec2::new(BAR_WIDTH, cpu),
            CPU_COLOR,
        );
        if let Some(gpu) = sample.gpu {
            // One font pixel high, within the graph.
            let top = (bottom - height_of(gpu)).min(bottom - 1.0);
            hud.fill(Vec2::new(x, top), Vec2::splat(BAR_WIDTH), GPU_COLOR);
        }
    }
    let label = Vec2::new(at.x + width + CHAR_ADVANCE, at.y);
    write_line(
        hud,
        text,
        label,
        HEADING,
        format_args!("{} ms", millis(top_nanos)),
    );
    if TARGET_FRAME_NANOS <= top_nanos {
        let y = bottom - (TARGET_FRAME_NANOS / top_nanos) as f32 * GRAPH_HEIGHT;
        hud.fill(Vec2::new(at.x, y), Vec2::new(width, 1.0), GUIDE_COLOR);
        // Centered on the line, below the top's label.
        let label_y = (y - LINE_HEIGHT / 2.0).max(at.y + LINE_HEIGHT);
        hud.text(Vec2::new(label.x, label_y), "60 FPS", HEADING);
    }
}

/// Lines of the volumes' list: its heading, the volumes listed, and the line counting the others.
fn volume_lines(weights: Option<&VolumeWeights>) -> usize {
    let count = weights.map_or(0, |weights| weights.as_slice().len());
    1 + count.min(MAX_VOLUMES) + usize::from(count > MAX_VOLUMES)
}

/// The volumes weighing something at the reference point, in the order they apply, up to [`MAX_VOLUMES`]: each
/// volume's first tag (or its entity), its shape and its weight; then how many are not listed.
fn draw_volumes(
    hud: &mut Hud,
    text: &mut String,
    mut at: Vec2,
    (weights, world): (Option<&VolumeWeights>, &World),
) {
    let Some(weights) = weights else {
        hud.text(at, "Volumes: none", HEADING);
        return;
    };
    let Vec3 { x, y, z } = weights.point();
    write_line(
        hud,
        text,
        at,
        HEADING,
        format_args!("Volumes at ({x:.1}, {y:.1}, {z:.1}), weight"),
    );
    let listed = &weights.as_slice()[..weights.as_slice().len().min(MAX_VOLUMES)];
    for weighed in listed {
        at.y += LINE_HEIGHT;
        match world
            .get::<Tags>(weighed.entity)
            .and_then(|tags| tags.0.first())
        {
            Some(tag) => write_line(hud, text, at, TEXT, format_args!("{tag:.NAME_CHARS$}")),
            None => write_line(hud, text, at, TEXT, format_args!("{}", weighed.entity)),
        };
        let shape = world
            .get::<Volume>(weighed.entity)
            .map_or("", |volume| volume.shape.name());
        write_line(
            hud,
            text,
            at + Vec2::new(NAME_CHARS as f32 * CHAR_ADVANCE, 0.0),
            TEXT,
            format_args!("{shape:<SHAPE_CHARS$}{:>6.2}", weighed.weight),
        );
    }
    let hidden = weights.as_slice().len() - listed.len();
    if hidden > 0 {
        at.y += LINE_HEIGHT;
        write_line(hud, text, at, HEADING, format_args!("and {hidden} more"));
    }
}

/// Lines of the left column: the CPU zones, the GPU passes, the overlay's cost, with their headings and a line
/// between them.
fn left_column_lines(report: &Report) -> usize {
    let passes = report.gpu_passes.len().max(1);
    1 + report.cpu_zones.len() + 1 + 1 + passes + 1 + 1
}

/// Lines of the right column: the counters, with their heading and the line counting those not listed.
fn right_column_lines(report: &Report) -> usize {
    let hidden = usize::from(report.counters.len() > MAX_COUNTERS);
    1 + report.counters.len().min(MAX_COUNTERS) + hidden
}

/// How a list shows its values.
#[derive(Clone, Copy)]
enum Unit {
    /// Nanoseconds, shown as milliseconds to the microsecond.
    Millis,
    /// Amounts, with a decimal when small and not whole (a tick every few frames), whole otherwise: most
    /// counters are set once per frame.
    Count,
}

impl Unit {
    /// The value shown for `per_frame`, and its decimals.
    fn shown(self, per_frame: f64) -> (f64, usize) {
        match self {
            Self::Millis => (millis(per_frame), 3),
            Self::Count => {
                // Shown to one decimal: 7.996 is shown whole, as 8.
                let tenths = (per_frame * 10.0).round();
                let has_decimal = per_frame < SMALL_COUNT && tenths % 10.0 != 0.0;
                (per_frame, usize::from(has_decimal))
            }
        }
    }
}

/// Writes the heading `title`, then `entries` in `unit`: a name and its value per line, from `at`; returns the
/// start of the next line.
fn draw_list(
    hud: &mut Hud,
    text: &mut String,
    mut at: Vec2,
    title: &str,
    entries: &[Entry],
    unit: Unit,
) -> Vec2 {
    const VALUE_CHARS: usize = COLUMN_CHARS - NAME_CHARS;
    hud.text(at, title, HEADING);
    for entry in entries {
        at.y += LINE_HEIGHT;
        let (value, decimals) = unit.shown(entry.per_frame);
        write_line(
            hud,
            text,
            at,
            TEXT,
            format_args!(
                "{:<NAME_CHARS$.NAME_CHARS$}{value:>VALUE_CHARS$.decimals$}",
                entry.name
            ),
        );
    }
    at + Vec2::new(0.0, LINE_HEIGHT)
}

/// The costliest CPU zones, the GPU passes and the overlay's own cost.
fn draw_left_column(hud: &mut Hud, report: &Report, text: &mut String, at: Vec2) {
    let at = draw_list(
        hud,
        text,
        at,
        "CPU zones, ms per frame",
        &report.cpu_zones,
        Unit::Millis,
    );
    let at = at + Vec2::new(0.0, LINE_HEIGHT);
    let at = if report.gpu_passes.is_empty() {
        hud.text(at, "GPU passes: no timings", HEADING);
        at + Vec2::new(0.0, 2.0 * LINE_HEIGHT)
    } else {
        let at = draw_list(
            hud,
            text,
            at,
            "GPU passes, ms per frame",
            &report.gpu_passes,
            Unit::Millis,
        );
        at + Vec2::new(0.0, LINE_HEIGHT)
    };
    let after = write_line(
        hud,
        text,
        at,
        HEADING,
        format_args!("Overlay: CPU {:.3}", millis(report.overlay_cpu)),
    );
    match report.overlay_gpu {
        Some(gpu) => write_line(
            hud,
            text,
            after,
            HEADING,
            format_args!(", GPU {:.3} ms", millis(gpu)),
        ),
        None => hud.text(after, " ms", HEADING),
    };
}

/// Every counter, averaged per frame, up to [`MAX_COUNTERS`]; then how many are not listed.
fn draw_counters(hud: &mut Hud, report: &Report, text: &mut String, at: Vec2) {
    let listed = &report.counters[..report.counters.len().min(MAX_COUNTERS)];
    let at = draw_list(hud, text, at, "Counters, per frame", listed, Unit::Count);
    let hidden = report.counters.len() - listed.len();
    if hidden > 0 {
        write_line(hud, text, at, HEADING, format_args!("and {hidden} more"));
    }
}

#[cfg(test)]
mod tests {
    use fresnel_volumes::VolumeShape;

    use super::*;
    use crate::profiling_overlay::history::FrameSample;

    fn history_of(cpu_nanos: &[u64]) -> FrameHistory {
        let mut history = FrameHistory::new();
        for &cpu in cpu_nanos {
            history.push(FrameSample {
                frame: cpu,
                cpu,
                gpu: Some(cpu / 2),
            });
        }
        history
    }

    #[test]
    fn the_graph_fits_the_worst_time_in_round_steps() {
        assert_eq!(graph_top_nanos(&history_of(&[])), 1_000_000);
        assert_eq!(graph_top_nanos(&history_of(&[300_000, 900_000])), 1_000_000);
        assert_eq!(graph_top_nanos(&history_of(&[1_200_000])), 2_000_000);
        assert_eq!(graph_top_nanos(&history_of(&[16_700_000])), 20_000_000);
        assert_eq!(graph_top_nanos(&history_of(&[34_000_000])), 50_000_000);
        assert_eq!(
            graph_top_nanos(&history_of(&[u64::MAX])),
            MAX_GRAPH_TOP_NANOS
        );
    }

    #[test]
    fn counts_show_a_decimal_only_when_small_and_not_whole() {
        assert_eq!(Unit::Count.shown(0.25), (0.25, 1));
        assert_eq!(Unit::Count.shown(17.0), (17.0, 0));
        assert_eq!(Unit::Count.shown(7.996), (7.996, 0));
        assert_eq!(Unit::Count.shown(31_450.5), (31_450.5, 0));
        assert_eq!(Unit::Millis.shown(1_500_000.0), (1.5, 3));
    }

    #[test]
    fn the_panel_holds_the_longer_column() {
        let entry = Entry {
            name: "x",
            per_frame: 1.0,
        };
        let report = Report {
            counters: vec![entry; MAX_COUNTERS + 5],
            ..Report::default()
        };
        // The heading, the counters listed, and the line counting the others.
        assert_eq!(right_column_lines(&report), MAX_COUNTERS + 2);
        assert_eq!(volume_lines(None), 1, "the heading alone");
        assert!(right_column_lines(&report) > left_column_lines(&report));
    }

    #[test]
    fn the_overlay_draws_its_panel_first() {
        let report = Report {
            cpu_zones: vec![Entry {
                name: "app.frame",
                per_frame: 1e6,
            }],
            ..Report::default()
        };
        let (mut hud, mut text) = (Hud::default(), String::new());
        hud.begin(2);
        let mut world = World::new();
        let volume = Volume::new(VolumeShape::Everywhere);
        let global = world.spawn((volume, Tags(vec!["look".to_owned()])));
        let mut weights = VolumeWeights::new();
        weights.weigh(Vec3::ZERO, [(global, &volume, None)]);
        world.insert_resource(weights);
        draw_overlay(
            &mut hud,
            &report,
            &history_of(&[2_000_000; 10]),
            Shown {
                quality: &RenderQuality::default(),
                view: DebugView::default(),
                world: &world,
            },
            &mut text,
        );
        let panel = hud.instances()[0];
        assert_eq!(
            panel.size.x,
            2.0 * (2.0 * COLUMN_CHARS as f32 * CHAR_ADVANCE
                + COLUMN_GAP_CHARS as f32 * CHAR_ADVANCE
                + 2.0 * PADDING)
        );
        // Every other quad lies within the panel.
        let (left, bottom) = (panel.position.x, panel.position.y);
        let (right, top) = (left + panel.size.x, bottom - panel.size.y);
        for quad in &hud.instances()[1..] {
            assert!(
                quad.position.x >= left && quad.position.x + quad.size.x <= right,
                "{quad:?}"
            );
            assert!(
                quad.position.y <= bottom && quad.position.y - quad.size.y >= top,
                "{quad:?}"
            );
        }
    }
}
