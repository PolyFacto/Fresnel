//! Tests of the loading of assets: handles, states, failures, kinds added by other crates, and
//! handles written to and read from the formats of the ECS.

mod common;

use std::io::ErrorKind;
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::str::Utf8Error;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use fresnel_assets::{
    Asset, AssetConfig, AssetLoader, Assets, Handle, Image, LoadError, LoadState,
};
use fresnel_ecs::{Component, SerialiseMode, TypeRegistry, World};
use fresnel_jobs::{JobConfig, JobSystem};
use serde::{Deserialize, Serialize};
use tempfile::TempDir;

use common::encode_rgba;

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 128];
/// How long a test waits for a load before it fails.
const LOAD_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a test sleeps between two calls to `update`.
const FRAME: Duration = Duration::from_millis(1);

/// A folder of assets, removed when the test ends, and the assets loaded from it.
struct Fixture {
    folder: TempDir,
    assets: Assets,
}

impl Fixture {
    fn new(worker_count: usize) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let jobs = Arc::new(JobSystem::new(JobConfig { worker_count }).unwrap());
        let assets = Assets::new(jobs, AssetConfig::new(folder.path())).unwrap();
        Self { folder, assets }
    }

    fn write(&self, path: impl AsRef<Path>, bytes: &[u8]) {
        let path = self.folder.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    /// Calls `update` until the asset of `handle` is no longer loading, and returns its state.
    fn wait<T: Asset>(&mut self, handle: Handle<T>) -> LoadState {
        let deadline = Instant::now() + LOAD_TIMEOUT;
        loop {
            self.assets.update();
            let state = self.assets.state(handle);
            if state != LoadState::Loading {
                return state;
            }
            assert!(Instant::now() < deadline, "the asset is still loading");
            thread::sleep(FRAME);
        }
    }
}

/// A kind of asset added by a test, as another crate would.
#[derive(Debug)]
struct Dialogue {
    lines: Vec<String>,
}
impl Asset for Dialogue {}

struct DialogueLoader;

impl AssetLoader for DialogueLoader {
    type Asset = Dialogue;
    type Error = Utf8Error;

    fn extensions(&self) -> &[&str] {
        &["dialogue", "dlg"]
    }

    fn load(&self, bytes: &[u8]) -> Result<Dialogue, Utf8Error> {
        Ok(Dialogue {
            lines: std::str::from_utf8(bytes)?
                .lines()
                .map(String::from)
                .collect(),
        })
    }
}

/// A loader that panics on every file.
struct PanickingLoader;

impl AssetLoader for PanickingLoader {
    type Asset = Dialogue;
    type Error = Utf8Error;

    fn extensions(&self) -> &[&str] {
        &["boom"]
    }

    fn load(&self, _bytes: &[u8]) -> Result<Dialogue, Utf8Error> {
        panic!("the loader panics");
    }
}

/// A component of a game that refers to an asset.
#[derive(Clone, Copy)]
struct Sprite {
    image: Handle<Image>,
}

/// A component of a game that refers to assets of two kinds, written to the formats of the ECS.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
struct Look {
    image: Handle<Image>,
    dialogue: Handle<Dialogue>,
}

impl Component for Look {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("look");
}

fn look_types() -> TypeRegistry {
    let mut types = TypeRegistry::new();
    types.register_component::<Look>();
    types
}

/// The `Look` of each entity of `world`, in the order of the entities.
fn looks(world: &mut World) -> Vec<Look> {
    let mut looks: Vec<(u32, Look)> = world
        .query::<(fresnel_ecs::Entity, &Look)>()
        .map(|(entity, look)| (entity.index(), *look))
        .collect();
    looks.sort_by_key(|(index, _)| *index);
    looks.into_iter().map(|(_, look)| look).collect()
}

#[test]
fn loads_an_image_in_the_background() {
    let mut fixture = Fixture::new(2);
    fixture.write(
        "sprites/hero.png",
        &encode_rgba(2, 1, &[RED, BLUE].concat()),
    );

    let hero = fixture.assets.load::<Image>("sprites/hero.png");
    // Nothing is stored before `update`.
    assert_eq!(fixture.assets.state(hero), LoadState::Loading);
    assert!(fixture.assets.get(hero).is_none());

    assert_eq!(fixture.wait(hero), LoadState::Loaded);
    let image = fixture.assets.get(hero).unwrap();
    assert_eq!((image.width(), image.height()), (2, 1));
    assert_eq!(image.pixels(), [RED, BLUE].concat());
    assert!(fixture.assets.error(hero).is_none());
}

#[test]
fn a_handle_gives_its_path() {
    let mut fixture = Fixture::new(1);
    let hero = fixture.assets.load::<Image>("sprites/hero.png");
    let missing = fixture.assets.load::<Image>("missing.png");
    assert_eq!(fixture.assets.path(hero), Path::new("sprites/hero.png"));
    assert_eq!(fixture.wait(missing), LoadState::Failed);
    assert_eq!(
        fixture.assets.path(missing),
        Path::new("missing.png"),
        "a failed asset keeps its path"
    );
}

#[test]
fn loads_without_workers() {
    let mut fixture = Fixture::new(0);
    fixture.write("hero.png", &encode_rgba(1, 1, &RED));

    let hero = fixture.assets.load::<Image>("hero.png");
    assert_eq!(fixture.wait(hero), LoadState::Loaded);
}

#[test]
fn loads_many_assets_at_once() {
    const COUNT: u8 = 32;
    let mut fixture = Fixture::new(3);
    for value in 0..COUNT {
        fixture.write(format!("{value}.png"), &encode_rgba(1, 1, &[value; 4]));
    }

    let handles: Vec<Handle<Image>> = (0..COUNT)
        .map(|value| fixture.assets.load(format!("{value}.png")))
        .collect();
    for (value, &handle) in (0..COUNT).zip(&handles) {
        assert_eq!(fixture.wait(handle), LoadState::Loaded);
        assert_eq!(fixture.assets.get(handle).unwrap().pixels(), [value; 4]);
    }
}

#[test]
fn the_same_file_gives_the_same_handle() {
    let mut fixture = Fixture::new(1);
    fixture.write("a.png", &encode_rgba(1, 1, &RED));
    fixture.write("b.png", &encode_rgba(1, 1, &BLUE));

    let first = fixture.assets.load::<Image>("a.png");
    let second = fixture.assets.load::<Image>("a.png");
    let other = fixture.assets.load::<Image>("b.png");
    assert_eq!(first, second);
    assert_ne!(first, other);

    assert_eq!(fixture.wait(first), LoadState::Loaded);
    // Asking again once it is loaded gives the loaded asset at once.
    let again = fixture.assets.load::<Image>("a.png");
    assert_eq!(again, first);
    assert_eq!(fixture.assets.state(again), LoadState::Loaded);
}

#[test]
fn handles_are_copied_into_components() {
    let mut fixture = Fixture::new(1);
    fixture.write("hero.png", &encode_rgba(1, 1, &RED));

    let sprite = Sprite {
        image: fixture.assets.load("hero.png"),
    };
    let copies = [sprite; 3];
    assert_eq!(fixture.wait(sprite.image), LoadState::Loaded);
    for copy in copies {
        assert_eq!(fixture.assets.get(copy.image).unwrap().pixels(), RED);
    }
}

#[test]
fn a_missing_file_fails() {
    let mut fixture = Fixture::new(1);

    let missing = fixture.assets.load::<Image>("missing.png");
    assert_eq!(fixture.wait(missing), LoadState::Failed);
    assert!(fixture.assets.get(missing).is_none());
    match fixture.assets.error(missing) {
        Some(LoadError::Read(error)) => assert_eq!(error.kind(), ErrorKind::NotFound),
        other => panic!("expected a read error, got {other:?}"),
    }
}

#[test]
fn a_corrupted_file_fails() {
    let mut fixture = Fixture::new(1);
    let mut bytes = encode_rgba(1, 1, &RED);
    bytes.truncate(bytes.len() / 2);
    fixture.write("broken.png", &bytes);

    let broken = fixture.assets.load::<Image>("broken.png");
    assert_eq!(fixture.wait(broken), LoadState::Failed);
    assert!(matches!(
        fixture.assets.error(broken),
        Some(LoadError::Decode(_))
    ));
}

#[test]
fn an_unknown_extension_fails_at_once() {
    let mut fixture = Fixture::new(1);
    fixture.write("notes.TXT", b"hello");

    let notes = fixture.assets.load::<Image>("notes.TXT");
    assert_eq!(fixture.assets.state(notes), LoadState::Failed);
    match fixture.assets.error(notes) {
        Some(LoadError::NoLoader { extension }) => assert_eq!(extension, "txt"),
        other => panic!("expected no loader, got {other:?}"),
    }
}

#[test]
fn extensions_are_matched_without_regard_to_case() {
    let mut fixture = Fixture::new(1);
    fixture.write("HERO.PNG", &encode_rgba(1, 1, &RED));

    let hero = fixture.assets.load::<Image>("HERO.PNG");
    assert_eq!(fixture.wait(hero), LoadState::Loaded);
}

#[test]
fn other_crates_add_kinds_of_assets() {
    let mut fixture = Fixture::new(1);
    fixture.assets.register_loader(DialogueLoader);
    fixture.write("intro.dialogue", b"Hello.\nWelcome.");
    fixture.write("outro.dlg", b"Goodbye.");

    let intro = fixture.assets.load::<Dialogue>("intro.dialogue");
    let outro = fixture.assets.load::<Dialogue>("outro.dlg");
    assert_eq!(fixture.wait(intro), LoadState::Loaded);
    assert_eq!(fixture.wait(outro), LoadState::Loaded);
    assert_eq!(
        fixture.assets.get(intro).unwrap().lines,
        ["Hello.", "Welcome."]
    );
    assert_eq!(fixture.assets.get(outro).unwrap().lines, ["Goodbye."]);
}

#[test]
fn the_same_file_as_two_types_gives_two_handles() {
    let mut fixture = Fixture::new(1);
    fixture.assets.register_loader(DialogueLoader);
    fixture.write("hero.png", &encode_rgba(1, 1, &RED));

    let image = fixture.assets.load::<Image>("hero.png");
    let text = fixture.assets.load::<Dialogue>("hero.png");
    assert_ne!(image.index(), text.index());
    assert_eq!(fixture.wait(image), LoadState::Loaded);
    // No loader of `Dialogue` reads PNG files.
    assert!(matches!(
        fixture.assets.error(text),
        Some(LoadError::NoLoader { .. })
    ));
}

#[test]
fn a_panicking_loader_fails_and_loading_goes_on() {
    let mut fixture = Fixture::new(1);
    fixture.assets.register_loader(PanickingLoader);
    fixture.write("bad.boom", b"");
    fixture.write("hero.png", &encode_rgba(1, 1, &RED));

    let bad = fixture.assets.load::<Dialogue>("bad.boom");
    assert_eq!(fixture.wait(bad), LoadState::Failed);
    assert!(matches!(
        fixture.assets.error(bad),
        Some(LoadError::Panicked)
    ));

    let hero = fixture.assets.load::<Image>("hero.png");
    assert_eq!(fixture.wait(hero), LoadState::Loaded);
}

#[test]
fn dropping_the_assets_while_loading_returns() {
    let fixture = Fixture::new(1);
    fixture.write("hero.png", &encode_rgba(1, 1, &RED));
    let Fixture { folder, mut assets } = fixture;

    for index in 0..64 {
        assets.load::<Image>(format!("hero{index}.png"));
    }
    assets.load::<Image>("hero.png");
    drop(assets);
    drop(folder);
}

#[test]
fn assets_and_handles_are_shared_between_threads() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Assets>();
    assert_send_sync::<Handle<Image>>();
}

#[test]
#[cfg(not(feature = "hot_reload"))]
fn without_the_feature_nothing_is_reloaded() {
    let mut fixture = Fixture::new(1);
    fixture.write("hero.png", &encode_rgba(1, 1, &RED));

    let hero = fixture.assets.load::<Image>("hero.png");
    assert_eq!(fixture.wait(hero), LoadState::Loaded);
    assert!(!fixture.assets.hot_reload());
    assert_eq!(fixture.assets.reloaded::<Image>().count(), 0);
}

#[test]
fn handles_are_written_as_the_paths_of_their_assets() {
    let mut fixture = Fixture::new(1);
    fixture.assets.register_loader(DialogueLoader);
    let look = Look {
        image: fixture.assets.load("sprites/hero.png"),
        dialogue: fixture.assets.load("talk/hello.dlg"),
    };
    let mut world = World::new();
    world.spawn(look);

    let text = fixture.assets.writing(|| world.to_text()).unwrap();
    assert!(text.contains(r#"image: "sprites/hero.png""#), "{text}");
    assert!(text.contains(r#"dialogue: "talk/hello.dlg""#), "{text}");

    let mut copy = World::new();
    fixture
        .assets
        .reading(|| copy.read_text(&text, &look_types()))
        .unwrap();
    assert_eq!(
        looks(&mut copy),
        [look],
        "the same paths give the same handles"
    );
}

#[test]
fn handles_go_through_the_binary_format() {
    let mut fixture = Fixture::new(1);
    fixture.assets.register_loader(DialogueLoader);
    let look = Look {
        image: fixture.assets.load("hero.png"),
        dialogue: fixture.assets.load("hello.dlg"),
    };
    let mut world = World::new();
    world.spawn(look);

    let bytes = fixture.assets.writing(|| world.to_binary()).unwrap();
    let mut copy = World::new();
    fixture
        .assets
        .reading(|| copy.read_binary(&bytes, &look_types()))
        .unwrap();
    assert_eq!(looks(&mut copy), [look]);
}

#[test]
fn reading_a_path_loads_its_asset() {
    let mut fixture = Fixture::new(2);
    fixture.assets.register_loader(DialogueLoader);
    fixture.write("hero.png", &encode_rgba(1, 1, &RED));
    fixture.write("hello.dlg", b"hello\nworld");
    let text = r#"(
        entities: {
            0: { "look": (image: "hero.png", dialogue: "hello.dlg") },
            1: { "look": (image: "hero.png", dialogue: "hero.png") },
        },
    )"#;

    let mut world = World::new();
    fixture
        .assets
        .reading(|| world.read_text(text, &look_types()))
        .unwrap();
    let [first, second] = looks(&mut world)[..] else {
        panic!("two entities are read");
    };

    assert_eq!(
        first.image, second.image,
        "a path read twice is asked for once"
    );
    assert_eq!(first.image, fixture.assets.load::<Image>("hero.png"));
    assert_eq!(first.dialogue, fixture.assets.load::<Dialogue>("hello.dlg"));
    assert_eq!(fixture.wait(first.image), LoadState::Loaded);
    assert_eq!(fixture.wait(first.dialogue), LoadState::Loaded);
    assert_eq!(
        fixture.assets.get(first.dialogue).unwrap().lines,
        ["hello", "world"]
    );
    // The same path as another type of asset is another asset, with no loader for it here.
    assert_ne!(second.dialogue.index(), first.image.index());
    assert_eq!(fixture.wait(second.dialogue), LoadState::Failed);
}

#[test]
fn handles_are_only_written_and_read_by_an_assets() {
    let mut fixture = Fixture::new(1);
    let look = Look {
        image: fixture.assets.load("hero.png"),
        dialogue: fixture.assets.load("hello.dlg"),
    };
    let mut world = World::new();
    world.spawn(look);

    let error = world.to_text().unwrap_err();
    assert!(error.to_string().contains("Assets::writing"), "{error}");
    let text = fixture.assets.writing(|| world.to_text()).unwrap();
    let error = World::new().read_text(&text, &look_types()).unwrap_err();
    assert!(error.to_string().contains("Assets::reading"), "{error}");
}

#[test]
fn a_handle_out_of_the_assets_writing_is_not_written() {
    let mut fixture = Fixture::new(1);
    // Another `Assets`, which holds no asset at the indices of the handles.
    let other = Fixture::new(1);
    let mut world = World::new();
    world.spawn(Look {
        image: fixture.assets.load("hero.png"),
        dialogue: fixture.assets.load("hello.dlg"),
    });

    let error = other.assets.writing(|| world.to_text()).unwrap_err();
    assert!(error.to_string().contains("no asset"), "{error}");
}

#[test]
fn a_read_that_panics_keeps_the_handles() {
    let mut fixture = Fixture::new(1);
    fixture.write("hero.png", &encode_rgba(1, 1, &RED));
    let first = fixture.assets.load::<Image>("first.png");
    let text = r#"(entities: { 0: { "look": (image: "hero.png", dialogue: "hello.dlg") } })"#;

    let mut world = World::new();
    let read = panic::catch_unwind(AssertUnwindSafe(|| {
        fixture.assets.reading(|| {
            world.read_text(text, &look_types()).unwrap();
            panic!("the read panics");
        });
    }));
    assert!(read.is_err());

    assert_eq!(fixture.assets.load::<Image>("first.png"), first);
    let [look] = looks(&mut world)[..] else {
        panic!("the entity is read before the panic");
    };
    assert_eq!(fixture.assets.load::<Image>("hero.png"), look.image);
    assert_eq!(fixture.wait(look.image), LoadState::Loaded);
}

#[test]
fn an_assets_reads_alone_on_its_thread() {
    let mut fixture = Fixture::new(1);
    let other = Fixture::new(1);
    let hero = fixture.assets.load::<Image>("hero.png");

    let nested = panic::catch_unwind(AssertUnwindSafe(|| {
        other.assets.writing(|| fixture.assets.reading(|| ()));
    }));
    assert!(nested.is_err());

    assert_eq!(
        fixture.assets.load::<Image>("hero.png"),
        hero,
        "the handles are kept"
    );
    let mut world = World::new();
    world.spawn(Look {
        image: hero,
        dialogue: fixture.assets.load("hello.dlg"),
    });
    assert!(
        fixture.assets.writing(|| world.to_text()).is_ok(),
        "the thread writes again once the panic is over"
    );
}
