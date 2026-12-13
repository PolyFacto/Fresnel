//! Animated sprites: packed sprites (`fresnel_tools pack`) playing an animation, seen from the direction their
//! entity faces.

use fresnel_app::FrameTime;
use fresnel_assets::{Handle, PackedSprite};
use fresnel_core::math::Vec2;
use fresnel_ecs::{Component, Query, Res};
use fresnel_jobs::JobSystem;

use crate::color::Color;
use crate::sprite_list::BATCH_LEN;
use crate::sprite_sheet::{SheetAnimation, SpriteSheets};

/// A sprite packed into atlases by `fresnel_tools pack`, playing one of its animations, drawn at the entity's
/// [`Position`](fresnel_app::Position): a component of the presentation. Entities without a `Position` are not
/// drawn.
///
/// Each frame, the renderer advances [`time_secs`](Self::time_secs) by the frame's duration, looping over the
/// animation, and draws the image of the animation at that time, rendered from the direction nearest
/// [`heading`](Self::heading). The sprite's anchor (a character's feet) stands at the entity's position, and its
/// size follows the project's pixels per meter (the
/// [`ProjectSettings`](fresnel_assets::ProjectSettings) resource). It is drawn like a [`Sprite`](crate::Sprite),
/// moving smoothly between two ticks, but with every layer it was rendered with: its normals, its material, its
/// emission, and a depth for each pixel, so that it cuts into what it crosses.
///
/// On an entity turned by a [`Turn`](fresnel_app::Turn) (a piece of a course), the sprite is drawn from the
/// direction its turned model faces, whatever its [`heading`](Self::heading): the sprite and the piece's collision
/// turn together. Its directions should then be a multiple of 4, or the nearest is drawn, with a warning.
///
/// While the packed sprite or its pages load, nothing is drawn; a page that failed to load shows a magenta and
/// black checkerboard. An animation the sprite does not have is reported, and the sprite plays its first one.
///
/// ```no_run
/// use fresnel_app::Position;
/// use fresnel_assets::{Assets, PackedSprite, VirtualFileSystem, VirtualPath};
/// use fresnel_core::math::{Vec2, Vec3};
/// use fresnel_ecs::World;
/// use fresnel_render::AnimatedSprite;
///
/// # fn main() -> Result<(), fresnel_assets::Error> {
/// let mut world = World::new();
/// let mut content = VirtualFileSystem::new();
/// content.mount_directory("base", "content")?;
/// let mut sprites = Assets::<PackedSprite>::new();
/// let hero = sprites.load(&content, &VirtualPath::new("sprites/hero/sprite.ron")?);
/// world.insert_resource(sprites);
/// world.insert_resource(content);
///
/// let mut looks = AnimatedSprite::new(hero, "walk");
/// looks.face(Vec2::X); // walking towards +X
/// world.spawn((Position::new(Vec3::ZERO), looks));
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimatedSprite {
    /// The packed sprite drawn, loaded from its description (`sprite.ron`) into the
    /// [`Assets<PackedSprite>`](fresnel_assets::Assets) resource.
    pub sprite: Handle<PackedSprite>,
    /// The name of the animation played, as the sprite's description names it (Blender's action).
    pub animation: &'static str,
    /// Seconds since the animation started, which the renderer advances each frame, looping.
    pub time_secs: f32,
    /// The direction the entity faces, in radians, like a compass heading seen from above: 0 faces +Y, π/2
    /// faces +X, as the camera's yaw. The sprite is drawn from the rendered direction nearest it.
    pub heading: f32,
    /// Multiplies the image's colors, each component from 0 to 1 (beyond, clamped); [`Color::WHITE`] leaves them
    /// as they are.
    pub tint: Color,
    /// How bright its emission shows: the luminance of the emission layer's white, in candelas per square meter
    /// (ADR 0043). Blender's renders give the emission's color, up to 1; this gives its brightness.
    pub emission_nits: f32,
}

impl Component for AnimatedSprite {}

impl AnimatedSprite {
    /// The default [`emission_nits`](Self::emission_nits): the glow of embers and flames, far brighter than what
    /// they light at night.
    pub const DEFAULT_EMISSION_NITS: f32 = 100.0;

    /// `sprite` playing `animation` from its start, facing +Y, untinted, its emission at
    /// [`DEFAULT_EMISSION_NITS`](Self::DEFAULT_EMISSION_NITS).
    #[must_use]
    pub fn new(sprite: Handle<PackedSprite>, animation: &'static str) -> Self {
        Self {
            sprite,
            animation,
            time_secs: 0.0,
            heading: 0.0,
            tint: Color::WHITE,
            emission_nits: Self::DEFAULT_EMISSION_NITS,
        }
    }

    /// Plays `animation` from its start, unless it is the one playing already, which goes on.
    pub fn play(&mut self, animation: &'static str) {
        if self.animation != animation {
            self.animation = animation;
            self.time_secs = 0.0;
        }
    }

    /// Faces `direction`, a direction of the ground (X and Y, of any length); a zero direction changes nothing.
    pub fn face(&mut self, direction: Vec2) {
        if direction != Vec2::ZERO {
            self.heading = direction.x.atan2(direction.y);
        }
    }

    /// Advances the time by `step_secs`, looping over `loop_secs` when the animation's length is known.
    fn advance(&mut self, step_secs: f32, loop_secs: Option<f32>) {
        self.time_secs += step_secs;
        if let Some(loop_secs) = loop_secs {
            self.time_secs = self.time_secs.rem_euclid(loop_secs);
        }
    }
}

/// The presentation system `render.animate`: advances the time of every [`AnimatedSprite`] by the frame's
/// duration, looping over its animation, in parallel.
pub(crate) fn animate_sprites(
    mut sprites: Query<&mut AnimatedSprite>,
    sheets: Res<SpriteSheets>,
    time: Res<FrameTime>,
    jobs: &JobSystem,
) {
    let step_secs = time.frame_secs();
    sprites.par_for_each_mut(jobs, BATCH_LEN, |sprite| {
        let loop_secs = sheets.animation(sprite).map(SheetAnimation::duration_secs);
        sprite.advance(step_secs, loop_secs);
    });
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, PI};
    use std::thread;
    use std::time::Duration;

    use fresnel_app::{App, Position};
    use fresnel_assets::{
        Assets, GpuImage, GpuImageFormat, ProjectSettings, SpriteLayer, VirtualPath,
    };
    use fresnel_core::math::Vec3;

    use super::*;
    use crate::camera::CameraAngle;
    use crate::drawn_sprite::SpriteMaterial;
    use crate::sprite_list::{SpriteInstance, SpriteList};
    use crate::sprite_sheet::{SpritePage, SpriteSheets};
    use crate::test_support::{Content, app, frame, jobs};
    use crate::texture::Texture;

    const HERO: Handle<PackedSprite> = Handle::from_index(0);

    /// Pixels per meter of the drawing tests: a frame of 8 × 16 pixels is 1 × 2 meters.
    const PIXELS_PER_METER: f32 = 8.0;
    /// The test sprite's description, and the directory of its page's layers.
    const DESCRIPTION: &str = "sprites/hero/sprite.ron";
    const DIRECTORY: &str = "sprites/hero";
    /// A sprite seen from 2 directions, `walk` of 2 frames at 10 per second, on a page of 16 × 32 pixels: frame
    /// `f` of direction `d` lies at (8 f, 16 d), its anchor 4 pixels from the left and 12 from the top.
    const WALK: &str = r#"PackedSprite(
        page_sizes_px: [(16, 32)],
        depth_range_m: (-1.0, 1.0),
        directions: 2,
        animations: [
            PackedAnimation(name: "walk", frames_per_second: 10.0, frames: [
                [
                    PackedFrame(page: 0, position_px: (0, 0), size_px: (8, 16), anchor_px: (4, 12)),
                    PackedFrame(page: 0, position_px: (8, 0), size_px: (8, 16), anchor_px: (4, 12)),
                ],
                [
                    PackedFrame(page: 0, position_px: (0, 16), size_px: (8, 16), anchor_px: (4, 12)),
                    PackedFrame(page: 0, position_px: (8, 16), size_px: (8, 16), anchor_px: (4, 12)),
                ],
            ]),
        ],
    )"#;

    /// The `.ftex` file of a page's layer of `width` × `height` pixels: BC7 blocks, whatever the layer (the GPU
    /// reads its format, not the tests).
    fn layer_page(width: u32, height: u32) -> Vec<u8> {
        let format = GpuImageFormat::Bc7Srgb;
        let data = vec![0; format.data_bytes(width, height)];
        GpuImage::new(format, width, height, 1, data)
            .expect("the data fits")
            .encode()
    }

    /// Where the layer `layer` of the test sprite's page lies.
    fn layer_file(layer: SpriteLayer) -> String {
        format!("{DIRECTORY}/{}", layer.page_file(0))
    }

    /// The content of the test `test`: the sprite of description `description`, and every layer of its page.
    fn hero(test: &str, description: &str) -> Content {
        let content = Content::new(test);
        content.file(DESCRIPTION, description);
        for layer in SpriteLayer::ALL {
            content.file(&layer_file(layer), layer_page(16, 32));
        }
        content
    }

    /// An app drawing `content` at [`PIXELS_PER_METER`], with an entity at `at` showing its sprite as `looks`
    /// gives it.
    fn hero_app(content: &Content, at: Vec3, looks: impl FnOnce(&mut AnimatedSprite)) -> App {
        let mut app = app(CameraAngle::DIMETRIC);
        let files = content.mount();
        let mut sprites = Assets::<PackedSprite>::new();
        let mut sprite = AnimatedSprite::new(sprites.load(&files, &path(DESCRIPTION)), "walk");
        looks(&mut sprite);
        let world = app.world_mut();
        world.insert_resource(files);
        world.insert_resource(sprites);
        world.insert_resource(ProjectSettings {
            pixels_per_meter: PIXELS_PER_METER,
            ..ProjectSettings::default()
        });
        world.spawn((Position::new(at), sprite));
        app
    }

    fn path(text: &str) -> VirtualPath {
        VirtualPath::new(text).expect("test paths are valid")
    }

    /// Runs frames of `app` lasting nothing until nothing is left to load; returns the sprites of the last one.
    fn settle(app: &mut App, jobs: &JobSystem) -> Vec<SpriteInstance> {
        loop {
            let instances = frame(app, Duration::ZERO, jobs).instances().to_vec();
            let world = app.world();
            let pending = |count: Option<usize>| count.expect("added with the systems") > 0;
            if pending(
                world
                    .resource::<Assets<PackedSprite>>()
                    .map(Assets::pending),
            ) || pending(world.resource::<Assets<Texture>>().map(Assets::pending))
            {
                thread::yield_now();
            } else {
                return instances;
            }
        }
    }

    /// The top left corner, in pixels of the test page, of what `instance` shows.
    fn corner_px(instance: &SpriteInstance) -> Vec2 {
        instance.region_min * Vec2::new(16.0, 32.0)
    }

    #[test]
    fn playing_another_animation_starts_it_and_the_same_one_goes_on() {
        let mut sprite = AnimatedSprite::new(HERO, "idle");
        sprite.time_secs = 0.5;
        sprite.play("idle");
        assert_eq!((sprite.animation, sprite.time_secs), ("idle", 0.5));
        sprite.play("walk");
        assert_eq!((sprite.animation, sprite.time_secs), ("walk", 0.0));
    }

    #[test]
    fn facing_a_direction_sets_its_compass_heading() {
        let mut sprite = AnimatedSprite::new(HERO, "walk");
        for (direction, heading) in [
            (Vec2::new(3.0, 0.0), FRAC_PI_2),
            (Vec2::new(0.0, -0.5), PI),
            (Vec2::new(-2.0, 0.0), -FRAC_PI_2),
            (Vec2::new(0.0, 1.0), 0.0),
        ] {
            sprite.face(direction);
            assert!((sprite.heading - heading).abs() < 1e-6, "{direction}");
        }
        sprite.face(Vec2::ZERO);
        assert_eq!(sprite.heading, 0.0, "kept");
    }

    #[test]
    fn time_advances_and_loops_once_the_length_is_known() {
        let mut sprite = AnimatedSprite::new(HERO, "walk");
        sprite.advance(0.75, None);
        sprite.advance(0.75, None);
        assert_eq!(sprite.time_secs, 1.5, "length unknown: no loop");
        sprite.advance(0.75, Some(1.0));
        assert!((sprite.time_secs - 0.25).abs() < 1e-6);
    }

    #[test]
    fn a_packed_sprite_shows_its_frame_standing_on_its_anchor() {
        let content = hero("animated_frame_on_anchor", WALK);
        let at = Vec3::new(2.0, -1.0, 0.0);
        let (mut app, jobs) = (hero_app(&content, at, |_| {}), jobs());
        let instances = settle(&mut app, &jobs);
        assert_eq!(instances.len(), 1);
        let instance = instances[0];
        assert_eq!(instance.position, at);
        assert_eq!(instance.size, Vec2::new(1.0, 2.0));
        // 4 pixels of 8 from the left, 12 of 16 from the top.
        assert_eq!(instance.anchor, Vec2::new(0.5, 0.25));
        assert_eq!(
            instance.region_max - instance.region_min,
            Vec2::new(0.5, 0.5)
        );
        assert_eq!(corner_px(&instance), Vec2::ZERO);
        assert_eq!(instance.depth_range_m, Vec2::new(-1.0, 1.0));
        let world = app.world();
        assert_eq!(
            world
                .resource::<SpriteList>()
                .map(|list| list.batches()[0].material),
            Some(SpriteMaterial::Packed(SpritePage::from_index(0)))
        );
    }

    #[test]
    fn a_packed_sprite_page_reads_every_layer() {
        let content = hero("animated_page_layers", WALK);
        let (mut app, jobs) = (hero_app(&content, Vec3::ZERO, |_| {}), jobs());
        settle(&mut app, &jobs);
        let files = content.mount();
        let textures = app
            .world_mut()
            .resource_mut::<Assets<Texture>>()
            .expect("added with the systems");
        // Loading a file again gives the handle it was loaded under.
        let layers = SpriteLayer::ALL.map(|layer| textures.load(&files, &path(&layer_file(layer))));
        let sheets = app
            .world()
            .resource::<SpriteSheets>()
            .expect("added with the systems");
        assert_eq!(
            sheets
                .pages()
                .iter()
                .map(|page| page.layers)
                .collect::<Vec<_>>(),
            [layers]
        );
    }

    #[test]
    fn the_frame_follows_the_time_and_the_direction_the_heading() {
        let content = hero("animated_time_and_heading", WALK);
        let looks = |sprite: &mut AnimatedSprite| {
            sprite.face(Vec2::new(0.0, -1.0));
            sprite.tint = Color::new(1.0, 0.5, 0.25);
        };
        let (mut app, jobs) = (hero_app(&content, Vec3::ZERO, looks), jobs());
        let first = settle(&mut app, &jobs)[0];
        // Facing -Y: direction 1 of 2.
        assert_eq!(corner_px(&first), Vec2::new(0.0, 16.0));
        assert_eq!(first.tint, Color::new(1.0, 0.5, 0.25).into());
        let later = frame(&mut app, Duration::from_millis(150), &jobs).instances()[0];
        assert_eq!(corner_px(&later), Vec2::new(8.0, 16.0), "frame 1");
        let looped = frame(&mut app, Duration::from_millis(100), &jobs).instances()[0];
        assert_eq!(corner_px(&looped), Vec2::new(0.0, 16.0), "back to frame 0");
    }

    #[test]
    fn an_animation_the_sprite_lacks_plays_its_first_one() {
        let content = hero("animated_missing_animation", WALK);
        let looks = |sprite: &mut AnimatedSprite| sprite.play("fly");
        let (mut app, jobs) = (hero_app(&content, Vec3::ZERO, looks), jobs());
        assert_eq!(corner_px(&settle(&mut app, &jobs)[0]), Vec2::ZERO);
    }

    #[test]
    fn a_packed_sprite_that_fails_to_load_shows_nothing() {
        let content = hero("animated_failed", "PackedSprite(directions: 0)");
        let (mut app, jobs) = (hero_app(&content, Vec3::ZERO, |_| {}), jobs());
        assert!(settle(&mut app, &jobs).is_empty());
    }

    #[cfg(feature = "dev")]
    #[test]
    fn a_packed_sprite_saved_again_shows_its_new_frames() {
        let content = hero("animated_hot_reload", WALK);
        let (mut app, jobs) = (hero_app(&content, Vec3::ZERO, |_| {}), jobs());
        assert_eq!(corner_px(&settle(&mut app, &jobs)[0]), Vec2::ZERO);
        // Packed again: the frames of direction 0 moved to the bottom of the page.
        let moved = WALK
            .replacen("position_px: (0, 0)", "position_px: (0, 16)", 1)
            .replacen("position_px: (8, 0)", "position_px: (8, 16)", 1);
        let touched = content.file(DESCRIPTION, moved);
        app.world_mut()
            .resource_mut::<fresnel_assets::VirtualFileSystem>()
            .expect("inserted with the content")
            .refresh(&[touched])
            .expect("the content can be scanned");
        assert_eq!(corner_px(&settle(&mut app, &jobs)[0]), Vec2::new(0.0, 16.0));
    }
}
