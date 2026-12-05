//! Demo of the Fresnel engine: an animated character walks, jumps and collides with walls and
//! crates, in a room loaded from a scene file, with sound.
//!
//! Run it with `cargo run -p scene_walk`, as described in `docs/engine/procedures/engine.md`:
//!
//! - `WASD`, the arrows, the left stick or the D-pad move the character, in the direction they
//!   point on the screen;
//! - `Space` or the south button of a controller (`A`, `Cross`) jumps, onto the crates too;
//! - `F1` or the back button of a controller shows and hides the shapes of the physics, in the
//!   development builds;
//! - `Escape`, the start button of a controller, or the close button quits.
//!
//! The room is the scene `levels/room.scene` of the `assets` folder of the demo, which includes
//! the groups of `groups/`: the floor, the walls and the crates. The scene holds what the
//! simulation needs, the positions and the bodies of the physics, and what each entity looks
//! like, its `look`: the demo gives each entity its sprite once the scene is spawned. With the
//! `hot_reload` feature, editing a scene file spawns the room again. The log file is written to
//! the `fresnel_scene_walk` folder of the temporary folder of the system.

use fresnel_engine::math::ScreenPos;
use fresnel_engine::prelude::*;
use fresnel_engine::serde::{Deserialize, Serialize};

/// Tiles of 128×64 reference pixels, and 64 pixels per unit of height, as in the images.
const TILE_SIZE_PX: Vec2 = Vec2::new(128.0, 64.0);
const HEIGHT_PX_PER_UNIT: f32 = 64.0;
/// The scene of the room, relative to the `assets` folder.
const ROOM_SCENE: &str = "levels/room.scene";
/// The speed of the character, in tiles per second.
const WALK_SPEED_TILES_PER_S: f32 = 3.5;
/// The vertical speed of a jump, in tiles per second: about 1.35 tiles high with the default
/// gravity, enough to jump onto a crate one tile high.
const JUMP_SPEED_TILES_PER_S: f32 = 9.0;
/// The size of a frame of the sprite sheets of the character, in pixels.
const HERO_FRAME_SIZE_PX: (u32, u32) = (96, 128);
/// The frames of the walk where a foot touches the ground, and a step is heard.
const STEP_FRAMES: [u32; 2] = [0, 4];
/// The point of a frame of the character placed on its position: the middle of its feet, 120
/// pixels down the 128 of the frame. A foot that steps towards the screen goes below it.
const FEET_ANCHOR: Vec2 = Vec2::new(0.5, 0.9375);
/// The point of the image of a wall, 192 pixels high, placed on the centre of its tile: the
/// centre of its base, 32 pixels above its bottom corner. The pixels below it are behind the
/// floor of its tile: the room has no floor tile under its walls and crates.
const WALL_ANCHOR: Vec2 = Vec2::new(0.5, 160.0 / 192.0);
/// The point of the image of the sides of a crate, 128 pixels high, placed on the centre of its
/// tile: the centre of its base, 32 pixels above its bottom corner, as for the walls.
const CRATE_SIDES_ANCHOR: Vec2 = Vec2::new(0.5, 96.0 / 128.0);
/// sRGB colour of the background.
const CLEAR_COLOR: [u8; 3] = [24, 28, 36];

/// The character the player moves, written `"hero": ()` in a scene.
#[derive(Clone, Serialize, Deserialize)]
#[serde(crate = "fresnel_engine::serde")]
struct Hero;
impl Component for Hero {
    const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::CLONE;
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("hero");
}

/// What an entity of the scene looks like, written `"look": Wall` in a scene: the demo gives it
/// the sprite of its look once the scene is spawned.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(crate = "fresnel_engine::serde")]
enum Look {
    /// The character, animated.
    Hero,
    /// A tile of the floor, lying on the ground.
    Floor,
    /// A block of wall, one tile wide and two high.
    Wall,
    /// The sides of a crate, one tile wide and high.
    CrateSides,
    /// The top of a crate, lying on it, where the character stands.
    CrateLid,
}
impl Component for Look {
    const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::CLONE;
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("look");
}

/// What the sounds of the character saw of it at the previous frame: the presentation, outside
/// of the scene.
#[derive(Clone, Copy)]
struct Footing {
    /// Whether it was in the air (see [`is_airborne`]).
    airborne: bool,
    /// The animation it played.
    animation: Handle<Animation>,
    /// The frame of that animation it showed.
    frame: u32,
}
impl Component for Footing {}

/// The actions of the demo, and the world directions of the screen they point to.
struct Controls {
    movement: Axis2dAction,
    jump: ButtonAction,
    quit: ButtonAction,
    /// The direction of the ground plane that goes right on the screen, one tile long.
    screen_right: Vec2,
    /// The direction of the ground plane that goes down on the screen, one tile long.
    screen_down: Vec2,
}
impl Resource for Controls {}

/// The images and the animations of the demo.
struct Art {
    floor: Handle<Image>,
    wall: Handle<Image>,
    crate_sides: Handle<Image>,
    crate_lid: Handle<Image>,
    /// The sheet of the animation `idle`, whose first frame the character shows until its
    /// animations are loaded.
    hero_idle_sheet: Handle<Image>,
    idle: Handle<Animation>,
    walk: Handle<Animation>,
    jump: Handle<Animation>,
}
impl Resource for Art {}

/// The sounds of the character.
struct Sounds {
    step: Handle<Sound>,
    jump: Handle<Sound>,
    land: Handle<Sound>,
}
impl Resource for Sounds {}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    demo_app().run()?;
    Ok(())
}

/// The app of the demo: its settings, the types of its scene, its setup and its systems.
fn demo_app() -> App {
    let projection = IsoProjection::new(TILE_SIZE_PX, HEIGHT_PX_PER_UNIT);
    let mut config = AppConfig::new("scene_walk", env!("CARGO_PKG_VERSION"), projection);
    config.log.directory = std::env::temp_dir().join("fresnel_scene_walk");
    // The debug messages of wgpu would hide those of the demo.
    config.log.max_level = fresnel_engine::log::LevelFilter::Info;
    config.assets.root = concat!(env!("CARGO_MANIFEST_DIR"), "/assets").into();
    config.render.clear_color = CLEAR_COLOR;

    App::new(config)
        .register_component::<Hero>()
        .register_component::<Look>()
        .setup(move |setup| set_up(setup, projection))
        .add_tick_system(move_hero)
        .add_frame_system(dress_entities)
        .add_frame_system(animate_hero)
        .add_frame_system(play_hero_sounds)
        .add_frame_system(follow_hero)
        .add_frame_system(quit_on_request)
}

/// Declares the actions, loads the images, the animations and the sounds, and spawns the camera
/// and the room.
fn set_up(setup: &mut Setup<'_>, projection: IsoProjection) {
    let input = &mut *setup.input;
    let movement = input.add_axis_2d("move");
    input.bind(movement, Axis2dBinding::WASD);
    input.bind(movement, Axis2dBinding::ARROWS);
    input.bind(movement, Stick::Left);
    input.bind(
        movement,
        Axis2dBinding::Buttons {
            up: GamepadButton::DPadUp.into(),
            down: GamepadButton::DPadDown.into(),
            left: GamepadButton::DPadLeft.into(),
            right: GamepadButton::DPadRight.into(),
        },
    );
    let jump = input.add_button("jump");
    input.bind(jump, Key::Space);
    input.bind(jump, GamepadButton::South);
    let quit = input.add_button("quit");
    input.bind(quit, Key::Escape);
    input.bind(quit, GamepadButton::Start);
    // Declared by the engine in the development builds only.
    if let Some(toggle) = input.find::<ButtonAction>(fresnel_engine::debug::TOGGLE_ACTION) {
        input.bind(toggle, GamepadButton::Back);
    }

    let origin = projection.to_world(ScreenPos::new(0.0, 0.0), 0.0);
    let screen_direction = |x, y| {
        (projection.to_world(ScreenPos::new(x, y), 0.0) - origin)
            .truncate()
            .normalize()
    };
    setup.world.insert_resource(Controls {
        movement,
        jump,
        quit,
        screen_right: screen_direction(1.0, 0.0),
        screen_down: screen_direction(0.0, 1.0),
    });

    let assets = &mut *setup.assets;
    setup.world.insert_resource(Art {
        floor: assets.load("images/floor.png"),
        wall: assets.load("images/wall.png"),
        crate_sides: assets.load("images/crate_sides.png"),
        crate_lid: assets.load("images/crate_lid.png"),
        hero_idle_sheet: assets.load("images/hero_idle.png"),
        idle: assets.load("anims/hero_idle.anim"),
        walk: assets.load("anims/hero_walk.anim"),
        jump: assets.load("anims/hero_jump.anim"),
    });
    setup.world.insert_resource(Sounds {
        step: assets.load("sounds/step.wav"),
        jump: assets.load("sounds/jump.wav"),
        land: assets.load("sounds/land.wav"),
    });

    // The camera stays out of the scene: it follows the character, whichever spawn of the room
    // it belongs to.
    setup.world.spawn(Camera::new(WorldPos::ZERO));
    setup.scenes.spawn(assets.load::<Scene>(ROOM_SCENE));
}

/// Moves the character in the direction the player points on the screen, and makes it jump.
fn move_hero(
    mut heroes: Query<(&mut Velocity, &mut Gravity, &Hero)>,
    actions: Res<Actions>,
    controls: Res<Controls>,
) {
    let actions = actions.tick();
    let direction = actions.axis_2d(controls.movement);
    let velocity = (controls.screen_right * direction.x + controls.screen_down * direction.y)
        * WALK_SPEED_TILES_PER_S;
    let jump = actions.just_pressed(controls.jump);
    for (hero_velocity, gravity, _) in &mut heroes {
        hero_velocity.0 = velocity;
        if jump {
            gravity.jump(JUMP_SPEED_TILES_PER_S);
        }
    }
}

/// Gives the entities of the scene the sprite of their look, once spawned: the character also
/// gets its animations and the ears of the player.
fn dress_entities(world: &mut World) {
    // Counted first, so that the frames with nothing to dress, all of them but those that spawn
    // the scene, allocate nothing.
    let looks = world.query::<&Look>().count();
    let dressed = world.query::<(&Look, &Sprite)>().count();
    if looks == dressed {
        return;
    }
    let entities: Vec<(Entity, Look, WorldPos)> = world
        .query::<(Entity, &Look, &Position)>()
        .map(|(entity, look, position)| (entity, *look, position.current))
        .collect();
    for (entity, look, position) in entities {
        if world.get::<Sprite>(entity).is_some() {
            continue;
        }
        let art = world
            .resource::<Art>()
            .expect("the setup inserts the art of the demo");
        let sprite = match look {
            Look::Hero => Sprite::new(art.hero_idle_sheet, position)
                .with_region(Region::new(
                    0,
                    0,
                    HERO_FRAME_SIZE_PX.0,
                    HERO_FRAME_SIZE_PX.1,
                ))
                .with_anchor(FEET_ANCHOR),
            Look::Floor => Sprite::new(art.floor, position).with_orientation(Orientation::Flat),
            Look::Wall => Sprite::new(art.wall, position).with_anchor(WALL_ANCHOR),
            Look::CrateSides => {
                Sprite::new(art.crate_sides, position).with_anchor(CRATE_SIDES_ANCHOR)
            }
            Look::CrateLid => {
                Sprite::new(art.crate_lid, position).with_orientation(Orientation::Flat)
            }
        };
        let idle = art.idle;
        world.insert(entity, sprite);
        if look == Look::Hero {
            world.insert(entity, Animator::new(idle));
            world.insert(
                entity,
                Footing {
                    airborne: false,
                    animation: idle,
                    frame: 0,
                },
            );
            world
                .resource_mut::<Audio>()
                .expect("the engine keeps the audio in the world")
                .set_listener(Some(entity));
        }
    }
}

/// Plays the animation of what the character does, turned the way it walks.
fn animate_hero(mut heroes: Query<(&mut Animator, &Velocity, &Gravity, &Hero)>, art: Res<Art>) {
    for (animator, velocity, gravity, _) in &mut heroes {
        let animation = if is_airborne(*gravity) {
            art.jump
        } else if velocity.0 == Vec2::ZERO {
            art.idle
        } else {
            art.walk
        };
        animator.play(animation);
        animator.facing = velocity.0;
    }
}

/// Whether the character is in the air: off the ground, and rising or falling. A character
/// just spawned is off the ground until the next tick lands it, without moving: it stands.
fn is_airborne(gravity: Gravity) -> bool {
    !gravity.on_ground() && gravity.speed.abs() > 0.0
}

/// Plays the steps of the walk, the jumps and the landings of the character, on it.
///
/// It runs before the engine animates the sprites: it sees the frame the previous frame showed,
/// and a step is heard one frame late at most.
fn play_hero_sounds(
    mut heroes: Query<(Entity, &Animator, &Gravity, &mut Footing)>,
    mut audio: ResMut<Audio>,
    art: Res<Art>,
    sounds: Res<Sounds>,
) {
    for (hero, animator, gravity, footing) in &mut heroes {
        let airborne = is_airborne(*gravity);
        let animation = animator.animation();
        let frame = animator.frame();
        let walking = !airborne && animation == art.walk;
        // A walk that starts puts a foot down at once.
        let stepped = footing.animation != animation
            || (frame != footing.frame && STEP_FRAMES.contains(&frame));
        let sound = if airborne && !footing.airborne && gravity.speed > 0.0 {
            Some(sounds.jump)
        } else if !airborne && footing.airborne {
            Some(sounds.land)
        } else if walking && stepped {
            Some(sounds.step)
        } else {
            None
        };
        if let Some(sound) = sound {
            audio.play(PlaySound::new(sound).on(hero));
        }
        *footing = Footing {
            airborne,
            animation,
            frame,
        };
    }
}

/// Centres the camera on the character, where the frame draws it, at the height of the ground.
fn follow_hero(
    mut cameras: Query<&mut Camera>,
    mut heroes: Query<(&Position, &Hero)>,
    time: Res<Time>,
) {
    let Some((position, _)) = (&mut heroes).into_iter().next() else {
        return;
    };
    let drawn = position.interpolate(time.alpha());
    for camera in &mut cameras {
        camera.position = WorldPos::new(drawn.0.x, drawn.0.y, 0.0);
    }
}

/// Asks to exit when the player presses the quit action.
fn quit_on_request(actions: Res<Actions>, controls: Res<Controls>, mut exit: ResMut<Exit>) {
    if actions.frame().just_pressed(controls.quit) {
        exit.request();
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;

    /// Every scene file of the demo, the groups included.
    fn scene_files() -> Vec<PathBuf> {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        let mut files = Vec::new();
        for folder in ["levels", "groups"] {
            for entry in std::fs::read_dir(assets.join(folder)).unwrap() {
                let path = entry.unwrap().path();
                if path
                    .extension()
                    .is_some_and(|extension| extension == "scene")
                {
                    files.push(path);
                }
            }
        }
        files
    }

    #[test]
    fn the_scene_files_hold_only_the_types_of_the_demo() {
        let app = demo_app();
        let files = scene_files();
        assert!(files.len() > 1, "{files:?}");
        for path in files {
            let text = std::fs::read_to_string(&path).unwrap();
            World::new()
                .read_text(&text, app.scene_types())
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        }
    }

    #[test]
    fn the_room_holds_one_character() {
        let app = demo_app();
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join(ROOM_SCENE);
        let mut world = World::new();
        world
            .read_text(&std::fs::read_to_string(path).unwrap(), app.scene_types())
            .unwrap();
        assert_eq!(world.query::<&Hero>().count(), 1);
    }
}
