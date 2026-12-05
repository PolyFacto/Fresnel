//! Demo of the Fresnel engine: a character walks on an isometric grid of tiles, driven by
//! actions, with the keyboard or with a controller.
//!
//! Run it with `cargo run -p grid_walk`, as described in `docs/engine/procedures/engine.md`:
//!
//! - `WASD`, the arrows, the left stick or the D-pad move the character, in the direction they
//!   point on the screen;
//! - `Escape`, the start button of a controller, or the close button quits.
//!
//! The character moves one tick at a time, 60 times per second, and is drawn between the last two
//! ticks: it moves smoothly at any frame rate. The images are the PNG files of the `assets`
//! folder of the demo; the log file is written to the `fresnel_grid_walk` folder of the temporary
//! folder of the system.

use fresnel_engine::math::ScreenPos;
use fresnel_engine::prelude::*;

/// Tiles of 128×64 reference pixels, and 64 pixels per unit of height, as in `tile.png`.
const TILE_SIZE_PX: Vec2 = Vec2::new(128.0, 64.0);
const HEIGHT_PX_PER_UNIT: f32 = 64.0;
/// The floor covers this many tiles along `x` and along `y`.
const FLOOR_TILES: u8 = 10;
/// The speed of the character, in tiles per second.
const WALK_SPEED_TILES_PER_S: f32 = 3.0;
/// The point of the image of the character placed on its position: the middle of its feet.
const FEET_ANCHOR: Vec2 = Vec2::new(0.5, 1.0);
/// sRGB colour of the background.
const CLEAR_COLOR: [u8; 3] = [24, 28, 36];

/// The character the player moves.
#[derive(Clone)]
struct Character;
impl Component for Character {
    const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::CLONE;
}

/// The actions of the demo, and the world directions of the screen they point to.
struct Controls {
    movement: Axis2dAction,
    quit: ButtonAction,
    /// The direction of the world that goes right on the screen, one tile long.
    screen_right: Vec3,
    /// The direction of the world that goes down on the screen, one tile long.
    screen_down: Vec3,
}
impl Resource for Controls {}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let projection = IsoProjection::new(TILE_SIZE_PX, HEIGHT_PX_PER_UNIT);
    let mut config = AppConfig::new("grid_walk", env!("CARGO_PKG_VERSION"), projection);
    config.log.directory = std::env::temp_dir().join("fresnel_grid_walk");
    // The debug messages of wgpu would hide those of the demo.
    config.log.max_level = fresnel_engine::log::LevelFilter::Info;
    config.assets.root = concat!(env!("CARGO_MANIFEST_DIR"), "/assets").into();
    config.render.clear_color = CLEAR_COLOR;

    App::new(config)
        .setup(move |setup| set_up(setup, projection))
        .add_tick_system(move_character)
        .add_frame_system(quit_on_request)
        .run()?;
    Ok(())
}

/// Declares the actions, and spawns the camera, the floor and the character.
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
    let quit = input.add_button("quit");
    input.bind(quit, Key::Escape);
    input.bind(quit, GamepadButton::Start);

    let origin = projection.to_world(ScreenPos::new(0.0, 0.0), 0.0);
    let screen_direction =
        |x, y| (projection.to_world(ScreenPos::new(x, y), 0.0) - origin).normalize();
    setup.world.insert_resource(Controls {
        movement,
        quit,
        screen_right: screen_direction(1.0, 0.0),
        screen_down: screen_direction(0.0, 1.0),
    });

    let centre = floor_centre();
    setup.world.spawn(Camera::new(centre));
    let tile = setup.assets.load::<Image>("tile.png");
    // Each tile has a position, so that the renderer finds it through the spatial index when it
    // is in view.
    for x in 0..i32::from(FLOOR_TILES) {
        for y in 0..i32::from(FLOOR_TILES) {
            let placement = Placement::grid(x, y, 0);
            setup.world.spawn((
                Position::new(placement.position()),
                Sprite::new(tile, placement).with_orientation(Orientation::Flat),
            ));
        }
    }
    // The character stands on its feet; its sprite follows its position, between two ticks.
    let character = setup.assets.load::<Image>("character.png");
    setup.world.spawn((
        Character,
        Position::new(centre),
        Sprite::new(character, centre).with_anchor(FEET_ANCHOR),
    ));
}

/// Moves the character in the direction the player points on the screen, without leaving the
/// floor.
fn move_character(
    mut characters: Query<(&mut Position, &Character)>,
    actions: Res<Actions>,
    controls: Res<Controls>,
) {
    let direction = actions.tick().axis_2d(controls.movement);
    let step = (controls.screen_right * direction.x + controls.screen_down * direction.y)
        * WALK_SPEED_TILES_PER_S
        * TICK_DURATION.as_secs_f32();
    let floor = f32::from(FLOOR_TILES);
    for (position, _) in &mut characters {
        let moved = (position.current.0 + step).clamp(Vec3::ZERO, Vec3::new(floor, floor, 0.0));
        position.current = WorldPos(moved);
    }
}

/// Asks to exit when the player presses the quit action.
fn quit_on_request(actions: Res<Actions>, controls: Res<Controls>, mut exit: ResMut<Exit>) {
    if actions.frame().just_pressed(controls.quit) {
        exit.request();
    }
}

/// The centre of the floor, on the ground.
fn floor_centre() -> WorldPos {
    let centre = f32::from(FLOOR_TILES) / 2.0;
    WorldPos::new(centre, centre, 0.0)
}
