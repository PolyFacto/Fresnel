//! Overlays: what the scene holds beyond its picture, drawn over the scene view for the whole scene as the View menu
//! turns them on. The static world's collision: each piece's triangles where it stands, turned with it
//! ([`PlacedMesh::triangles`]), in its surface's color ([`Color::of_name`], as the demos draw it), with a legend of
//! the surfaces. The trigger zones' boxes, the volumes' shapes and margins, and the lights: point lights' reaches,
//! spot lights' cones, area lights' rectangles, drawn as their gizmos draw them. Those of the selection are
//! brighter; while editing, the selection's zones, volumes and lights are left to their gizmos. Shown while
//! playing too, through the game's camera: the ball against what it collides with.
//!
//! Painted over the picture in points, as the gizmos are, never hidden by what stands in front (ADR 0070).

use egui::{Color32, FontId, Painter, Pos2, Rect, Rgba, Stroke, vec2};
use fresnel_app::{Position, Turn};
use fresnel_assets::{Assets, CollisionMesh};
use fresnel_core::math::Vec3;
use fresnel_ecs::{Entity, World};
use fresnel_physics::{PlacedMesh, StaticCollider, Trigger};
use fresnel_render::{AreaLight, Color, PointLight, SpotLight};
use fresnel_volumes::Volume;

use super::gizmos::{
    Boxed, Cone, Look, Mark, Sight, lay_out_box, lay_out_cone, lay_out_panel, lay_out_reach,
    lay_out_volume,
};
use crate::icons::{LIGHT_COLOR, TRIGGER_COLOR, VOLUME_COLOR};
use crate::scene_entities::SceneEntities;
use crate::selection::Selection;

/// How opaque what is not selected is drawn: the selection stands out of the scene's.
const UNSELECTED_OPACITY: f32 = 0.4;
/// The width of the collision's edges, in points: thin, a piece has many.
const EDGE_WIDTH: f32 = 1.0;
/// Room between the legend and the view's corner, and around its rows, in points.
const LEGEND_MARGIN: f32 = 8.0;
/// The side of a surface's swatch in the legend, in points.
const SWATCH_SIDE: f32 = 10.0;
/// Room between a swatch and its name, in points.
const SWATCH_GAP: f32 = 6.0;
/// The height of a row of the legend, in points.
const LEGEND_ROW: f32 = 18.0;
/// The legend's background: dark enough for its names to read over any scene.
const LEGEND_BACKGROUND: Color32 = Color32::from_black_alpha(170);

/// A surface the collision shows, in the legend.
#[derive(Debug)]
struct Surface {
    name: String,
    /// Whether this frame drew it.
    is_drawn: bool,
}

/// An overlay the View menu turns on and off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Overlay {
    /// The static world's collision.
    Collision,
    /// The trigger zones' boxes.
    Triggers,
    /// The volumes' shapes and margins.
    Volumes,
    /// The lights: point lights' reaches, spot lights' cones, area lights' rectangles.
    Lights,
}

impl Overlay {
    /// Every overlay, in the menu's order.
    pub(crate) const ALL: [Self; 4] =
        [Self::Collision, Self::Triggers, Self::Volumes, Self::Lights];

    /// Its entry in the View menu.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Collision => "Collision",
            Self::Triggers => "Trigger zones",
            Self::Volumes => "Volumes",
            Self::Lights => "Lights",
        }
    }
}

/// Which overlays show, and what they drew this frame.
#[derive(Debug, Default)]
pub(crate) struct Overlays {
    /// Whether each overlay shows, by its place in [`Overlay::ALL`].
    shown: [bool; Overlay::ALL.len()],
    /// The collision's edges, in points, each with its color: kept from frame to frame, cleared each frame.
    edges: Vec<([Pos2; 2], Color32)>,
    /// The zones', volumes' and lights' marks, kept from frame to frame, cleared each frame.
    marks: Vec<Mark>,
    /// The surfaces the collision showed, by name: kept from frame to frame, so that a scene showing the same
    /// surfaces allocates nothing.
    legend: Vec<Surface>,
}

impl Overlays {
    /// Whether `overlay` shows, to turn it on and off.
    pub(crate) fn shown_mut(&mut self, overlay: Overlay) -> &mut bool {
        &mut self.shown[overlay as usize]
    }

    fn is_shown(&self, overlay: Overlay) -> bool {
        self.shown[overlay as usize]
    }

    /// Lays out the overlays shown, for the `entities` of `world`, in the view of `sight`: those of `selection`
    /// brighter, its zones, volumes and lights left out if `has_gizmos`, which draw them. A global volume, standing
    /// nowhere, has nothing to show.
    pub(super) fn lay_out(
        &mut self,
        (world, entities): (&World, &SceneEntities),
        selection: &Selection,
        sight: &Sight<'_>,
        has_gizmos: bool,
    ) {
        self.edges.clear();
        self.marks.clear();
        self.legend
            .iter_mut()
            .for_each(|surface| surface.is_drawn = false);
        let meshes = world.resource::<Assets<CollisionMesh>>();
        for (number, entity) in entities.iter() {
            let Some(position) = world.get::<Position>(entity).map(|at| at.current) else {
                continue;
            };
            let is_selected = selection.contains(number);
            let opacity = if is_selected { 1.0 } else { UNSELECTED_OPACITY };
            if self.is_shown(Overlay::Collision)
                && let Some(meshes) = meshes
            {
                self.lay_out_collision(world, entity, position, meshes, opacity, sight);
            }
            if is_selected && has_gizmos {
                continue;
            }
            if self.is_shown(Overlay::Triggers)
                && let Some(trigger) = world.get::<Trigger>(entity)
            {
                let color = TRIGGER_COLOR.gamma_multiply(opacity);
                let boxed = Boxed::upright(position, trigger.size_m, 0.0);
                lay_out_box(&boxed, (color, Look::Solid), sight, &mut self.marks);
            }
            if self.is_shown(Overlay::Volumes)
                && let Some(volume) = world.get::<Volume>(entity)
            {
                let color = VOLUME_COLOR.gamma_multiply(opacity);
                lay_out_volume(position, volume, color, sight, &mut self.marks);
            }
            if self.is_shown(Overlay::Lights) {
                self.lay_out_lights(world, entity, position, opacity, sight);
            }
        }
        self.legend.retain(|surface| surface.is_drawn);
    }

    /// Lays out the lights `entity` of `world` holds, standing at `position`, at `opacity`, in the view of `sight`.
    fn lay_out_lights(
        &mut self,
        world: &World,
        entity: Entity,
        position: Vec3,
        opacity: f32,
        sight: &Sight<'_>,
    ) {
        let color = LIGHT_COLOR.gamma_multiply(opacity);
        if let Some(light) = world.get::<PointLight>(entity) {
            lay_out_reach(position, light.range_m, color, sight, &mut self.marks);
        }
        if let Some(light) = world.get::<SpotLight>(entity) {
            let cone = Cone::new(position, light);
            lay_out_cone(&cone, color, sight, &mut self.marks);
        }
        if let Some(light) = world.get::<AreaLight>(entity) {
            lay_out_panel(position, light, color, sight, &mut self.marks);
        }
    }

    /// Lays out the collision of `entity` of `world`, standing at `position`, if it is a piece whose mesh is among
    /// the loaded `meshes`, at `opacity`, in the view of `sight`.
    fn lay_out_collision(
        &mut self,
        world: &World,
        entity: Entity,
        position: Vec3,
        meshes: &Assets<CollisionMesh>,
        opacity: f32,
        sight: &Sight<'_>,
    ) {
        let Some(mesh) = world
            .get::<StaticCollider>(entity)
            .and_then(|collider| meshes.get(collider.mesh))
        else {
            return;
        };
        let placed = PlacedMesh {
            mesh,
            position,
            turn: world.get::<Turn>(entity).copied().unwrap_or_default(),
        };
        for (corners, surface) in placed.triangles() {
            self.note(surface);
            let color = surface_color(surface).gamma_multiply(opacity);
            let corners = corners.map(|corner| sight.to_screen(corner));
            let next = corners.iter().cycle().skip(1);
            self.edges.extend(
                corners
                    .iter()
                    .zip(next)
                    .map(|(&from, &to)| ([from, to], color)),
            );
        }
    }

    /// Records that the collision drew the surface `name`, in the legend.
    fn note(&mut self, name: &str) {
        if let Some(surface) = self.legend.iter_mut().find(|surface| surface.name == name) {
            surface.is_drawn = true;
            return;
        }
        self.legend.push(Surface {
            name: name.to_owned(),
            is_drawn: true,
        });
        self.legend.sort_by(|a, b| a.name.cmp(&b.name));
    }

    /// Paints what was laid out with `painter`, over the view: the collision, the zones, the volumes and the lights,
    /// then the legend of the surfaces in the view's bottom right corner, clear of what games write in its other
    /// corners.
    pub(super) fn paint(&self, painter: &Painter) {
        for &(edge, color) in &self.edges {
            painter.line_segment(edge, Stroke::new(EDGE_WIDTH, color));
        }
        for mark in &self.marks {
            mark.paint(painter, false);
        }
        if self.is_shown(Overlay::Collision) && !self.legend.is_empty() {
            self.paint_legend(painter);
        }
    }

    /// Paints the legend of the surfaces with `painter`, in the bottom right corner of its area: each surface's
    /// swatch and name, on a dark background.
    fn paint_legend(&self, painter: &Painter) {
        let font = FontId::default();
        let names: Vec<_> = self
            .legend
            .iter()
            .map(|surface| {
                painter.layout_no_wrap(surface.name.clone(), font.clone(), Color32::WHITE)
            })
            .collect();
        let widest = names.iter().map(|name| name.size().x).fold(0.0, f32::max);
        let size = vec2(
            SWATCH_SIDE + SWATCH_GAP + widest,
            LEGEND_ROW * self.legend.len() as f32,
        ) + vec2(LEGEND_MARGIN, LEGEND_MARGIN) * 2.0;
        let corner = painter.clip_rect().right_bottom() - vec2(LEGEND_MARGIN, LEGEND_MARGIN);
        let background = Rect::from_min_size(corner - size, size);
        painter.rect_filled(background, 0.0, LEGEND_BACKGROUND);
        for (row, (surface, name)) in self.legend.iter().zip(names).enumerate() {
            let middle = background.left_top()
                + vec2(
                    LEGEND_MARGIN,
                    LEGEND_MARGIN + LEGEND_ROW * (row as f32 + 0.5),
                );
            let swatch = Rect::from_center_size(
                middle + vec2(SWATCH_SIDE / 2.0, 0.0),
                vec2(SWATCH_SIDE, SWATCH_SIDE),
            );
            painter.rect_filled(swatch, 0.0, surface_color(&surface.name));
            let at = middle + vec2(SWATCH_SIDE + SWATCH_GAP, -name.size().y / 2.0);
            painter.galley(at, name, Color32::WHITE);
        }
    }
}

/// The color the surface `name` is drawn in, as the interface paints it.
fn surface_color(name: &str) -> Color32 {
    let color = Color::of_name(name);
    Color32::from(Rgba::from_rgb(color.red, color.green, color.blue))
}

#[cfg(test)]
mod tests {
    use fresnel_assets::CollisionTriangle;

    use super::super::gizmos::sight_tests::{VIEW, grid, view};
    use super::*;
    use crate::selection::SelectMode;

    /// A torch's light: as bright as a 60 W bulb, reaching 3 m.
    const TORCH_LM: f32 = 800.0;
    const TORCH_RANGE_M: f32 = 3.0;

    /// A square of felt of 1 m, flat, around its origin: two triangles.
    fn felt_square() -> CollisionMesh {
        let positions = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]
            .map(|(x, y)| Vec3::new(x, y, 0.0))
            .to_vec();
        CollisionMesh::new(
            vec!["felt".to_owned()],
            positions,
            vec![
                CollisionTriangle {
                    corners: [0, 1, 2],
                    surface: 0,
                },
                CollisionTriangle {
                    corners: [0, 2, 3],
                    surface: 0,
                },
            ],
        )
        .expect("a valid mesh")
    }

    /// A world of two pieces of felt, numbered 1 and 2, and a trigger zone with lights of every kind and a volume,
    /// numbered 3.
    fn scene() -> (World, SceneEntities) {
        let mut world = World::new();
        let mut meshes = Assets::<CollisionMesh>::new();
        let mesh = meshes.add(felt_square());
        world.insert_resource(meshes);
        let piece = |world: &mut World, x| {
            world.spawn((
                StaticCollider { mesh },
                Position::new(Vec3::new(x, 0.0, 0.0)),
                Turn::new(1),
            ))
        };
        let first = piece(&mut world, 0.0);
        let second = piece(&mut world, 1.0);
        let torch = world.spawn((
            Position::new(Vec3::new(0.0, 2.0, 0.5)),
            Trigger::new(Vec3::splat(0.5)),
            PointLight::new(Color::WHITE, TORCH_LM, TORCH_RANGE_M),
            SpotLight::new(Color::WHITE, TORCH_LM, TORCH_RANGE_M),
            AreaLight::new(Color::WHITE, TORCH_LM, TORCH_RANGE_M, 1.0, 0.5),
            Volume {
                margin_m: 0.5,
                ..Volume::new(fresnel_volumes::VolumeShape::Sphere { radius_m: 1.0 })
            },
        ));
        let entities = SceneEntities::from_numbered(vec![(1, first), (2, second), (3, torch)]);
        (world, entities)
    }

    #[test]
    fn the_collision_shows_every_piece_s_edges_the_selection_s_brighter() {
        let (world, entities) = scene();
        let (view, grid) = (view(), grid());
        let sight = Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO);
        let mut selection = Selection::default();
        selection.apply(SelectMode::Replace, [2]);
        let mut overlays = Overlays::default();
        *overlays.shown_mut(Overlay::Collision) = true;
        overlays.lay_out((&world, &entities), &selection, &sight, true);
        assert_eq!(overlays.edges.len(), 2 * 2 * 3, "three edges per triangle");
        let (unselected, selected) = (overlays.edges[0].1, overlays.edges[6].1);
        assert!(selected.a() > unselected.a(), "{selected:?} {unselected:?}");
        assert!(overlays.marks.is_empty(), "zones and lights hidden");
        let names: Vec<_> = overlays
            .legend
            .iter()
            .map(|surface| &surface.name)
            .collect();
        assert_eq!(names, ["felt"]);

        *overlays.shown_mut(Overlay::Collision) = false;
        overlays.lay_out((&world, &entities), &selection, &sight, true);
        assert!(overlays.edges.is_empty());
        assert!(overlays.legend.is_empty(), "no surface drawn");
    }

    #[test]
    fn zones_volumes_and_lights_show_unless_their_gizmos_draw_them() {
        let (world, entities) = scene();
        let (view, grid) = (view(), grid());
        let sight = Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO);
        let mut overlays = Overlays::default();
        for overlay in [Overlay::Triggers, Overlay::Volumes, Overlay::Lights] {
            *overlays.shown_mut(overlay) = true;
        }
        let mut selection = Selection::default();
        overlays.lay_out((&world, &entities), &selection, &sight, true);
        let shown = overlays.marks.len();
        assert!(shown > 0);
        *overlays.shown_mut(Overlay::Lights) = false;
        overlays.lay_out((&world, &entities), &selection, &sight, true);
        let without_lights = overlays.marks.len();
        assert!(without_lights < shown, "the zone and the volume");
        *overlays.shown_mut(Overlay::Volumes) = false;
        overlays.lay_out((&world, &entities), &selection, &sight, true);
        assert!(overlays.marks.len() < without_lights, "the zone alone");

        *overlays.shown_mut(Overlay::Lights) = true;
        *overlays.shown_mut(Overlay::Volumes) = true;
        selection.apply(SelectMode::Replace, [3]);
        overlays.lay_out((&world, &entities), &selection, &sight, true);
        assert!(overlays.marks.is_empty(), "left to the gizmos");
        overlays.lay_out((&world, &entities), &selection, &sight, false);
        assert_eq!(overlays.marks.len(), shown, "while playing");
    }
}
