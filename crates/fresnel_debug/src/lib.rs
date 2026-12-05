//! Debug tools of the Fresnel engine, during development only: lines, boxes and circles drawn
//! in the world, and the shapes of the physics.
//!
//! The [`DebugDraw`] resource collects what the systems draw during a frame, in world space:
//! lines, rectangles and circles at a height, and the [`Shape`](fresnel_physics::Shape)s of the
//! colliders and of the sensors, as boxes and cylinders as high as they collide. The renderer
//! draws them over the sprites, through the isometric projection, as
//! [`Line`](fresnel_render::Line)s. An action, `F1` by default, shows and hides them; they are
//! hidden when the game starts, and drawing records nothing while they are.
//!
//! Debug drawing is left out of the release builds: when [`ENABLED`] is `false`, without
//! `debug_assertions`, the action is not declared, the drawing is never shown, and every method
//! that draws returns at once. The game calls the same API in every build.
//!
//! How to draw from engine and game code is described in `docs/engine/procedures/debug.md`.
//!
//! # Examples
//!
//! ```
//! use fresnel_debug::DebugDraw;
//! use fresnel_input::Input;
//! use fresnel_math::{Vec2, WorldPos};
//! use fresnel_physics::Shape;
//!
//! let mut input = Input::new();
//! let mut debug = DebugDraw::new(&mut input);
//! debug.set_visible(true);
//!
//! // At the start of each frame, with the state of the actions of the frame.
//! input.update(&[]);
//! debug.begin_frame();
//! if debug.toggle_pressed(input.frame()) {
//!     debug.toggle();
//! }
//! debug.line(WorldPos::ZERO, WorldPos::new(2.0, 0.0, 0.0), [255, 0, 0, 255]);
//! debug.circle(WorldPos::new(1.0, 1.0, 0.5), 0.5, [0, 255, 0, 255]);
//! debug.shape(WorldPos::ZERO, Shape::rect(Vec2::ONE), 1.0, [0, 0, 255, 255]);
//! assert_eq!(debug.lines().is_empty(), !fresnel_debug::ENABLED);
//! ```

mod draw;

pub use crate::draw::{
    BODY_COLOR, CIRCLE_SEGMENTS, DEFAULT_TOGGLE_KEY, DebugDraw, ENABLED, SENSOR_COLOR,
    TOGGLE_ACTION,
};
