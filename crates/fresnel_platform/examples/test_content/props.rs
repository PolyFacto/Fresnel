//! The props of the test scene (docs/asset-pipeline.md#the-test-scene), rendered in Blender and packed into the
//! content directory: what the demos building sets from them share.

use std::error::Error;

use fresnel_assets::{Assets, Handle, PackedSprite, VirtualFileSystem, VirtualPath};
use fresnel_core::math::Vec2;
use fresnel_render::{AnimatedSprite, Color, PointLight};

/// Width of a ground tile, in meters: the period its stones repeat with (`TILE_PERIOD_M` of the test scene's
/// script).
pub const TILE_M: f32 = 2.0;

/// The fire of a brazier: orange, as bright as a 60 W bulb.
pub const BRAZIER_LIGHT: PointLight =
    PointLight::new(Color::new(1.0, 0.55, 0.25), 800.0, 6.0).with_shadows();
/// Meters above a brazier's foot its light stands: amid the flames.
pub const BRAZIER_LIGHT_HEIGHT_M: f32 = 1.15;

/// A prop of the test scene, by the name it is packed under (`content/sprites/<name>/sprite.ron`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prop {
    Ground,
    Pillar,
    Brazier,
    Ball,
    Barrel,
    /// A glowing ball of magic, centered on its position: a projectile.
    Orb,
}

impl Prop {
    pub const ALL: [Self; 6] = [
        Self::Ground,
        Self::Pillar,
        Self::Brazier,
        Self::Ball,
        Self::Barrel,
        Self::Orb,
    ];

    fn description(self) -> &'static str {
        match self {
            Self::Ground => "sprites/ground/sprite.ron",
            Self::Pillar => "sprites/pillar/sprite.ron",
            Self::Brazier => "sprites/brazier/sprite.ron",
            Self::Ball => "sprites/ball/sprite.ron",
            Self::Barrel => "sprites/barrel/sprite.ron",
            Self::Orb => "sprites/orb/sprite.ron",
        }
    }
}

/// The packed sprites of the props, loading in the background.
pub struct Props([Handle<PackedSprite>; Prop::ALL.len()]);

impl Props {
    /// Starts loading every prop from `content` into `assets`.
    pub fn load(
        assets: &mut Assets<PackedSprite>,
        content: &VirtualFileSystem,
    ) -> Result<Self, Box<dyn Error>> {
        let mut handles = Vec::with_capacity(Prop::ALL.len());
        for prop in Prop::ALL {
            handles.push(assets.load(content, &VirtualPath::new(prop.description())?));
        }
        Ok(Self(
            handles
                .try_into()
                .expect("a handle for every prop, in their order"),
        ))
    }

    /// The one frame of `prop`, seen facing `heading_deg` (0 faces +Y, 90 faces +X).
    pub fn still(&self, prop: Prop, heading_deg: f32) -> AnimatedSprite {
        let mut still = AnimatedSprite::new(self.0[prop as usize], PackedSprite::STATIC_ANIMATION);
        still.heading = heading_deg.to_radians();
        still
    }
}

/// The center of the tile at `(column, row)` of a floor whose corner at -X -Y stands at `corner`.
pub fn tile_center(corner: Vec2, (column, row): (i32, i32)) -> Vec2 {
    corner + Vec2::new(column as f32 + 0.5, row as f32 + 0.5) * TILE_M
}
