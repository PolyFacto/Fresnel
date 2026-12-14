//! The frame's decals, ready for the GPU (ADR 0081): placed, faded, oldest first, cut into batches that share an
//! atlas page.

use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use fresnel_app::{FrameTime, Position, SimulationTime};
use fresnel_core::math::{Vec2, Vec3};
use fresnel_ecs::{Entity, Query, Res, ResMut, Resource};

use crate::color::Color;
use crate::debug_lines::DebugLines;
use crate::decal::{Decal, DecalAge, DecalImage};
use crate::drawn_sprite::SpriteMaterial;
use crate::sprite_sheet::{DecalSheet, SpritePage, SpriteSheets};

/// The color of a decal's box in the decals' debug view, linear: an orange seen against most scenes.
const BOX_COLOR: Color = Color::new(1.0, 0.45, 0.05);
/// The color of the axis a decal projects along, brighter than its box.
const AXIS_COLOR: Color = Color::new(1.0, 0.9, 0.3);

/// A decal as the decal shader reads it (`shaders/decals.wgsl`): one instance of the box.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct DecalInstance {
    /// The box's center in the world this frame, meters.
    pub(crate) center: Vec3,
    /// Half the box along the image's width, its height and the aim: [`DecalBox`](crate::decal::DecalBox)'s.
    pub(crate) half_width: Vec3,
    pub(crate) half_height: Vec3,
    pub(crate) half_depth: Vec3,
    /// Top-left corner of the image's region of its page, fractions of the page.
    pub(crate) region_min: Vec2,
    /// Bottom-right corner of the image's region of its page.
    pub(crate) region_max: Vec2,
    /// How much of the base color, the relief and the ORM it lays, each times its opacity and its fade this frame;
    /// then the luminance of its emission's white, candelas per square meter, times the same.
    pub(crate) weights: [f32; 4],
    /// 1 if its relief replaces the surface's, standing on the box's own axes (still water); 0 if it is laid over
    /// the surface's.
    pub(crate) flatness: f32,
}

/// Consecutive decals of the frame's list whose image lies on one page: one draw call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DecalBatch {
    pub(crate) page: SpritePage,
    /// Indices of the decals in [`DecalList::instances`].
    pub(crate) instances: Range<u32>,
}

/// A decal as gathered from the world: where it comes in the draw order, oldest first.
#[derive(Clone, Copy, Debug)]
struct GatheredDecal {
    /// The tick it was placed at, then its entity's index: older decals first, the same order every frame.
    order: (u64, u32),
    page: SpritePage,
    instance: DecalInstance,
}

/// The frame's decals, ready for the GPU, a resource the presentation fills (system `render.decals`) and the
/// renderer draws. Its buffers are kept from frame to frame: once they fit the most decals, preparing allocates
/// nothing.
#[derive(Debug, Default)]
pub(crate) struct DecalList {
    gathered: Vec<GatheredDecal>,
    instances: Vec<DecalInstance>,
    batches: Vec<DecalBatch>,
}

impl Resource for DecalList {}

impl DecalList {
    /// The frame's decals, oldest first.
    pub(crate) fn instances(&self) -> &[DecalInstance] {
        &self.instances
    }

    /// The frame's draw calls, in order: runs of [`instances`](Self::instances) whose image lies on one page.
    pub(crate) fn batches(&self) -> &[DecalBatch] {
        &self.batches
    }

    /// Adds the box of each of the frame's decals to `lines`, and the axis it projects along, brighter: what the
    /// decals' debug view draws.
    pub(crate) fn mark(&self, lines: &mut DebugLines) {
        for decal in &self.instances {
            lines.push_box(
                decal.center,
                [decal.half_width, decal.half_height, decal.half_depth],
                BOX_COLOR,
            );
            lines.push(
                decal.center - decal.half_depth,
                decal.center + decal.half_depth,
                AXIS_COLOR,
            );
        }
    }

    /// Sets the list to the decals of `decals` whose image `sheets` has ready, as the frame drawn at `time` shows
    /// them.
    fn prepare(
        &mut self,
        decals: &Query<'_, PlacedDecal<'_>>,
        sheets: &SpriteSheets,
        time: FrameAge,
    ) {
        self.gathered.clear();
        self.gathered
            .extend(decals.iter().filter_map(|(entity, decal, position, age)| {
                let image = sheets.decal_of(decal.sprite)?;
                gather((entity, decal, image), position, age, time)
            }));
        self.gathered.sort_unstable_by_key(|decal| decal.order);
        self.instances.clear();
        self.instances
            .extend(self.gathered.iter().map(|decal| decal.instance));
        self.batches.clear();
        for (decal, index) in self.gathered.iter().zip(0..) {
            match self.batches.last_mut() {
                Some(batch) if batch.page == decal.page => batch.instances.end = index + 1,
                _ => self.batches.push(DecalBatch {
                    page: decal.page,
                    instances: index..index + 1,
                }),
            }
        }
    }
}

/// What placing a decal needs of the frame's time.
#[derive(Clone, Copy, Debug)]
struct FrameAge {
    /// The last tick simulated.
    tick: u64,
    /// How far the frame stands from the previous tick towards the current one, from 0 to 1.
    interpolation: f32,
    /// A tick's seconds.
    step_secs: f32,
}

/// A decal of the world as [`prepare_decals`] queries it: its entity, the decal, its box's center, and its age
/// once the simulation aged it.
type PlacedDecal<'a> = (Entity, &'a Decal, &'a Position, Option<&'a DecalAge>);

/// `decal`, of `entity`, showing `image`, at `position`, aged `age` at the last tick, as the frame drawn at `time`
/// shows it; `None` if it shows nothing now.
fn gather(
    (entity, decal, sheet): (Entity, &Decal, DecalSheet<'_>),
    position: &Position,
    age: Option<&DecalAge>,
    time: FrameAge,
) -> Option<GatheredDecal> {
    let image = sheet.frame;
    let SpriteMaterial::Packed(page) = image.material else {
        return None;
    };
    // The frame stands between the two last ticks: its age, a part of a tick younger than the last tick's.
    let (placed_tick, age_secs, forced_out_secs) = age.map_or((time.tick, 0.0, None), |age| {
        (
            age.placed_tick,
            (age.age_secs - (1.0 - time.interpolation) * time.step_secs).max(0.0),
            age.forced_out_secs,
        )
    });
    let shown = decal.opacity * decal.fade(age_secs, forced_out_secs);
    if shown <= 0.0 {
        return None;
    }
    let placed = decal.placed(
        position.interpolated(time.interpolation),
        DecalImage::of(image),
    );
    let layers = decal.layers;
    Some(GatheredDecal {
        order: (placed_tick, entity.index()),
        page,
        instance: DecalInstance {
            center: placed.center,
            half_width: placed.half_width,
            half_height: placed.half_height,
            half_depth: placed.half_depth,
            region_min: image.region.min,
            region_max: image.region.max,
            weights: [
                layers.albedo * shown,
                layers.normal * shown,
                layers.orm * shown,
                decal.emission_nits * shown,
            ],
            flatness: f32::from(u8::from(sheet.flattens)),
        },
    })
}

/// The presentation system `render.decals`: fills the [`DecalList`] with the world's decals as the frame shows
/// them, oldest first.
pub(crate) fn prepare_decals(
    decals: Query<PlacedDecal<'_>>,
    sheets: Res<SpriteSheets>,
    simulation: Res<SimulationTime>,
    time: Res<FrameTime>,
    mut list: ResMut<DecalList>,
) {
    let time = FrameAge {
        tick: simulation.tick(),
        interpolation: time.interpolation(),
        step_secs: simulation.step_secs(),
    };
    list.prepare(&decals, &sheets, time);
}
