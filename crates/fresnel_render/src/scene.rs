//! The engine's components in scene files (ADR 0040): what describes each, assets named by their path, angles in
//! degrees, fields at their default value left out, optional fields only when named.

mod decals;
mod lights;

use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

use fresnel_app::{Position, Turn};
use fresnel_assets::{
    SaveProblem, SceneComponent, SceneLoadContext, SceneRegistry, SceneSaveContext, VirtualPath,
    saved_degrees,
};
use fresnel_core::math::Vec2;
use serde::{Deserialize, Serialize};

use crate::ambient_light::AmbientLight;
use crate::animated_sprite::AnimatedSprite;
use crate::color::Color;
use crate::decal::Decal;
use crate::fog::Fog;
use crate::light::{AreaLight, DirectionalLight, PointLight, SpotLight};
use crate::post_process::PostProcess;
use crate::shows_through::ShowsThrough;
use crate::sprite::{Sprite, TextureRegion};

/// Animation names read from scene files, each kept once for the whole run: [`AnimatedSprite`] names its
/// animation with a `&'static str`. As many as the content has distinct names.
static ANIMATION_NAMES: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());

/// Makes the engine's components known to scene files: `Position`, `Turn`, `Sprite`, `AnimatedSprite`,
/// `ShowsThrough`, `PointLight`, `SpotLight`, `AreaLight`, `DirectionalLight`, `AmbientLight`, `PostProcess`,
/// `Fog` and `Decal`.
pub(crate) fn register_scene_components(registry: &mut SceneRegistry) {
    registry
        .register::<Position>()
        .register::<Turn>()
        .register::<Sprite>()
        .register::<AnimatedSprite>()
        .register::<ShowsThrough>()
        .register::<PointLight>()
        .register::<SpotLight>()
        .register::<AreaLight>()
        .register::<DirectionalLight>()
        .register::<AmbientLight>()
        .register::<PostProcess>()
        .register::<Fog>()
        .register::<Decal>();
}

/// A [`Sprite`] as scene files write it: `Sprite: (texture: "sprites/pillar.png", size: (1.0, 3.0))`, with
/// `region`, `anchor`, `tint` and `emission_nits` when they are not the whole texture, the bottom center, white
/// and 0.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedSprite {
    texture: VirtualPath,
    #[serde(default = "whole")]
    region: TextureRegion,
    size: Vec2,
    #[serde(default = "bottom_center")]
    anchor: Vec2,
    #[serde(default = "white")]
    tint: Color,
    #[serde(default)]
    emission_nits: f32,
}

impl SceneComponent for Sprite {
    const NAME: &'static str = "Sprite";
    type Saved = SavedSprite;

    fn from_saved(saved: SavedSprite, context: &mut SceneLoadContext<'_>) -> Self {
        Self {
            texture: context.load(&saved.texture),
            region: saved.region,
            size: saved.size,
            anchor: saved.anchor,
            tint: saved.tint,
            emission_nits: saved.emission_nits,
        }
    }

    fn to_saved(&self, context: &SceneSaveContext<'_>) -> Result<SavedSprite, SaveProblem> {
        Ok(SavedSprite {
            texture: context.path(self.texture)?,
            region: self.region,
            size: self.size,
            anchor: self.anchor,
            tint: self.tint,
            emission_nits: self.emission_nits,
        })
    }
}

/// An [`AnimatedSprite`] as scene files write it: `AnimatedSprite: (sprite: "sprites/hero/sprite.ron",
/// animation: "walk")`, with `heading_deg`, in degrees, `tint` and `emission_nits` when they are not 0, white and
/// the default emission. It starts its animation when spawned: its time is not written.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedAnimatedSprite {
    sprite: VirtualPath,
    animation: String,
    #[serde(default)]
    heading_deg: f32,
    #[serde(default = "white")]
    tint: Color,
    #[serde(default = "default_emission_nits")]
    emission_nits: f32,
}

impl SceneComponent for AnimatedSprite {
    const NAME: &'static str = "AnimatedSprite";
    type Saved = SavedAnimatedSprite;

    fn from_saved(saved: SavedAnimatedSprite, context: &mut SceneLoadContext<'_>) -> Self {
        Self {
            heading: saved.heading_deg.to_radians(),
            tint: saved.tint,
            emission_nits: saved.emission_nits,
            ..Self::new(context.load(&saved.sprite), animation_name(saved.animation))
        }
    }

    fn to_saved(&self, context: &SceneSaveContext<'_>) -> Result<SavedAnimatedSprite, SaveProblem> {
        Ok(SavedAnimatedSprite {
            sprite: context.path(self.sprite)?,
            animation: self.animation.to_owned(),
            heading_deg: saved_degrees(self.heading),
            tint: self.tint,
            emission_nits: self.emission_nits,
        })
    }
}

/// A [`ShowsThrough`] as scene files write it: `ShowsThrough: (color: (red: 1.0, green: 0.9, blue: 0.7))`, the
/// color left out when it is white: `ShowsThrough: ()`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedShowsThrough {
    #[serde(default = "white")]
    color: Color,
}

impl SceneComponent for ShowsThrough {
    const NAME: &'static str = "ShowsThrough";
    type Saved = SavedShowsThrough;

    fn from_saved(saved: SavedShowsThrough, _context: &mut SceneLoadContext<'_>) -> Self {
        Self::new(saved.color)
    }

    fn to_saved(&self, _context: &SceneSaveContext<'_>) -> Result<SavedShowsThrough, SaveProblem> {
        Ok(SavedShowsThrough { color: self.color })
    }
}

/// A [`PostProcess`] as scene files write it, the fields it names only: `PostProcess: (exposure_ev100: -0.5,
/// temperature_k: 4500.0)`.
impl SceneComponent for PostProcess {
    const NAME: &'static str = "PostProcess";
    type Saved = Self;

    fn from_saved(saved: Self, _context: &mut SceneLoadContext<'_>) -> Self {
        saved
    }

    fn to_saved(&self, _context: &SceneSaveContext<'_>) -> Result<Self, SaveProblem> {
        Ok(*self)
    }
}

/// A [`Fog`] as scene files write it, the fields it names only: `Fog: (density: 0.4, height_m: 0.3)`.
impl SceneComponent for Fog {
    const NAME: &'static str = "Fog";
    type Saved = Self;

    fn from_saved(saved: Self, _context: &mut SceneLoadContext<'_>) -> Self {
        saved
    }

    fn to_saved(&self, _context: &SceneSaveContext<'_>) -> Result<Self, SaveProblem> {
        Ok(*self)
    }
}

/// `name`, kept for the whole run, once whatever the number of sprites playing it.
fn animation_name(name: String) -> &'static str {
    let mut names = ANIMATION_NAMES
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some(&kept) = names.get(name.as_str()) {
        return kept;
    }
    let kept: &'static str = Box::leak(name.into_boxed_str());
    names.insert(kept);
    kept
}

fn whole() -> TextureRegion {
    TextureRegion::WHOLE
}

fn bottom_center() -> Vec2 {
    Sprite::BOTTOM_CENTER
}

fn white() -> Color {
    Color::WHITE
}

fn default_emission_nits() -> f32 {
    AnimatedSprite::DEFAULT_EMISSION_NITS
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;
    use std::thread;
    use std::time::Duration;

    use fresnel_assets::{Assets, Scene, SceneSpawner, VirtualPath, save_scene};

    use fresnel_app::App;

    use super::*;
    use crate::camera::CameraAngle;
    use crate::test_support::{Content, app, frame, jobs};

    /// Where the test's scene lies in its content.
    const SCENE: &str = "scenes/test.scene.ron";

    /// A scene of the engine's components, as the engine writes it. Its assets are missing: they fail to load,
    /// but keep their paths. An angle of 7.5° comes back as 7.5000005° through radians, unless rounded.
    const SCENE_FILE: &str = r#"(
    entities: {
        1: (
            Position: (2.0, 3.0, 0.0),
            ShowsThrough: (
                color: (
                    red: 1.0,
                    green: 0.9,
                    blue: 0.7,
                ),
            ),
            Sprite: (
                texture: "sprites/pillar.png",
                region: (
                    min: (0.25, 0.0),
                    max: (0.5, 1.0),
                ),
                size: (1.0, 3.0),
                anchor: (0.5, 0.5),
                tint: (
                    red: 1.0,
                    green: 0.5,
                    blue: 0.25,
                ),
                emission_nits: 2.5,
            ),
        ),
        2: (
            AnimatedSprite: (
                sprite: "sprites/hero/sprite.ron",
                animation: "walk",
                heading_deg: 7.5,
                emission_nits: 40.0,
            ),
            Position: (-4.0, 0.5, 0.0),
        ),
        3: (
            AnimatedSprite: (
                sprite: "sprites/hero/sprite.ron",
                animation: "idle",
                heading_deg: 90.0,
            ),
            ShowsThrough: (),
        ),
        4: (
            Sprite: (
                texture: "sprites/pillar.png",
                size: (1.0, 3.0),
            ),
        ),
        5: (
            PointLight: (
                color: (
                    red: 1.0,
                    green: 0.6,
                    blue: 0.3,
                ),
                intensity_lm: 800.0,
                range_m: 8.0,
            ),
            Position: (1.0, 1.0, 1.5),
        ),
        6: (
            PointLight: (
                intensity_lm: 12.0,
                range_m: 2.0,
            ),
        ),
        7: (
            AmbientLight: (
                sky: (
                    red: 0.3,
                    green: 0.4,
                    blue: 0.6,
                ),
                ground: (
                    red: 0.2,
                    green: 0.15,
                    blue: 0.1,
                ),
                illuminance_lux: 2.0,
            ),
            DirectionalLight: (
                color: (
                    red: 0.6,
                    green: 0.7,
                    blue: 1.0,
                ),
                illuminance_lux: 0.3,
                heading_deg: 7.5,
                elevation_deg: 35.0,
            ),
        ),
        8: (
            Position: (0.0, 2.0, 3.0),
            SpotLight: (
                color: (
                    red: 1.0,
                    green: 0.8,
                    blue: 0.6,
                ),
                intensity_lm: 1500.0,
                range_m: 6.0,
                cone_angle_deg: 60.0,
                cone_blend: 0.3,
                aim_heading_deg: 7.5,
                aim_elevation_deg: -70.0,
                casts_shadows: true,
            ),
        ),
        9: (
            SpotLight: (
                intensity_lm: 800.0,
                range_m: 8.0,
                cone_angle_deg: 45.0,
                cone_blend: 0.15,
                aim_heading_deg: 0.0,
                aim_elevation_deg: -90.0,
            ),
        ),
        10: (
            AreaLight: (
                color: (
                    red: 0.8,
                    green: 0.9,
                    blue: 1.0,
                ),
                intensity_lm: 5000.0,
                range_m: 8.0,
                width_m: 1.0,
                height_m: 1.5,
                aim_heading_deg: 90.0,
                aim_elevation_deg: 0.0,
                casts_shadows: true,
            ),
            Position: (1.0, 0.0, 1.5),
        ),
        11: (
            AreaLight: (
                intensity_lm: 2000.0,
                range_m: 6.0,
                width_m: 1.0,
                height_m: 0.5,
                aim_heading_deg: 0.0,
                aim_elevation_deg: -90.0,
            ),
        ),
        12: (
            Fog: (
                density: 0.4,
                height_m: 0.3,
                color: (
                    red: 0.8,
                    green: 0.85,
                    blue: 0.9,
                ),
                density_variation: 0.6,
            ),
            Position: (15.0, 6.0, 1.5),
            Volume: (
                shape: Box(
                    size_m: (6.0, 4.0, 3.0),
                    heading_deg: 30.0,
                ),
                margin_m: 1.0,
                priority: 1,
            ),
        ),
        13: (
            PostProcess: (
                exposure_ev100: 2.5,
                temperature_k: 4500.0,
                gain_color: (
                    red: 1.0,
                    green: 0.9,
                    blue: 0.8,
                ),
                saturation: 0.8,
            ),
            Volume: (
                shape: Everywhere,
            ),
        ),
        14: (
            Position: (0.0, 0.0, 0.0),
            Volume: (
                shape: Cylinder(
                    radius_m: 2.0,
                    height_m: 3.0,
                ),
                priority: -1,
            ),
        ),
        15: (
            Decal: (
                sprite: "sprites/scorch/sprite.ron",
                aim_heading_deg: 7.5,
                aim_elevation_deg: -45.0,
                scale: 1.5,
                layers: (
                    normal: 0.5,
                ),
                emission_nits: 30.0,
                lifetime_s: 20.0,
                fade_out_s: 2.0,
            ),
            Position: (3.0, 1.0, 0.0),
        ),
        16: (
            Decal: (
                sprite: "sprites/scorch/sprite.ron",
            ),
        ),
    },
)
"#;

    #[test]
    fn the_engine_s_components_are_saved_as_they_were_read() {
        let content = Content::new("scene_round_trip");
        content.file(SCENE, SCENE_FILE);
        let jobs = jobs();
        let mut app = app(CameraAngle::DIMETRIC);
        let world = app.world_mut();
        let files = content.mount();
        let scene = world
            .resource_mut::<Assets<Scene>>()
            .expect("added with the systems")
            .load(&files, &VirtualPath::new(SCENE).expect("valid"));
        world.insert_resource(files);
        world
            .resource_mut::<SceneSpawner>()
            .expect("added with the systems")
            .spawn(scene);
        let spawned = |app: &App| {
            app.world()
                .resource::<SceneSpawner>()
                .expect("added with the systems")
                .entity(scene, 3)
        };
        let third = loop {
            frame(&mut app, Duration::ZERO, &jobs);
            if let Some(third) = spawned(&app) {
                break third;
            }
            thread::yield_now();
        };

        let looks = app.world().get::<AnimatedSprite>(third).expect("spawned");
        assert_eq!(looks.animation, "idle");
        assert!((looks.heading - FRAC_PI_2).abs() < f32::EPSILON);
        assert_eq!(
            save_scene(app.world(), scene).expect("the scene can be saved"),
            SCENE_FILE
        );
    }

    #[test]
    fn animation_names_are_kept_once() {
        let walk = animation_name("walk".to_owned());
        assert_eq!(walk, "walk");
        assert!(std::ptr::eq(walk, animation_name("walk".to_owned())));
    }
}
