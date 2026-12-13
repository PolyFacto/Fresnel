//! The demo's decals: a scorch mark laid where the player clicks, across the floor, or across the floor and up the
//! wall near one; one laid by the demo at the start, which stays; keys to clear them and to change the quality.

use fresnel_app::Position;
use fresnel_assets::{Handle, PackedSprite};
use fresnel_core::info;
use fresnel_core::math::{UVec2, Vec2};
use fresnel_ecs::{Commands, Entity, Query, Res, ResMut, Resource, World};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode, MouseButton};
use fresnel_platform::WindowState;
use fresnel_render::{Camera, Decal, QualityPreset, RenderQuality};

use crate::scorch;

/// How long a mark the player lays lasts, then fades out, in seconds; how long it takes to appear.
const LIFETIME_SECS: f32 = 30.0;
const FADE_OUT_SECS: f32 = 2.0;
const FADE_IN_SECS: f32 = 0.15;
/// Meters from a wall's face within which a click lays the mark at the wall's foot, aimed at it, 45° down: across
/// the floor and up the wall.
const WALL_REACH_M: f32 = 1.2;
/// How steeply a mark at a wall's foot is aimed at it, in degrees below the horizon.
const WALL_AIM_ELEVATION_DEG: f32 = -45.0;
/// How deep the box of a mark at a wall's foot reaches along its aim, in meters: as far up the wall as across the
/// floor, the image's half height each way.
const WALL_MARK_DEPTH_M: f32 = 2.0;
/// Where the mark the demo lays at the start lies, on the floor between a pillar and a brazier, in its fire's light,
/// and its size against the image's.
const LASTING_MARK: Vec2 = Vec2::new(-2.2, 2.2);
const LASTING_MARK_SCALE: f32 = 1.5;

const LAY: ButtonAction = ButtonAction::new("demo.lay_decal");
const CLEAR: ButtonAction = ButtonAction::new("demo.clear_decals");
const NEXT_PRESET: ButtonAction = ButtonAction::new("demo.next_preset");

/// A wall the marks climb: the line of its face on the floor, and the compass heading into it, where a mark at
/// its foot is aimed.
#[derive(Clone, Copy, Debug)]
pub struct Wall {
    /// The unit direction of the floor into the wall, and how far the face lies along it from the origin: the
    /// face's points `p` have `p · into == offset_m`.
    pub into: Vec2,
    pub offset_m: f32,
    /// The compass heading of `into`, in degrees (0 towards +Y, 90 towards +X).
    pub heading_deg: f32,
}

impl Wall {
    /// How far `point` stands in front of the face, in meters.
    fn distance_m(self, point: Vec2) -> f32 {
        self.offset_m - point.dot(self.into)
    }

    /// The point of the face's foot in front of `point`.
    fn foot(self, point: Vec2) -> Vec2 {
        point + self.into * self.distance_m(point)
    }
}

/// What lays the marks: their image, the walls they climb, how far the floor reaches from its center along X and
/// Y, and how many were laid.
pub struct Marks {
    scorch: Handle<PackedSprite>,
    walls: Vec<Wall>,
    half_side_m: f32,
    laid: u32,
}
impl Resource for Marks {}

/// The marks the player laid, which the clear key removes.
pub struct Laid;
impl fresnel_ecs::Component for Laid {}

/// Binds the keys: the left mouse button lays a mark, X clears them, Q goes to the next quality preset.
pub fn bind(bindings: &mut Bindings) {
    bindings.bind_button(LAY, ButtonInput::Mouse(MouseButton::Left));
    bindings.bind_button(CLEAR, ButtonInput::Key(KeyCode::KeyX));
    bindings.bind_button(NEXT_PRESET, ButtonInput::Key(KeyCode::KeyQ));
}

/// Lays the mark that stays, and keeps what lays the others: `scorch`, climbing `walls`, on a floor reaching
/// `half_side_m` from its center along X and Y.
pub fn insert(
    world: &mut World,
    scorch: Handle<PackedSprite>,
    (walls, half_side_m): (Vec<Wall>, f32),
) {
    world.spawn((
        Position::new(LASTING_MARK.extend(0.0)),
        Decal {
            scale: LASTING_MARK_SCALE,
            ..scorch::mark(scorch, 0)
        },
    ));
    world.insert_resource(Marks {
        scorch,
        walls,
        half_side_m,
        laid: 0,
    });
}

/// Lays a mark under the cursor on a click, on the floor, clears the player's marks on X, goes to the next preset on Q
/// (presentation).
pub fn control(
    actions: Res<Actions>,
    window: Res<WindowState>,
    camera: Res<Camera>,
    (mut marks, mut quality): (ResMut<Marks>, ResMut<RenderQuality>),
    laid: Query<(Entity, &Laid)>,
    mut commands: Commands,
) {
    if actions.just_pressed(NEXT_PRESET) {
        let preset = quality.preset().map_or(QualityPreset::DEFAULT, |preset| {
            let index = QualityPreset::ALL
                .iter()
                .position(|known| *known == preset)
                .expect("every preset is listed");
            QualityPreset::ALL[(index + 1) % QualityPreset::ALL.len()]
        });
        *quality = preset.quality();
        info!(
            "quality: {preset}, decals' relief {}",
            if quality.decal_relief { "on" } else { "off" }
        );
    }
    if actions.just_pressed(CLEAR) {
        for (entity, _) in laid.iter() {
            commands.despawn(entity);
        }
        info!("the marks laid are cleared");
    }
    if !actions.just_pressed(LAY) {
        return;
    }
    let view = camera.view(UVec2::new(window.width(), window.height()));
    let Some(ground) = actions
        .cursor()
        .and_then(|cursor| view.ground_point(cursor))
    else {
        return;
    };
    let decal = Decal {
        fade_in_secs: FADE_IN_SECS,
        lifetime_secs: Some(LIFETIME_SECS),
        fade_out_secs: FADE_OUT_SECS,
        ..scorch::mark(marks.scorch, marks.laid)
    };
    let point = ground.truncate();
    if point.abs().max_element() > marks.half_side_m {
        return;
    }
    let near_wall = marks
        .walls
        .iter()
        .copied()
        .filter(|wall| wall.distance_m(point) < WALL_REACH_M)
        .min_by(|a, b| a.distance_m(point).total_cmp(&b.distance_m(point)));
    let (at, decal) = match near_wall {
        Some(wall) => (
            wall.foot(point),
            Decal {
                depth_m: WALL_MARK_DEPTH_M,
                ..decal.aimed(
                    wall.heading_deg.to_radians(),
                    WALL_AIM_ELEVATION_DEG.to_radians(),
                )
            },
        ),
        None => (point, decal),
    };
    commands.spawn((Position::new(at.extend(0.0)), decal, Laid));
    marks.laid += 1;
    info!(
        "mark {} laid at ({:.1}, {:.1}){}",
        marks.laid,
        at.x,
        at.y,
        if near_wall.is_some() {
            ", up the wall"
        } else {
            ""
        }
    );
}
