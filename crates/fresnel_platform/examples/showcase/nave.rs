//! The set: a long, dark nave built from the test scene's props. Two rows of stone pillars, braziers whose fires
//! flicker between them, barrels along the walls and polished metal balls on their pedestals, lit only by the fires,
//! a faint moon and what the player fires. U opens the roof to a bright moon: as a sun would outdoors, it then
//! outshines the fires and takes one of the shadows' channels from them, where the faint moon of the closed nave, as
//! a cave's, leaves them all to the fires (docs/architecture/rendering.md#shadows).

use std::f32::consts::TAU;

use fresnel_app::{FrameTime, Position};
use fresnel_assets::{Handle, PackedSprite};
use fresnel_core::info;
use fresnel_core::math::{Vec2, Vec3};
use fresnel_ecs::{Component, Query, Res, ResMut, Resource, World};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_render::{
    AmbientLight, AnimatedSprite, AreaLight, Color, Decal, DecalLayers, DirectionalLight, Fog,
    PointLight, PostProcess, SpotLight,
};
use fresnel_volumes::{Volume, VolumeShape};

use crate::props::{BRAZIER_LIGHT, BRAZIER_LIGHT_HEIGHT_M, Prop, Props, TILE_M, tile_center};
use crate::scorch;

/// Tiles across the nave (along X) and along it (along Y).
const COLUMNS: i32 = 7;
const ROWS: i32 = 16;
/// The corner of the floor at -X -Y: the nave is centered on X = 0, the player enters it near Y = 0.
const CORNER: Vec2 = Vec2::new(-(COLUMNS as f32) * TILE_M / 2.0, -2.0 * TILE_M);

/// Where the props stand: the tile (column and row from the floor's corner), and the heading they face, in degrees
/// (0 faces +Y, 90 faces +X). Two rows of pillars every three tiles, braziers zigzagging between them, barrels along
/// the walls, metal balls in the aisles and at the far end.
const LAYOUT: [(Prop, (i32, i32), f32); 25] = [
    (Prop::Pillar, (1, 1), 0.0),
    (Prop::Pillar, (5, 1), 0.0),
    (Prop::Pillar, (1, 4), 0.0),
    (Prop::Pillar, (5, 4), 0.0),
    (Prop::Pillar, (1, 7), 0.0),
    (Prop::Pillar, (5, 7), 0.0),
    (Prop::Pillar, (1, 10), 0.0),
    (Prop::Pillar, (5, 10), 0.0),
    (Prop::Pillar, (1, 13), 0.0),
    (Prop::Pillar, (5, 13), 0.0),
    (Prop::Brazier, (2, 3), 0.0),
    (Prop::Brazier, (4, 6), 60.0),
    (Prop::Brazier, (2, 9), 120.0),
    (Prop::Brazier, (4, 12), 30.0),
    (Prop::Ball, (0, 5), 0.0),
    (Prop::Ball, (6, 9), 0.0),
    (Prop::Ball, (3, 15), 0.0),
    (Prop::Barrel, (0, 2), 0.0),
    (Prop::Barrel, (0, 3), 40.0),
    (Prop::Barrel, (6, 2), 100.0),
    (Prop::Barrel, (6, 5), 200.0),
    (Prop::Barrel, (6, 6), 300.0),
    (Prop::Barrel, (0, 11), 150.0),
    (Prop::Barrel, (6, 14), 250.0),
    (Prop::Barrel, (0, 14), 80.0),
];

/// Meters from a pillar's axis within which nothing passes: half its plinth's width.
pub const PILLAR_RADIUS_M: f32 = 0.45;
/// Meters from the walls' foot the walker and the orbs keep: half a tile, the barrels' row.
const WALL_MARGIN_M: f32 = 0.3;

/// Background: almost black, linear. The nave stands in the dark.
pub const BACKGROUND: Color = Color::new(0.004, 0.004, 0.007);
/// A faint moon, high, cold: enough to see the shapes in the dark between the fires, too faint to take a shadows'
/// channel from them.
const MOON: DirectionalLight = DirectionalLight {
    color: Color::new(0.55, 0.65, 1.0),
    illuminance_lux: 0.4,
    heading: 1.2,
    elevation: 0.9,
};
/// The moon through the open roof: a quarter of what the fires give the floor under them, more than twice what the
/// fires a few meters away give where the camera looks: it takes a shadows' channel from them.
const OPEN_MOON: DirectionalLight = DirectionalLight {
    illuminance_lux: 8.0,
    ..MOON
};
const SWITCH_MOON: ButtonAction = ButtonAction::new("demo.switch_moon");
/// A dark night sky through the windows, and the stone floor's reflection of it.
const NIGHT: AmbientLight = AmbientLight {
    sky: Color::new(0.3, 0.4, 0.7),
    ground: Color::new(0.2, 0.2, 0.2),
    illuminance_lux: 0.4,
};
/// The exposure of the nave, at ISO 100: set for the fires, the dark between them stays dark.
const EV100: f32 = 1.0;

/// The fires' flicker: how far their brightness strays from the brazier's, at most, as a fraction of it, and the
/// waves it is made of: frequency (Hz) and share of the stray. Frequencies without a common period: it never
/// repeats visibly.
const FLICKER_DEPTH: f32 = 0.25;
const FLICKER_WAVES: [(f32, f32); 3] = [(1.3, 0.5), (3.7, 0.3), (8.9, 0.2)];

/// The floor's walkable area and the pillars' axes: what the walker and the orbs run into.
pub struct Nave {
    /// The floor's corners at -X -Y and +X +Y, brought in by the walls' margin.
    pub low: Vec2,
    pub high: Vec2,
    /// Where each pillar stands.
    pub pillars: Vec<Vec2>,
}
impl Resource for Nave {}

impl Nave {
    /// Whether `point` is inside the floor's walkable area.
    pub fn contains(&self, point: Vec2) -> bool {
        point.cmpge(self.low).all() && point.cmple(self.high).all()
    }

    /// The pillar whose axis is within `radius_m` + [`PILLAR_RADIUS_M`] of `point`, if any.
    pub fn pillar_near(&self, point: Vec2, radius_m: f32) -> Option<Vec2> {
        let reach = PILLAR_RADIUS_M + radius_m;
        self.pillars
            .iter()
            .copied()
            .find(|pillar| pillar.distance_squared(point) < reach * reach)
    }
}

/// A fire that flickers: its light, or the brazier's glowing flames. Fires of one brazier share their `phase`, in
/// seconds of the flicker's clock.
pub struct Flicker {
    phase_secs: f32,
}
impl Component for Flicker {}

/// The flicker's clock: seconds of frames since the start.
#[derive(Default)]
pub struct FlickerClock(f32);
impl Resource for FlickerClock {}

/// How bright a fire is at `secs` of its flicker, as a fraction of its steady brightness.
fn flicker(secs: f32) -> f32 {
    let wave: f32 = FLICKER_WAVES
        .iter()
        .map(|&(hertz, share)| share * (TAU * hertz * secs).sin())
        .sum();
    1.0 + FLICKER_DEPTH * wave
}

/// Spawns the floor, the props, a fire's flickering light over each brazier, the moon and the night sky; sets the
/// exposure; inserts the [`Nave`] and the flicker's clock. Logs what it spawned.
pub fn spawn(world: &mut World, props: &Props) {
    for column in 0..COLUMNS {
        for row in 0..ROWS {
            let center = tile_center(CORNER, (column, row));
            world.spawn((
                Position::new(center.extend(0.0)),
                props.still(Prop::Ground, 0.0),
            ));
        }
    }
    let mut pillars = Vec::new();
    for (index, (prop, tile, heading_deg)) in LAYOUT.into_iter().enumerate() {
        let foot = tile_center(CORNER, tile);
        let sprite = props.still(prop, heading_deg);
        match prop {
            Prop::Pillar => pillars.push(foot),
            Prop::Brazier => {
                // Each brazier at its own place in the flicker, so that they never pulse together.
                let phase_secs = index as f32 * TAU;
                let fire = foot.extend(BRAZIER_LIGHT_HEIGHT_M);
                world.spawn((Position::new(fire), BRAZIER_LIGHT, Flicker { phase_secs }));
                world.spawn((
                    Position::new(foot.extend(0.0)),
                    sprite,
                    Flicker { phase_secs },
                ));
                continue;
            }
            _ => {}
        }
        world.spawn((Position::new(foot.extend(0.0)), sprite));
    }
    world.spawn((MOON, NIGHT));
    world.spawn((
        Volume::new(VolumeShape::Everywhere),
        PostProcess::with_exposure(EV100),
    ));
    let margin = Vec2::splat(WALL_MARGIN_M);
    let far = CORNER + Vec2::new(COLUMNS as f32, ROWS as f32) * TILE_M;
    world.insert_resource(Nave {
        low: CORNER + margin,
        high: far - margin,
        pillars,
    });
    world.insert_resource(FlickerClock::default());
    info!(
        "the nave: {} ground tiles and {} props, lit by the braziers and a faint moon",
        COLUMNS * ROWS,
        LAYOUT.len()
    );
}

/// Binds U, which opens or closes the roof, by its place on the keyboard: the same letter on QWERTY and AZERTY
/// keyboards.
pub fn bind(bindings: &mut Bindings) {
    bindings.bind_button(SWITCH_MOON, ButtonInput::Key(KeyCode::KeyU));
}

/// Opens the roof to the bright moon, or closes it to the faint one, as U is pressed (presentation).
pub fn switch_moon(actions: Res<Actions>, mut moons: Query<&mut DirectionalLight>) {
    if !actions.just_pressed(SWITCH_MOON) {
        return;
    }
    for moon in moons.iter_mut() {
        let is_opening = *moon == MOON;
        *moon = if is_opening { OPEN_MOON } else { MOON };
        info!(
            "the roof: {}",
            if is_opening {
                "open, a bright moon"
            } else {
                "closed, a faint moon"
            }
        );
    }
}

/// Scorch marks laid over the floor, for the decals' measurement: a grid of them, across the nave and along it,
/// each a meter and three quarters from the next across and a meter along, overlapping.
const SCORCH_COLUMNS: u32 = 8;
const SCORCH_ROWS: u32 = 32;

/// Covers the floor with scorch marks of `sprite`, as many as the default decal limit: what the decals' measurement
/// lays (`--decals`).
pub fn scorch(world: &mut World, sprite: Handle<PackedSprite>) {
    let floor = Vec2::new(COLUMNS as f32, ROWS as f32) * TILE_M;
    let step = floor / Vec2::new(SCORCH_COLUMNS as f32, SCORCH_ROWS as f32);
    for column in 0..SCORCH_COLUMNS {
        for row in 0..SCORCH_ROWS {
            let at = CORNER + (Vec2::new(column as f32, row as f32) + 0.5) * step;
            let index = column * SCORCH_ROWS + row;
            world.spawn((Position::new(at.extend(0.0)), scorch::mark(sprite, index)));
        }
    }
    info!(
        "the nave's floor: {} scorch marks",
        SCORCH_COLUMNS * SCORCH_ROWS
    );
}

/// The test scene's puddle (docs/asset-pipeline.md#the-test-scene), a decal's image, in the content.
pub const PUDDLE: &str = "sprites/puddle/sprite.ron";
/// Puddles laid over the floor, for the reflections' measurement: a grid of them, across the nave and along it, each
/// this many times the puddle's size, wide enough to run into the next ones: nearly the whole floor is wet.
const PUDDLE_COLUMNS: u32 = 6;
const PUDDLE_ROWS: u32 = 10;
const PUDDLE_SCALE: f32 = 2.4;
/// How much of its dark color a puddle lays over the floor's: wet stone darkens, and still shows.
const PUDDLE_COLOR_SHARE: f32 = 0.4;

/// Covers the floor with puddles of `sprite`: nearly all of it then reflects what stands on it, the most the
/// screen-space reflections can be asked (`--wet`).
pub fn wet(world: &mut World, sprite: Handle<PackedSprite>) {
    let floor = Vec2::new(COLUMNS as f32, ROWS as f32) * TILE_M;
    let step = floor / Vec2::new(PUDDLE_COLUMNS as f32, PUDDLE_ROWS as f32);
    for column in 0..PUDDLE_COLUMNS {
        for row in 0..PUDDLE_ROWS {
            let at = CORNER + (Vec2::new(column as f32, row as f32) + 0.5) * step;
            let puddle = Decal {
                scale: PUDDLE_SCALE,
                layers: DecalLayers {
                    albedo: PUDDLE_COLOR_SHARE,
                    ..DecalLayers::ALL
                },
                ..Decal::new(sprite)
            };
            world.spawn((Position::new(at.extend(0.0)), puddle));
        }
    }
    info!("the nave's floor: {} puddles", PUDDLE_COLUMNS * PUDDLE_ROWS);
}

/// The mist of the nave (`--fog`): lying on the floor, thick at it, nearly gone half a meter up, a little blue, as a
/// cold stone hall's; its surface rising and sinking by up to 15 cm, its density from clear patches to nearly twice
/// as thick, in swirls of 1.5 m. The fires light it below them, the moon's light falls on it between the pillars.
const MIST: Fog = Fog {
    density: Some(1.5),
    height_m: Some(0.0),
    falloff_m: Some(0.2),
    color: Some(Color::new(0.85, 0.9, 1.0)),
    height_variation_m: Some(0.15),
    density_variation: Some(0.9),
    swirl_size_m: Some(1.5),
};

/// Lays mist on the nave's floor: one fog volume everywhere (`--fog`).
pub fn lay_mist(world: &mut World) {
    world.spawn((Volume::new(VolumeShape::Everywhere), MIST));
    info!("the nave: mist on the floor");
}

/// A lamp hanging over each metal ball (`--lights`): this high above the floor, a warm cone of 40° blended over a
/// third, casting shadows.
const LAMP_HEIGHT_M: f32 = 3.5;
const LAMP: SpotLight = SpotLight::new(Color::new(1.0, 0.85, 0.65), 6000.0, 6.0)
    .with_cone(40_f32.to_radians(), 0.3)
    .with_shadows();
/// Panels of cold light high on the side walls (`--lights`), tilted down into the nave, casting shadows: the rows
/// they stand at, this high, and how far down they tilt.
const PANEL_ROWS: [i32; 4] = [3, 6, 9, 12];
const PANEL_HEIGHT_M: f32 = 2.5;
const PANEL_TILT_DEG: f32 = -35.0;
const PANEL: AreaLight =
    AreaLight::new(Color::new(0.7, 0.85, 1.0), 600.0, 6.0, 1.2, 0.6).with_shadows();

/// Hangs a lamp over each metal ball and sets panels of light on the side walls (`--lights`): the spot and area
/// lights' measurement (docs/performance.md).
pub fn light_up(world: &mut World) {
    let balls: Vec<Vec2> = LAYOUT
        .into_iter()
        .filter(|(prop, _, _)| *prop == Prop::Ball)
        .map(|(_, tile, _)| tile_center(CORNER, tile))
        .collect();
    for ball in &balls {
        world.spawn((Position::new(ball.extend(LAMP_HEIGHT_M)), LAMP));
    }
    let width = COLUMNS as f32 * TILE_M;
    // Along each side wall, facing across the nave: its X, and the heading into the nave.
    let walls = [(CORNER.x, 90_f32), (CORNER.x + width, 270.0)];
    for (index, row) in PANEL_ROWS.into_iter().enumerate() {
        let (x, heading_deg) = walls[index % walls.len()];
        let y = tile_center(CORNER, (0, row)).y;
        let panel = PANEL.aimed(heading_deg.to_radians(), PANEL_TILT_DEG.to_radians());
        world.spawn((Position::new(Vec3::new(x, y, PANEL_HEIGHT_M)), panel));
    }
    info!(
        "the nave: {} lamps over the metal balls, {} panels of light on the walls",
        balls.len(),
        PANEL_ROWS.len()
    );
}

/// A cold place in the middle of the nave (`--graded`): a sphere of 2 m with a margin of 3 m, colder, paler, darker
/// at its edges and grainy, over the global volume's exposure: the post-processing's measurement.
const COLD_PLACE_RADIUS_M: f32 = 2.0;
const COLD_PLACE_MARGIN_M: f32 = 3.0;
const COLD_PLACE_ROW: i32 = 8;

/// The cold place's look: every effect of the grading on.
fn cold_place() -> PostProcess {
    PostProcess {
        temperature_k: Some(4500.0),
        tint: Some(0.0),
        lift_base: Some(0.02),
        gamma_base: Some(1.1),
        gain_base: Some(0.9),
        saturation: Some(0.8),
        vignette: Some(0.3),
        film_grain: Some(0.05),
        ..PostProcess::default()
    }
}

/// Grades a place of the nave (`--graded`).
pub fn grade(world: &mut World) {
    let center = tile_center(CORNER, (COLUMNS / 2, COLD_PLACE_ROW)).extend(0.0);
    let volume = Volume {
        margin_m: COLD_PLACE_MARGIN_M,
        priority: 1,
        ..Volume::new(VolumeShape::Sphere {
            radius_m: COLD_PLACE_RADIUS_M,
        })
    };
    world.spawn((Position::new(center), volume, cold_place()));
    info!("the nave: a cold place in its middle");
}

/// Where the walker enters: the middle of the nave's first row.
pub fn entrance() -> Vec3 {
    tile_center(CORNER, (COLUMNS / 2, 0)).extend(0.0)
}

/// Makes the fires flicker, their light and their flames together (presentation).
pub fn flicker_fires(
    time: Res<FrameTime>,
    mut clock: ResMut<FlickerClock>,
    mut lights: Query<(&Flicker, &mut PointLight)>,
    mut flames: Query<(&Flicker, &mut AnimatedSprite)>,
) {
    clock.0 += time.frame_secs();
    for (fire, light) in lights.iter_mut() {
        light.intensity_lm = BRAZIER_LIGHT.intensity_lm * flicker(clock.0 + fire.phase_secs);
    }
    for (fire, sprite) in flames.iter_mut() {
        sprite.emission_nits =
            AnimatedSprite::DEFAULT_EMISSION_NITS * flicker(clock.0 + fire.phase_secs);
    }
}
