//! What the window shows of the horde: a sprite per enemy, the hero, a pillar at each corner of the arena, the
//! arena's border, the hero's aura, and the camera framing them.

use std::f32::consts::TAU;
use std::ops::Range;

use fresnel_app::{FrameTime, Position};
use fresnel_assets::{Assets, Handle, VirtualFileSystem};
use fresnel_core::math::{Vec2, Vec3};
use fresnel_ecs::{
    Commands, Component, Entity, Query, Res, ResMut, Resource, With, Without, World,
};
use fresnel_render::{Camera, Color, DebugLines, Sprite, Texture};

use crate::art;
use crate::horde::{AURA_RADIUS_M, Arena, Hero};

/// Background, arena border and the hero's aura, linear.
pub const BACKGROUND: Color = Color::new(0.02, 0.025, 0.02);
const BORDER: Color = Color::new(0.3, 0.3, 0.25);
const AURA: Color = Color::new(1.0, 0.8, 0.1);

/// The stone pillar standing at each corner of the arena.
const PILLAR: &str = "sprites/pillar.png";

/// The hero's creature in the atlas (green), and the enemies' (the others).
const HERO_KIND: usize = 0;
const ENEMY_KINDS: Range<usize> = 1..art::CREATURE_KINDS;
/// Width and height of an enemy, in meters: the distance enemies keep from each other, so that a packed crowd
/// looks packed.
const ENEMY_SIZE_M: Vec2 = Vec2::splat(1.0);
/// Width and height of the hero, in meters.
const HERO_SIZE_M: Vec2 = Vec2::splat(2.5);
/// Width and height of a pillar, in meters.
const PILLAR_SIZE_M: Vec2 = Vec2::new(2.0, 6.0);
/// Segments of the aura's circle.
const AURA_SEGMENTS: usize = 64;
/// The camera's zoom over the whole arena, in meters of view per meter of the arena's side. Under the default
/// 2:1 dimetric angle, the arena is a diamond 1.41 sides wide and 0.71 side high on the screen: a 16:9 view
/// shows its width from 0.8 side of height; the rest is a margin.
const VIEW_HEIGHT_PER_ARENA_SIDE: f32 = 0.85;
/// The camera's zoom close behind the hero, in meters of view.
const HERO_VIEW_HEIGHT_M: f32 = 24.0;

/// The textures of the creatures and of the pillars.
pub struct Art {
    creatures: Handle<Texture>,
    pillar: Handle<Texture>,
}
impl Resource for Art {}

impl Art {
    /// Starts loading the demo's textures from `content` into `textures`.
    pub fn load(
        textures: &mut Assets<Texture>,
        content: &VirtualFileSystem,
    ) -> Result<Self, fresnel_assets::Error> {
        Ok(Self {
            creatures: art::load(textures, content, art::CREATURES)?,
            pillar: art::load(textures, content, PILLAR)?,
        })
    }

    /// The creature `kind` of the atlas, `size` meters wide and high.
    fn creature(&self, kind: usize, size: Vec2) -> Sprite {
        Sprite {
            region: art::creature_region(kind),
            ..Sprite::new(self.creatures, size)
        }
    }
}

/// What the camera shows: the whole arena, or the hero, close.
#[derive(Clone, Copy, Default)]
pub enum View {
    #[default]
    Arena,
    Hero,
}
impl Resource for View {}

impl View {
    /// The other view.
    pub fn switched(self) -> Self {
        match self {
            Self::Arena => Self::Hero,
            Self::Hero => Self::Arena,
        }
    }
}

/// Marks the entity drawing the hero, which the simulation keeps in a resource.
pub struct HeroSprite;
impl Component for HeroSprite {}

/// A pillar standing at the arena's corner of this index, in the order of [`Arena`]'s corners.
pub struct Pillar(usize);
impl Component for Pillar {}

/// Corners of the arena, a square.
const CORNERS: usize = 4;

/// The corners of `arena`, going around it.
fn corners(arena: Arena) -> [Vec3; CORNERS] {
    let side_m = arena.side_m;
    [(0.0, 0.0), (side_m, 0.0), (side_m, side_m), (0.0, side_m)]
        .map(|(x_m, y_m)| Vec3::new(x_m, y_m, 0.0))
}

/// Spawns the entities drawing the hero and the pillars; [`follow_hero`] and [`place_pillars`] put them in
/// place.
pub fn spawn_props(world: &mut World, art: &Art) {
    world.spawn((
        Position::new(Vec3::ZERO),
        art.creature(HERO_KIND, HERO_SIZE_M),
        HeroSprite,
    ));
    for corner in 0..CORNERS {
        world.spawn((
            Position::new(Vec3::ZERO),
            Sprite::new(art.pillar, PILLAR_SIZE_M),
            Pillar(corner),
        ));
    }
}

/// Gives a sprite to the enemies spawned since the previous frame: a creature other than the hero's, by
/// entity.
pub fn dress_enemies(
    enemies: Query<Entity, (With<Position>, Without<Sprite>)>,
    art: Res<Art>,
    mut commands: Commands,
) {
    for enemy in enemies.iter() {
        let kind = ENEMY_KINDS.start + enemy.index() as usize % ENEMY_KINDS.len();
        commands.insert(enemy, art.creature(kind, ENEMY_SIZE_M));
    }
}

/// Puts the hero's sprite where the simulation's hero stands, and stood when the tick began: the renderer draws
/// it in between.
pub fn follow_hero(hero: Res<Hero>, mut sprites: Query<&mut Position, With<HeroSprite>>) {
    for position in sprites.iter_mut() {
        *position = hero.position;
    }
}

/// Puts the pillars at the corners of the arena, which grows and shrinks with the horde.
pub fn place_pillars(arena: Res<Arena>, mut pillars: Query<(&mut Position, &Pillar)>) {
    let corners = corners(*arena);
    for (position, pillar) in pillars.iter_mut() {
        position.teleport(corners[pillar.0]);
    }
}

/// Frames the whole arena, or the hero where it is drawn.
pub fn frame_camera(
    view: Res<View>,
    arena: Res<Arena>,
    hero: Res<Hero>,
    time: Res<FrameTime>,
    mut camera: ResMut<Camera>,
) {
    (camera.target, camera.view_height) = match *view {
        View::Arena => {
            let half_side_m = arena.side_m * 0.5;
            (
                Vec3::new(half_side_m, half_side_m, 0.0),
                arena.side_m * VIEW_HEIGHT_PER_ARENA_SIDE,
            )
        }
        View::Hero => (
            hero.position.interpolated(time.interpolation()),
            HERO_VIEW_HEIGHT_M,
        ),
    };
}

/// Draws the arena's border, and the hero's aura where the hero is drawn.
pub fn draw_lines(
    arena: Res<Arena>,
    hero: Res<Hero>,
    time: Res<FrameTime>,
    mut lines: ResMut<DebugLines>,
) {
    lines.clear();
    let corners = corners(*arena);
    for (index, corner) in corners.iter().enumerate() {
        lines.push(*corner, corners[(index + 1) % corners.len()], BORDER);
    }
    let center = hero.position.interpolated(time.interpolation());
    let aura_point = |segment: usize| {
        let (sin, cos) = (segment as f32 / AURA_SEGMENTS as f32 * TAU).sin_cos();
        center + Vec3::new(cos, sin, 0.0) * AURA_RADIUS_M
    };
    for segment in 0..AURA_SEGMENTS {
        lines.push(aura_point(segment), aura_point(segment + 1), AURA);
    }
}
