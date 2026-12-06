//! Tests of the animators: animation files, sprite sheets and depth sheets written to a temporary
//! folder, loaded by the assets, and played on sprites, and animators written to and read from the
//! formats of the ECS.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use fresnel_anim::{Animation, AnimationLoader, Animator, play_animations};
use fresnel_assets::{AssetConfig, Assets, DepthMap, Handle, Image, LoadState};
use fresnel_ecs::{TypeRegistry, World};
use fresnel_jobs::{JobConfig, JobSystem};
use fresnel_math::{Vec2, WorldPos};
use fresnel_render::{DEPTH_MAP_ZERO, Region, Sprite};
use tempfile::TempDir;

/// How long a test waits for an asset to load, or to reload.
const LOAD_TIMEOUT: Duration = Duration::from_secs(10);
/// The pause between two updates of the assets while a test waits.
const POLL_INTERVAL: Duration = Duration::from_millis(10);
/// The duration of each frame of the animations of the tests.
const FRAME: Duration = Duration::from_millis(100);

/// Assets read from a temporary folder, deleted with them.
struct TestAssets {
    assets: Assets,
    folder: TempDir,
}

impl TestAssets {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let jobs = Arc::new(JobSystem::new(JobConfig::default()).unwrap());
        let mut assets = Assets::new(jobs, AssetConfig::new(folder.path())).unwrap();
        assets.register_loader(AnimationLoader);
        Self { assets, folder }
    }

    /// Writes a transparent PNG image of `width` by `height` pixels to `name`.
    fn write_image(&self, name: &str, width: u32, height: u32) {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            let pixels = vec![0; (width * height * 4) as usize];
            writer.write_image_data(&pixels).unwrap();
        }
        std::fs::write(self.folder.path().join(name), bytes).unwrap();
    }

    /// Writes a depth map of `width` by `height` pixels, each adding `sample` to the depth of its
    /// pixel, to `name`: a 16-bit grey PNG image.
    fn write_depth_map(&self, name: &str, width: u32, height: u32, sample: u16) {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, width, height);
            encoder.set_color(png::ColorType::Grayscale);
            encoder.set_depth(png::BitDepth::Sixteen);
            let mut writer = encoder.write_header().unwrap();
            let pixels: Vec<u8> =
                std::iter::repeat_n(sample.to_be_bytes(), (width * height) as usize)
                    .flatten()
                    .collect();
            writer.write_image_data(&pixels).unwrap();
        }
        std::fs::write(self.folder.path().join(name), bytes).unwrap();
    }

    /// Writes an animation of `sheet`, of `frames` frames of 4×4 pixels and 100 ms for
    /// `directions` directions, played as `mode`, to `name`.
    fn write_animation(&self, name: &str, sheet: &str, frames: u32, directions: u32, mode: &str) {
        self.write_animation_with_depth(name, sheet, None, frames, directions, mode);
    }

    /// Writes the animation of [`write_animation`](Self::write_animation), with the depth sheet
    /// `depth_sheet`, if any.
    fn write_animation_with_depth(
        &self,
        name: &str,
        sheet: &str,
        depth_sheet: Option<&str>,
        frames: u32,
        directions: u32,
        mode: &str,
    ) {
        let depth_sheet = depth_sheet.map_or(String::new(), |depth_sheet| {
            format!("depth_sheet: Some({depth_sheet:?}), ")
        });
        let text = format!(
            "(sheet: {sheet:?}, {depth_sheet}frame_size: (4, 4), directions: {directions}, \
             frames: {frames}, frame_duration_ms: {}, mode: {mode})",
            FRAME.as_millis()
        );
        std::fs::write(self.folder.path().join(name), text).unwrap();
    }

    /// Updates the assets until `done` is true.
    fn wait(&mut self, what: &str, mut done: impl FnMut(&Assets) -> bool) {
        let start = Instant::now();
        while !done(&self.assets) {
            assert!(start.elapsed() < LOAD_TIMEOUT, "{what}");
            std::thread::sleep(POLL_INTERVAL);
            self.assets.update();
        }
    }

    /// Loads the asset `name` and waits until it is loaded.
    fn load<T: fresnel_assets::Asset>(&mut self, name: &str) -> Handle<T> {
        let handle = self.assets.load::<T>(name);
        self.wait(name, |assets| assets.state(handle) != LoadState::Loading);
        assert_eq!(self.assets.state(handle), LoadState::Loaded, "{name}");
        handle
    }
}

/// Assets holding `walk.anim`, a looping animation of 3 frames for 4 directions, its sheet
/// `walk.png`, and `standing.png`, the image of the sprites before they are animated.
struct Hero {
    assets: TestAssets,
    walk: Handle<Animation>,
    sheet: Handle<Image>,
    standing: Handle<Image>,
}

impl Hero {
    fn new() -> Self {
        let mut assets = TestAssets::new();
        assets.write_image("walk.png", 12, 16);
        assets.write_image("standing.png", 4, 4);
        assets.write_animation("walk.anim", "walk.png", 3, 4, "Loop");
        let walk = assets.load("walk.anim");
        let sheet = assets.load("walk.png");
        let standing = assets.load("standing.png");
        Self {
            assets,
            walk,
            sheet,
            standing,
        }
    }

    /// A sprite of the standing image, animated by `animator`.
    fn entity(&self, animator: Animator) -> (Animator, Sprite) {
        (animator, Sprite::new(self.standing, WorldPos::ZERO))
    }

    /// Plays the animation of `entity` for `delta`.
    fn play(&mut self, entity: &mut (Animator, Sprite), delta: Duration) {
        let (animator, sprite) = entity;
        play_animations([(animator, sprite)], &mut self.assets.assets, delta);
    }
}

/// The region of the frame `frame` of the direction `direction`, of the animations of 4×4
/// pixels of the tests.
fn cell(frame: u32, direction: u32) -> Region {
    Region::new(frame * 4, direction * 4, 4, 4)
}

#[test]
fn animator_shows_the_frames_of_its_sheet_over_time() {
    let mut walk = Hero::new();
    let mut entity = walk.entity(Animator::new(walk.walk));
    walk.play(&mut entity, Duration::ZERO);
    assert_eq!(entity.1.image, walk.sheet);
    assert_eq!(entity.1.region, Some(cell(0, 0)));

    walk.play(&mut entity, Duration::from_millis(150));
    assert_eq!(entity.1.region, Some(cell(1, 0)));
    assert_eq!(entity.0.frame(), 1);
    walk.play(&mut entity, Duration::from_millis(100));
    assert_eq!(entity.1.region, Some(cell(2, 0)));
    // The loop starts again after 300 ms, and counts its time again from zero.
    walk.play(&mut entity, Duration::from_millis(100));
    assert_eq!(entity.1.region, Some(cell(0, 0)));
    assert_eq!(entity.0.time(), Duration::from_millis(50));
    assert!(!entity.0.is_finished());
}

#[test]
fn facing_chooses_the_row_and_keeps_the_time() {
    let mut walk = Hero::new();
    let mut entity = walk.entity(Animator::new(walk.walk).with_facing(Vec2::new(0.0, 2.0)));
    walk.play(&mut entity, Duration::from_millis(150));
    assert_eq!(entity.1.region, Some(cell(1, 1)));

    entity.0.facing = Vec2::new(-1.0, 0.1);
    walk.play(&mut entity, Duration::ZERO);
    assert_eq!(entity.1.region, Some(cell(1, 2)));
    assert_eq!(entity.0.direction(), 2);

    // A zero facing keeps the last direction.
    entity.0.facing = Vec2::ZERO;
    walk.play(&mut entity, Duration::from_millis(100));
    assert_eq!(entity.1.region, Some(cell(2, 2)));
}

#[test]
fn play_switches_to_another_animation_from_its_start() {
    let mut walk = Hero::new();
    walk.assets.write_image("jump.png", 8, 4);
    walk.assets
        .write_animation("jump.anim", "jump.png", 2, 1, "Once");
    let jump = walk.assets.load::<Animation>("jump.anim");
    let jump_sheet = walk.assets.load::<Image>("jump.png");

    let mut entity = walk.entity(Animator::new(walk.walk));
    walk.play(&mut entity, Duration::from_millis(150));
    assert_eq!(entity.1.region, Some(cell(1, 0)));

    // Playing the same animation again does not start it again.
    entity.0.play(walk.walk);
    walk.play(&mut entity, Duration::from_millis(100));
    assert_eq!(entity.1.region, Some(cell(2, 0)));

    entity.0.play(jump);
    assert_eq!(entity.0.animation(), jump);
    assert_eq!(entity.0.time(), Duration::ZERO);
    walk.play(&mut entity, Duration::from_millis(50));
    assert_eq!(entity.1.image, jump_sheet);
    assert_eq!(entity.1.region, Some(cell(0, 0)));

    entity.0.restart();
    walk.play(&mut entity, Duration::from_millis(120));
    assert_eq!(entity.0.time(), Duration::from_millis(120));
}

#[test]
fn animation_played_once_finishes_on_its_last_frame() {
    let mut walk = Hero::new();
    walk.assets
        .write_animation("fall.anim", "walk.png", 3, 1, "Once");
    let fall = walk.assets.load::<Animation>("fall.anim");
    let mut entity = walk.entity(Animator::new(fall));

    walk.play(&mut entity, Duration::from_millis(250));
    assert_eq!(entity.1.region, Some(cell(2, 0)));
    assert!(!entity.0.is_finished());
    walk.play(&mut entity, Duration::from_millis(50));
    assert!(entity.0.is_finished());
    walk.play(&mut entity, Duration::from_secs(10));
    assert_eq!(entity.1.region, Some(cell(2, 0)));
    assert_eq!(entity.0.time(), Duration::from_millis(300));

    entity.0.restart();
    assert!(!entity.0.is_finished());
    walk.play(&mut entity, Duration::ZERO);
    assert_eq!(entity.1.region, Some(cell(0, 0)));
}

#[test]
fn speed_scales_the_time() {
    let mut walk = Hero::new();
    let mut entity = walk.entity(Animator::new(walk.walk));
    entity.0.speed = 2.0;
    walk.play(&mut entity, Duration::from_millis(60));
    assert_eq!(entity.0.time(), Duration::from_millis(120));

    for paused in [0.0, -1.0, f32::NAN] {
        entity.0.speed = paused;
        walk.play(&mut entity, Duration::from_millis(60));
        assert_eq!(entity.0.time(), Duration::from_millis(120), "{paused}");
    }
}

#[test]
fn sprite_is_left_as_it_is_until_the_animation_and_its_sheet_load() {
    let mut walk = Hero::new();

    // An animation whose file is missing.
    let missing = walk.assets.assets.load::<Animation>("missing.anim");
    let mut entity = walk.entity(Animator::new(missing));
    walk.play(&mut entity, Duration::from_millis(100));
    assert_eq!(entity.1.image, walk.standing);
    assert_eq!(entity.1.region, None);

    // An animation whose sheet is missing.
    walk.assets
        .write_animation("lost.anim", "lost.png", 1, 1, "Loop");
    let lost = walk.assets.load::<Animation>("lost.anim");
    let mut entity = walk.entity(Animator::new(lost));
    walk.play(&mut entity, Duration::from_millis(100));
    // The handle the animator asked for: asking again gives the same one.
    let lost_sheet = walk.assets.assets.load::<Image>("lost.png");
    walk.assets.wait("lost.png fails", |assets| {
        assets.state(lost_sheet) == LoadState::Failed
    });
    walk.play(&mut entity, Duration::from_millis(100));
    assert_eq!(entity.1.image, walk.standing);
    assert_eq!(entity.1.region, None);
    assert_eq!(entity.0.time(), Duration::ZERO);

    // Then switched to a loaded animation: the frame is shown at once.
    entity.0.play(walk.walk);
    walk.play(&mut entity, Duration::ZERO);
    assert_eq!(entity.1.image, walk.sheet);
}

#[test]
fn reloaded_animation_shows_its_new_sheet() {
    let mut walk = Hero::new();
    walk.assets.write_image("run.png", 12, 16);
    let run_sheet = walk.assets.load::<Image>("run.png");
    let mut entity = walk.entity(Animator::new(walk.walk));
    walk.play(&mut entity, Duration::ZERO);
    assert_eq!(entity.1.image, walk.sheet);

    walk.assets
        .write_animation("walk.anim", "run.png", 3, 4, "Loop");
    let animation = walk.walk;
    walk.assets.wait("walk.anim reloads", |assets| {
        assets
            .reloaded::<Animation>()
            .any(|reloaded| reloaded == animation)
    });
    walk.play(&mut entity, Duration::ZERO);
    assert_eq!(entity.1.image, run_sheet);
}

#[test]
fn animators_of_a_world_are_played() {
    let mut walk = Hero::new();
    let mut world = World::new();
    let entity = world.spawn((
        Animator::new(walk.walk),
        Sprite::new(walk.standing, WorldPos::ZERO),
    ));
    play_animations(
        world.query::<(&mut Animator, &mut Sprite)>(),
        &mut walk.assets.assets,
        Duration::from_millis(100),
    );
    let sprite = world.get::<Sprite>(entity).unwrap();
    assert_eq!(sprite.image, walk.sheet);
    assert_eq!(sprite.region, Some(cell(1, 0)));
}

/// The walk of [`Hero`] with a depth sheet: `deep_walk.anim`, of the sheet `walk.png` and of the
/// depth sheet `walk_depth.png`, and `standing_depth.png`, the depth map the game gives the
/// sprites.
struct DeepHero {
    hero: Hero,
    deep_walk: Handle<Animation>,
    depth_sheet: Handle<DepthMap>,
    standing_depth: Handle<DepthMap>,
}

impl DeepHero {
    fn new() -> Self {
        let mut hero = Hero::new();
        hero.assets
            .write_depth_map("walk_depth.png", 12, 16, DEPTH_MAP_ZERO + 1);
        hero.assets
            .write_depth_map("standing_depth.png", 4, 4, DEPTH_MAP_ZERO);
        hero.assets.write_animation_with_depth(
            "deep_walk.anim",
            "walk.png",
            Some("walk_depth.png"),
            3,
            4,
            "Loop",
        );
        let deep_walk = hero.assets.load("deep_walk.anim");
        let depth_sheet = hero.assets.load("walk_depth.png");
        let standing_depth = hero.assets.load("standing_depth.png");
        Self {
            hero,
            deep_walk,
            depth_sheet,
            standing_depth,
        }
    }

    /// A sprite of the standing image and its depth map, animated by `animator`.
    fn entity(&self, animator: Animator) -> (Animator, Sprite) {
        let (animator, sprite) = self.hero.entity(animator);
        (animator, sprite.with_depth_map(self.standing_depth))
    }
}

#[test]
fn depth_sheet_gives_the_depths_of_the_frame_shown() {
    let mut deep = DeepHero::new();
    let mut entity = deep.entity(Animator::new(deep.deep_walk).with_facing(Vec2::new(0.0, 2.0)));
    deep.hero.play(&mut entity, Duration::from_millis(150));
    // The region of the sprite is the frame shown, in the direction faced, of both sheets.
    assert_eq!(entity.1.image, deep.hero.sheet);
    assert_eq!(entity.1.depth_map, Some(deep.depth_sheet));
    assert_eq!(entity.1.region, Some(cell(1, 1)));

    entity.0.facing = Vec2::new(-1.0, 0.0);
    deep.hero.play(&mut entity, Duration::from_millis(100));
    assert_eq!(entity.1.depth_map, Some(deep.depth_sheet));
    assert_eq!(entity.1.region, Some(cell(2, 2)));
}

#[test]
fn animation_without_depth_sheet_leaves_the_depth_map_of_the_game() {
    let mut deep = DeepHero::new();
    let mut entity = deep.entity(Animator::new(deep.hero.walk));
    deep.hero.play(&mut entity, Duration::from_millis(150));
    assert_eq!(entity.1.image, deep.hero.sheet);
    assert_eq!(entity.1.depth_map, Some(deep.standing_depth));

    // Given back after an animation with a depth sheet.
    entity.0.play(deep.deep_walk);
    deep.hero.play(&mut entity, Duration::ZERO);
    assert_eq!(entity.1.depth_map, Some(deep.depth_sheet));
    entity.0.play(deep.hero.walk);
    deep.hero.play(&mut entity, Duration::ZERO);
    assert_eq!(entity.1.depth_map, Some(deep.standing_depth));

    // A sprite the game gave no depth map gets none back.
    let mut entity = deep.hero.entity(Animator::new(deep.deep_walk));
    deep.hero.play(&mut entity, Duration::ZERO);
    assert_eq!(entity.1.depth_map, Some(deep.depth_sheet));
    entity.0.play(deep.hero.walk);
    deep.hero.play(&mut entity, Duration::ZERO);
    assert_eq!(entity.1.depth_map, None);
}

#[test]
fn sprite_is_left_as_it_is_until_the_depth_sheet_loads() {
    let mut deep = DeepHero::new();
    deep.hero.assets.write_animation_with_depth(
        "shallow.anim",
        "walk.png",
        Some("lost_depth.png"),
        3,
        4,
        "Loop",
    );
    let shallow = deep.hero.assets.load::<Animation>("shallow.anim");
    let mut entity = deep.entity(Animator::new(shallow));
    deep.hero.play(&mut entity, Duration::from_millis(100));
    // The handle the animator asked for: asking again gives the same one.
    let lost = deep.hero.assets.assets.load::<DepthMap>("lost_depth.png");
    deep.hero.assets.wait("lost_depth.png fails", |assets| {
        assets.state(lost) == LoadState::Failed
    });
    deep.hero.play(&mut entity, Duration::from_millis(100));
    assert_eq!(entity.1.image, deep.hero.standing);
    assert_eq!(entity.1.region, None);
    assert_eq!(entity.1.depth_map, Some(deep.standing_depth));
    assert_eq!(entity.0.time(), Duration::ZERO);

    // Switching from a depth sheet to an animation whose depth sheet is not loaded keeps the
    // frame and the depths shown.
    entity.0.play(deep.deep_walk);
    deep.hero.play(&mut entity, Duration::from_millis(150));
    entity.0.play(shallow);
    deep.hero.play(&mut entity, Duration::from_millis(100));
    assert_eq!(entity.1.depth_map, Some(deep.depth_sheet));
    assert_eq!(entity.1.region, Some(cell(1, 0)));
}

#[test]
fn reloaded_animation_and_depth_sheet_show_their_new_depths() {
    let mut deep = DeepHero::new();
    let mut entity = deep.entity(Animator::new(deep.hero.walk));
    deep.hero.play(&mut entity, Duration::ZERO);
    assert_eq!(entity.1.depth_map, Some(deep.standing_depth));

    let walk = deep.hero.walk;
    let reload = |deep: &mut DeepHero, depth_sheet| {
        deep.hero.assets.write_animation_with_depth(
            "walk.anim",
            "walk.png",
            depth_sheet,
            3,
            4,
            "Loop",
        );
        // Waits for the version written, rather than the reload of an earlier write.
        deep.hero.assets.wait("walk.anim reloads", |assets| {
            assets
                .reloaded::<Animation>()
                .any(|reloaded| reloaded == walk)
                && assets.get(walk).unwrap().depth_sheet() == depth_sheet.map(Path::new)
        });
    };
    reload(&mut deep, Some("walk_depth.png"));
    deep.hero.play(&mut entity, Duration::ZERO);
    assert_eq!(entity.1.depth_map, Some(deep.depth_sheet));
    reload(&mut deep, None);
    deep.hero.play(&mut entity, Duration::ZERO);
    assert_eq!(entity.1.depth_map, Some(deep.standing_depth));

    // The depth sheet itself reloads, as any depth map, under the same handle.
    entity.0.play(deep.deep_walk);
    deep.hero.play(&mut entity, Duration::ZERO);
    deep.hero
        .assets
        .write_depth_map("walk_depth.png", 12, 16, DEPTH_MAP_ZERO + 2);
    let depth_sheet = deep.depth_sheet;
    deep.hero.assets.wait("walk_depth.png reloads", |assets| {
        assets
            .get(depth_sheet)
            .is_some_and(|map| map.samples()[0] == DEPTH_MAP_ZERO + 2)
    });
    deep.hero.play(&mut entity, Duration::ZERO);
    assert_eq!(entity.1.depth_map, Some(depth_sheet));
}

fn animator_types() -> TypeRegistry {
    let mut types = TypeRegistry::new();
    types
        .register_component::<Animator>()
        .register_component::<Sprite>();
    types
}

/// The animator of the only entity of `world`.
fn only_animator(world: &mut World) -> Animator {
    let animators: Vec<Animator> = world.query::<&Animator>().cloned().collect();
    let [animator] = &animators[..] else {
        panic!("one animator is read, not {}", animators.len());
    };
    animator.clone()
}

#[test]
fn animators_go_through_both_formats_and_play_from_the_start() {
    let mut walk = Hero::new();
    let mut animator = Animator::new(walk.walk).with_facing(Vec2::new(0.0, -1.0));
    animator.speed = 2.0;
    let mut entity = walk.entity(animator.clone());
    walk.play(&mut entity, Duration::from_millis(250));
    assert_ne!(entity.0.frame(), 0, "the animator played");
    let mut world = World::new();
    world.spawn(entity);

    let text = walk.assets.assets.writing(|| world.to_text()).unwrap();
    assert!(text.contains(r#""animator": ("#), "{text}");
    assert!(text.contains(r#"animation: "walk.anim""#), "{text}");
    let mut copy = World::new();
    walk.assets
        .assets
        .reading(|| copy.read_text(&text, &animator_types()))
        .unwrap();
    assert_eq!(only_animator(&mut copy), animator, "{text}");

    let bytes = walk.assets.assets.writing(|| world.to_binary()).unwrap();
    let mut copy = World::new();
    walk.assets
        .assets
        .reading(|| copy.read_binary(&bytes, &animator_types()))
        .unwrap();
    assert_eq!(only_animator(&mut copy), animator);
}

#[test]
fn animators_showing_a_depth_sheet_go_through_both_formats_with_the_depth_map_of_the_game() {
    let mut deep = DeepHero::new();
    let mut entity = deep.entity(Animator::new(deep.deep_walk));
    deep.hero.play(&mut entity, Duration::from_millis(150));
    assert_eq!(entity.1.depth_map, Some(deep.depth_sheet));
    let mut world = World::new();
    world.spawn(entity);

    let text = deep.hero.assets.assets.writing(|| world.to_text()).unwrap();
    assert!(text.contains(r#"animation: "deep_walk.anim""#), "{text}");
    assert!(
        text.contains(r#"game_depth_map: Kept(Some("standing_depth.png"))"#),
        "{text}"
    );
    assert!(
        text.contains(r#"depth_map: Some("walk_depth.png")"#),
        "{text}"
    );
    let bytes = deep
        .hero
        .assets
        .assets
        .writing(|| world.to_binary())
        .unwrap();
    let mut text_copy = World::new();
    deep.hero
        .assets
        .assets
        .reading(|| text_copy.read_text(&text, &animator_types()))
        .unwrap();
    let mut binary_copy = World::new();
    deep.hero
        .assets
        .assets
        .reading(|| binary_copy.read_binary(&bytes, &animator_types()))
        .unwrap();
    for mut copy in [text_copy, binary_copy] {
        // Switched to an animation without a depth sheet, the sprite read gets back the depth map
        // of the game.
        let mut entities: Vec<(Animator, Sprite)> = copy
            .query::<(&Animator, &Sprite)>()
            .map(|(animator, sprite)| (animator.clone(), *sprite))
            .collect();
        let [entity] = &mut entities[..] else {
            panic!("one entity is read, not {}", entities.len());
        };
        assert_eq!(entity.1.depth_map, Some(deep.depth_sheet));
        entity.0.play(deep.hero.walk);
        deep.hero.play(entity, Duration::ZERO);
        assert_eq!(entity.1.depth_map, Some(deep.standing_depth));
    }
}

#[test]
fn an_animator_read_with_only_its_animation_takes_the_defaults() {
    let mut walk = Hero::new();
    let text = r#"(entities: { 0: { "animator": (animation: "walk.anim") } })"#;
    let mut world = World::new();
    walk.assets
        .assets
        .reading(|| world.read_text(text, &animator_types()))
        .unwrap();
    assert_eq!(only_animator(&mut world), Animator::new(walk.walk));
}
