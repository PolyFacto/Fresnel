//! Icons of the entities that draw nothing (lights, trigger zones, volumes, entities holding only a script or a
//! position) or nothing the view picks (decals), drawn over the scene view and picked as sprites are. An entity
//! standing nowhere (the ambient light, a global volume) has its icon in a row along the view's top edge.

mod glyphs;

pub(crate) use glyphs::{DECAL_COLOR, LIGHT_COLOR, TRIGGER_COLOR, VOLUME_COLOR};

use egui::{Color32, Painter, Pos2, Rect, Stroke, Vec2 as Size, vec2};
use fresnel_app::Position;
use fresnel_core::math::Vec2;
use fresnel_ecs::{Entity, World};
use fresnel_physics::Trigger;
use fresnel_render::{
    AmbientLight, AnimatedSprite, AreaLight, CameraView, Decal, DirectionalLight, PointLight,
    SpotLight, Sprite,
};
use fresnel_script::{PresentationScript, Script};
use fresnel_volumes::Volume;

use crate::scene_entities::SceneEntities;
use crate::selection::Selection;

/// An icon's radius, in points: about a finger's tip on the screen, far smaller than a tile of the kit.
const ICON_RADIUS: f32 = 11.0;
/// How far an icon's glyph reaches from its center, in points: within its disc.
const GLYPH_HALF_SIZE: f32 = 0.55 * ICON_RADIUS;
/// Where the first icon of entities standing nowhere is, from the view's top-left corner, in points.
const UNPLACED_ORIGIN: Size = vec2(2.0 * ICON_RADIUS, 2.0 * ICON_RADIUS);
/// Room between two icons of entities standing nowhere, in points.
const UNPLACED_SPACING: f32 = 2.5 * ICON_RADIUS;
/// An icon's disc: dark and translucent, so that its glyph reads over a bright scene as over the night.
const DISC_COLOR: Color32 = Color32::from_black_alpha(170);
/// The width of a selected icon's ring, in points.
const SELECTED_RING_WIDTH: f32 = 2.0;
/// The ring of a selected icon: the orange of the selection's outline in the scene
/// (`fresnel_render`'s `shaders/picking_outline.wgsl`), sRGB-encoded.
const SELECTED_COLOR: Color32 = Color32::from_rgb(255, 161, 39);

/// What an entity that draws nothing is, as its icon shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Icon {
    /// A point light.
    Light,
    /// A spot light.
    Spot,
    /// An area light.
    Area,
    /// A directional light: the sun or the moon.
    Sun,
    /// The ambient light of the sky and the ground.
    Ambient,
    /// A trigger zone.
    Trigger,
    /// A volume: a place's mood, or the scene's look for a global one.
    Volume,
    /// A decal: the view picks the sprites it lies on, not it.
    Decal,
    /// A script and nothing drawn.
    Script,
    /// None of the above: a point of the scene (where the ball is put), or nothing at all.
    Point,
}

impl Icon {
    /// The icon of `entity` of `world`: `None` if it draws a sprite, which shows it already. A light first (a volume
    /// carrying an ambient light is a volume, the scene's ambient light a light), then a trigger zone, a volume, a
    /// decal, then a script.
    pub(crate) fn of(world: &World, entity: Entity) -> Option<Self> {
        let has_sprite =
            world.get::<Sprite>(entity).is_some() || world.get::<AnimatedSprite>(entity).is_some();
        if has_sprite {
            return None;
        }
        let kinds = [
            (world.get::<PointLight>(entity).is_some(), Self::Light),
            (world.get::<SpotLight>(entity).is_some(), Self::Spot),
            (world.get::<AreaLight>(entity).is_some(), Self::Area),
            (world.get::<DirectionalLight>(entity).is_some(), Self::Sun),
            (world.get::<Volume>(entity).is_some(), Self::Volume),
            (world.get::<AmbientLight>(entity).is_some(), Self::Ambient),
            (world.get::<Trigger>(entity).is_some(), Self::Trigger),
            (world.get::<Decal>(entity).is_some(), Self::Decal),
            (
                world.get::<Script>(entity).is_some()
                    || world.get::<PresentationScript>(entity).is_some(),
                Self::Script,
            ),
        ];
        let kind = kinds.iter().find(|(is_held, _)| *is_held);
        Some(kind.map_or(Self::Point, |(_, icon)| *icon))
    }
}

/// Every icon, for tests.
#[cfg(test)]
const ALL_ICONS: [Icon; 10] = [
    Icon::Light,
    Icon::Spot,
    Icon::Area,
    Icon::Sun,
    Icon::Ambient,
    Icon::Trigger,
    Icon::Volume,
    Icon::Decal,
    Icon::Script,
    Icon::Point,
];

/// An entity's icon where the scene view shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlacedIcon {
    /// The entity's number in the scene.
    pub(crate) number: u32,
    icon: Icon,
    /// Where its center is, in points.
    center: Pos2,
}

/// Sets `icons` to those of the `entities` of `world` that draw nothing, placed in the view `rect`, in points,
/// seen through `view`, of the view's pixels, `pixels_per_point` to a point: over their position, or in a row along
/// the view's top edge for those standing nowhere.
pub(crate) fn place_icons(
    icons: &mut Vec<PlacedIcon>,
    world: &World,
    entities: &SceneEntities,
    (view, rect, pixels_per_point): (&CameraView, Rect, f32),
) {
    icons.clear();
    let mut unplaced = 0.0;
    for (number, entity) in entities.iter() {
        let Some(icon) = Icon::of(world, entity) else {
            continue;
        };
        let center = if let Some(position) = world.get::<Position>(entity) {
            let pixel: Vec2 = view.world_to_screen(position.current) / pixels_per_point;
            rect.min + vec2(pixel.x, pixel.y)
        } else {
            let center = rect.min + UNPLACED_ORIGIN + vec2(unplaced * UNPLACED_SPACING, 0.0);
            unplaced += 1.0;
            center
        };
        icons.push(PlacedIcon {
            number,
            icon,
            center,
        });
    }
}

/// Paints `icons` with `painter`, those of `selection` ringed.
pub(crate) fn paint_icons(painter: &Painter, icons: &[PlacedIcon], selection: &Selection) {
    for placed in icons {
        painter.circle_filled(placed.center, ICON_RADIUS, DISC_COLOR);
        if selection.contains(placed.number) {
            painter.circle_stroke(
                placed.center,
                ICON_RADIUS,
                Stroke::new(SELECTED_RING_WIDTH, SELECTED_COLOR),
            );
        }
        painter.extend(glyphs::glyph(placed.icon, placed.center, GLYPH_HALF_SIZE));
    }
}

/// The number of the entity whose icon is under `point`, if any: the one painted last, on top.
pub(crate) fn icon_at(icons: &[PlacedIcon], point: Pos2) -> Option<u32> {
    icons
        .iter()
        .rev()
        .find(|placed| placed.center.distance(point) <= ICON_RADIUS)
        .map(|placed| placed.number)
}

/// The numbers of the entities whose icon's center is inside `area`.
pub(crate) fn icons_within(icons: &[PlacedIcon], area: Rect) -> impl Iterator<Item = u32> + '_ {
    icons
        .iter()
        .filter(move |placed| area.contains(placed.center))
        .map(|placed| placed.number)
}

#[cfg(test)]
mod tests {
    use egui::pos2;
    use fresnel_core::math::{UVec2, Vec3};
    use fresnel_render::{Camera, Color};

    use super::*;

    /// The view's top-left corner, in points.
    const TEST_ORIGIN: Pos2 = pos2(100.0, 50.0);
    const LIGHT: PointLight = PointLight::new(Color::WHITE, 100.0, 2.0);

    #[test]
    fn entities_drawing_a_sprite_get_no_icon_and_lights_come_first() {
        let mut world = World::new();
        let texture = fresnel_assets::Handle::from_index(0);
        let lantern = world.spawn((Sprite::new(texture, Vec2::ONE), LIGHT));
        let torch = world.spawn((Trigger::new(Vec3::ONE), LIGHT));
        let zone = world.spawn((Trigger::new(Vec3::ONE),));
        let tee = world.spawn((Position::new(Vec3::ZERO),));
        let look = world.spawn((Volume::new(fresnel_volumes::VolumeShape::Everywhere),));
        let scorch = world.spawn((
            Position::new(Vec3::ZERO),
            Decal::new(fresnel_assets::Handle::from_index(0)),
        ));
        let icons =
            [lantern, torch, zone, tee, look, scorch].map(|entity| Icon::of(&world, entity));
        assert_eq!(
            icons,
            [
                None,
                Some(Icon::Light),
                Some(Icon::Trigger),
                Some(Icon::Point),
                Some(Icon::Volume),
                Some(Icon::Decal),
            ]
        );
    }

    #[test]
    fn icons_stand_over_their_entity_or_in_a_row_when_it_stands_nowhere() {
        let mut world = World::new();
        let placed = world.spawn((Position::new(Vec3::ZERO), LIGHT));
        let sky = world.spawn((AmbientLight::default(),));
        let entities = SceneEntities::from_numbered(vec![(1, sky), (2, placed)]);
        let view = Camera::default().view(UVec2::new(200, 100));
        let rect = Rect::from_min_size(TEST_ORIGIN, Size::new(100.0, 50.0));
        let mut icons = Vec::new();
        place_icons(&mut icons, &world, &entities, (&view, rect, 2.0));
        let target = view.world_to_screen(Vec3::ZERO) / 2.0;
        assert_eq!(icons[0].center, TEST_ORIGIN + UNPLACED_ORIGIN);
        assert_eq!(icons[1].center, TEST_ORIGIN + vec2(target.x, target.y));
        assert_eq!(
            icon_at(&icons, icons[1].center + vec2(ICON_RADIUS, 0.0)),
            Some(2)
        );
        assert_eq!(
            icon_at(&icons, icons[1].center + vec2(ICON_RADIUS + 1.0, 0.0)),
            None
        );
        assert_eq!(icons_within(&icons, rect).collect::<Vec<_>>(), [1, 2]);
    }
}
