//! Tests of the animators: animation files and sprite sheets written to a temporary folder,
//! loaded by the assets, and played on sprites, and animators written to and read from the formats
//! of the ECS.

use std::sync::Arc;
use std::time::{Duration, Instant};

use fresnel_anim::{Animation, AnimationLoader, Animator, play_animations};
use fresnel_assets::{AssetConfig, Assets, Handle, Image, LoadState};
use fresnel_ecs::{TypeRegistry, World};
use fresnel_jobs::{JobConfig, JobSystem};
use fresnel_math::{Vec2, WorldPos};
use fresnel_render::{Region, Sprite};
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

    /// Writes an animation of `sheet`, of `frames` frames of 4×4 pixels and 100 ms for
    /// `directions` directions, played as `mode`, to `name`.
    fn write_animation(&self, name: &str, sheet: &str, frames: u32, directions: u32, mode: &str) {
        let text = format!(
            "(sheet: {sheet:?}, frame_size: (4, 4), directions: {directions}, frames: {frames}, \
             frame_duration_ms: {}, mode: {mode})",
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
