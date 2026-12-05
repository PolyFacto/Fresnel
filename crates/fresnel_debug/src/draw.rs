//! The debug drawing: lines, rectangles, circles and the shapes of the physics, collected each
//! frame for the renderer.

use std::f32::consts::{FRAC_1_SQRT_2, TAU};

use fresnel_ecs::Resource;
use fresnel_input::{ActionState, ButtonAction, Input};
use fresnel_math::{Vec2, Vec3, WorldPos};
use fresnel_physics::{Collider, Sensor, Shape};
use fresnel_platform::Key;
use fresnel_render::Line;

/// Whether debug drawing is built in: in the builds with `debug_assertions`, the development
/// builds, and not in the release builds.
pub const ENABLED: bool = cfg!(debug_assertions);

/// The name of the action that shows and hides the debug drawing.
pub const TOGGLE_ACTION: &str = "debug_draw";

/// The key the action that shows and hides the debug drawing is bound to by default.
pub const DEFAULT_TOGGLE_KEY: Key = Key::F1;

/// The colour of the outline of the colliders, in sRGB, then its opacity.
pub const BODY_COLOR: [u8; 4] = [80, 220, 120, 255];

/// The colour of the outline of the sensors, in sRGB, then its opacity.
pub const SENSOR_COLOR: [u8; 4] = [240, 200, 60, 255];

/// The number of lines that draw a circle.
pub const CIRCLE_SEGMENTS: u16 = 32;

/// The direction of the ground plane that goes right on the screen, in every isometric
/// projection: the points of a circle furthest to the left and to the right on the screen lie
/// along it, from its centre.
const SCREEN_RIGHT: Vec2 = Vec2::new(FRAC_1_SQRT_2, -FRAC_1_SQRT_2);

/// The lines drawn in the world during a frame, for debugging, and whether they are shown.
///
/// The engine keeps it as a resource: the systems of the frame schedule draw with
/// `ResMut<DebugDraw>`, in world space, and the renderer draws the lines over the sprites at the
/// end of the frame. Each frame starts empty. While the drawing is hidden, drawing records
/// nothing; in the release builds, it is always hidden (see [`ENABLED`]).
///
/// The colours are in sRGB, as in an image, then the opacity: `[255, 0, 0, 255]` is an opaque
/// red.
#[derive(Debug)]
pub struct DebugDraw {
    lines: Vec<Line>,
    visible: bool,
    toggle: Option<ButtonAction>,
}

impl Resource for DebugDraw {}

impl DebugDraw {
    /// The debug drawing, hidden, with the action that shows and hides it declared in `input`,
    /// named [`TOGGLE_ACTION`] and bound to [`DEFAULT_TOGGLE_KEY`].
    ///
    /// In the release builds, the action is not declared.
    ///
    /// # Panics
    ///
    /// Panics if `input` already has an action named [`TOGGLE_ACTION`], in the development
    /// builds.
    #[must_use]
    pub fn new(input: &mut Input) -> Self {
        let toggle = ENABLED.then(|| {
            let toggle = input.add_button(TOGGLE_ACTION);
            input.bind(toggle, DEFAULT_TOGGLE_KEY);
            toggle
        });
        Self {
            lines: Vec::new(),
            visible: false,
            toggle,
        }
    }

    /// The action that shows and hides the debug drawing, which the game can bind to other
    /// keys or buttons; `None` in the release builds.
    #[must_use]
    pub fn toggle_action(&self) -> Option<ButtonAction> {
        self.toggle
    }

    /// Whether the debug drawing is shown, and drawing records lines: never in the release
    /// builds.
    #[inline]
    #[must_use]
    pub fn is_visible(&self) -> bool {
        ENABLED && self.visible
    }

    /// Shows or hides the debug drawing. It stays hidden in the release builds.
    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    /// Shows the debug drawing if it is hidden, and hides it if it is shown.
    pub fn toggle(&mut self) {
        self.visible = !self.visible;
    }

    /// Whether the toggle action was just pressed in `actions`.
    #[must_use]
    pub fn toggle_pressed(&self, actions: &ActionState) -> bool {
        self.toggle
            .is_some_and(|toggle| actions.just_pressed(toggle))
    }

    /// Starts a frame: forgets the lines of the previous one, keeping their memory for the next
    /// ones.
    ///
    /// The engine calls it at the start of each frame, before the ticks, then
    /// [`toggle`](Self::toggle) if [`toggle_pressed`](Self::toggle_pressed) by the actions of
    /// the frame.
    pub fn begin_frame(&mut self) {
        self.lines.clear();
    }

    /// The lines drawn since the start of the frame, for the renderer.
    #[must_use]
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// Draws a line from `from` to `to`.
    #[inline]
    pub fn line(&mut self, from: WorldPos, to: WorldPos, color: [u8; 4]) {
        if self.is_visible() {
            self.lines.push(Line::new(from, to, color));
        }
    }

    /// Draws a rectangle lying on the horizontal plane at the height of `centre`, aligned with
    /// the `x` and `y` axes, of size `size` along them, in tiles.
    #[inline]
    pub fn rect(&mut self, centre: WorldPos, size: Vec2, color: [u8; 4]) {
        self.shape(centre, Shape::rect(size), 0.0, color);
    }

    /// Draws a circle lying on the horizontal plane at the height of `centre`, of radius `radius`,
    /// in tiles, with [`CIRCLE_SEGMENTS`] lines.
    #[inline]
    pub fn circle(&mut self, centre: WorldPos, radius: f32, color: [u8; 4]) {
        self.shape(centre, Shape::circle(radius), 0.0, color);
    }

    /// Draws `shape`, centred on `position`, rising `height` tiles from the height of
    /// `position`, as the physics sees it: its outline at the height of `position` and at its
    /// top, joined by vertical lines on its corners, or on the left and the right of a circle,
    /// as the screen shows it.
    ///
    /// A shape of no height, or of an infinite height, which covers every height, is drawn by
    /// its outline at the height of `position` only. A negative or NaN size or height counts as
    /// `0.0`, as in the physics.
    #[inline]
    pub fn shape(&mut self, position: WorldPos, shape: Shape, height: f32, color: [u8; 4]) {
        if self.is_visible() {
            self.add_shape(position, shape, height, color);
        }
    }

    /// Draws the shape of `collider`, at `position`, in [`BODY_COLOR`].
    #[inline]
    pub fn collider(&mut self, position: WorldPos, collider: &Collider) {
        self.shape(position, collider.shape, collider.height, BODY_COLOR);
    }

    /// Draws the area of `sensor`, at `position`, in [`SENSOR_COLOR`].
    #[inline]
    pub fn sensor(&mut self, position: WorldPos, sensor: &Sensor) {
        self.shape(position, sensor.shape, sensor.height, SENSOR_COLOR);
    }

    /// Adds the lines of [`shape`](Self::shape), apart from it so that the check of the
    /// visibility inlines alone.
    fn add_shape(&mut self, position: WorldPos, shape: Shape, height: f32, color: [u8; 4]) {
        // `max` gives `0.0` for NaN.
        let height = height.max(0.0);
        let rises = height > 0.0 && height.is_finite();
        let top = WorldPos(position.0 + Vec3::Z * height);
        self.outline(position, shape, color);
        if !rises {
            return;
        }
        self.outline(top, shape, color);
        let up = Vec3::Z * height;
        match shape {
            Shape::Circle { radius } => {
                let side = (SCREEN_RIGHT * radius.max(0.0)).extend(0.0);
                for side in [side, -side] {
                    let bottom = position.0 + side;
                    self.lines
                        .push(Line::new(WorldPos(bottom), WorldPos(bottom + up), color));
                }
            }
            Shape::Rect { half_size } => {
                for corner in rect_corners(position, half_size) {
                    self.lines
                        .push(Line::new(corner, WorldPos(corner.0 + up), color));
                }
            }
        }
    }

    /// Draws the outline of `shape`, centred on `centre`, on the horizontal plane at its height.
    fn outline(&mut self, centre: WorldPos, shape: Shape, color: [u8; 4]) {
        match shape {
            Shape::Circle { radius } => {
                let radius = radius.max(0.0);
                let point = |segment: u16| {
                    let angle = TAU * f32::from(segment) / f32::from(CIRCLE_SEGMENTS);
                    let offset = Vec2::from_angle(angle) * radius;
                    WorldPos(centre.0 + offset.extend(0.0))
                };
                self.lines.extend(
                    (0..CIRCLE_SEGMENTS)
                        .map(|segment| Line::new(point(segment), point(segment + 1), color)),
                );
            }
            Shape::Rect { half_size } => {
                let corners = rect_corners(centre, half_size);
                self.lines.extend(
                    corners
                        .iter()
                        .zip(corners.iter().cycle().skip(1))
                        .map(|(&from, &to)| Line::new(from, to, color)),
                );
            }
        }
    }
}

/// The corners of a rectangle of half size `half_size` centred on `centre`, at its height, in
/// order around it.
fn rect_corners(centre: WorldPos, half_size: Vec2) -> [WorldPos; 4] {
    let half = half_size.max(Vec2::ZERO);
    [
        Vec2::new(-half.x, -half.y),
        Vec2::new(half.x, -half.y),
        Vec2::new(half.x, half.y),
        Vec2::new(-half.x, half.y),
    ]
    .map(|corner| WorldPos(centre.0 + corner.extend(0.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 255];

    /// The debug drawing and the input that declares its action.
    fn debug_draw() -> (DebugDraw, Input) {
        let mut input = Input::new();
        let debug = DebugDraw::new(&mut input);
        (debug, input)
    }

    /// A shown debug drawing.
    fn shown() -> DebugDraw {
        let (mut debug, _) = debug_draw();
        debug.set_visible(true);
        debug
    }

    #[test]
    fn hidden_by_default_and_draws_nothing() {
        let (mut debug, _) = debug_draw();
        assert!(!debug.is_visible());
        debug.line(WorldPos::ZERO, WorldPos::new(1.0, 0.0, 0.0), RED);
        debug.circle(WorldPos::ZERO, 1.0, RED);
        assert_eq!(debug.lines(), []);
    }

    #[cfg(debug_assertions)]
    mod enabled {
        use fresnel_platform::Event;

        use super::*;

        fn press(key: Key) -> Event {
            Event::KeyPressed { key, repeat: false }
        }

        fn assert_close(actual: WorldPos, expected: WorldPos) {
            assert!(
                (actual.0 - expected.0).abs().max_element() < 1e-5,
                "{actual:?} is not {expected:?}"
            );
        }

        /// Starts a frame of `debug` as the engine does, with the actions of `input`.
        fn start_frame(debug: &mut DebugDraw, input: &Input) {
            debug.begin_frame();
            if debug.toggle_pressed(input.frame()) {
                debug.toggle();
            }
        }

        #[test]
        fn toggle_action_is_declared_and_bound_to_its_key() {
            let (debug, input) = debug_draw();
            let toggle = debug.toggle_action().unwrap();
            assert_eq!(input.find::<ButtonAction>(TOGGLE_ACTION), Some(toggle));
            assert_eq!(input.bindings(toggle), [DEFAULT_TOGGLE_KEY.into()]);
        }

        #[test]
        fn toggle_action_shows_then_hides() {
            let (mut debug, mut input) = debug_draw();
            input.update(&[press(DEFAULT_TOGGLE_KEY)]);
            start_frame(&mut debug, &input);
            assert!(debug.is_visible());
            // Held down: no change.
            input.update(&[]);
            start_frame(&mut debug, &input);
            assert!(debug.is_visible());
            input.update(&[Event::KeyReleased {
                key: DEFAULT_TOGGLE_KEY,
            }]);
            input.update(&[press(DEFAULT_TOGGLE_KEY)]);
            start_frame(&mut debug, &input);
            assert!(!debug.is_visible());
        }

        #[test]
        fn each_frame_starts_empty() {
            let (mut debug, input) = debug_draw();
            debug.set_visible(true);
            debug.line(WorldPos::ZERO, WorldPos::new(1.0, 0.0, 0.0), RED);
            assert_eq!(
                debug.lines(),
                [Line::new(WorldPos::ZERO, WorldPos::new(1.0, 0.0, 0.0), RED)]
            );
            start_frame(&mut debug, &input);
            assert_eq!(debug.lines(), []);
        }

        #[test]
        fn rect_is_its_four_sides_at_the_height_of_its_centre() {
            let mut debug = shown();
            debug.rect(WorldPos::new(1.0, 2.0, 3.0), Vec2::new(2.0, 4.0), RED);
            let corners = [
                WorldPos::new(0.0, 0.0, 3.0),
                WorldPos::new(2.0, 0.0, 3.0),
                WorldPos::new(2.0, 4.0, 3.0),
                WorldPos::new(0.0, 4.0, 3.0),
            ];
            let expected: Vec<_> = (0..4)
                .map(|i| Line::new(corners[i], corners[(i + 1) % 4], RED))
                .collect();
            assert_eq!(debug.lines(), expected);
        }

        #[test]
        fn circle_is_a_closed_loop_on_its_radius() {
            let mut debug = shown();
            let centre = WorldPos::new(5.0, -1.0, 2.0);
            debug.circle(centre, 0.5, RED);
            let lines = debug.lines();
            assert_eq!(lines.len(), usize::from(CIRCLE_SEGMENTS));
            for (line, next) in lines.iter().zip(lines.iter().cycle().skip(1)) {
                assert_close(line.to, next.from);
                assert!(((line.from.0 - centre.0).length() - 0.5).abs() < 1e-5);
                assert_eq!(line.from.0.z, 2.0);
                assert_eq!(line.color, RED);
            }
        }

        #[test]
        fn box_joins_its_bottom_and_its_top_on_its_corners() {
            let mut debug = shown();
            debug.shape(
                WorldPos::new(0.0, 0.0, 1.0),
                Shape::rect(Vec2::ONE),
                2.0,
                RED,
            );
            let lines = debug.lines();
            assert_eq!(lines.len(), 12);
            assert!(
                lines[..4]
                    .iter()
                    .all(|line| (line.from.0.z - 1.0).abs() < 1e-6)
            );
            assert!(
                lines[4..8]
                    .iter()
                    .all(|line| (line.from.0.z - 3.0).abs() < 1e-6)
            );
            for line in &lines[8..] {
                assert_eq!(line.from.0.truncate(), line.to.0.truncate());
                assert_eq!((line.from.0.z, line.to.0.z), (1.0, 3.0));
                assert_eq!(line.from.0.truncate().abs(), Vec2::splat(0.5));
            }
        }

        #[test]
        fn cylinder_joins_its_bottom_and_its_top_on_the_sides_of_the_screen() {
            let mut debug = shown();
            debug.shape(WorldPos::ZERO, Shape::circle(1.0), 2.0, RED);
            let lines = debug.lines();
            let segments = usize::from(CIRCLE_SEGMENTS);
            assert_eq!(lines.len(), 2 * segments + 2);
            let sides = &lines[2 * segments..];
            // Along the screen, `x - y` is the furthest to the right and to the left.
            assert_close(
                sides[0].from,
                WorldPos::new(FRAC_1_SQRT_2, -FRAC_1_SQRT_2, 0.0),
            );
            assert_close(
                sides[0].to,
                WorldPos::new(FRAC_1_SQRT_2, -FRAC_1_SQRT_2, 2.0),
            );
            assert_close(
                sides[1].from,
                WorldPos::new(-FRAC_1_SQRT_2, FRAC_1_SQRT_2, 0.0),
            );
        }

        #[test]
        fn infinite_or_no_height_draws_the_outline_only() {
            for height in [f32::INFINITY, 0.0, -1.0, f32::NAN] {
                let mut debug = shown();
                debug.shape(WorldPos::ZERO, Shape::rect(Vec2::ONE), height, RED);
                assert_eq!(debug.lines().len(), 4, "height {height}");
            }
        }

        #[test]
        fn negative_size_draws_a_point() {
            let mut debug = shown();
            debug.shape(
                WorldPos::new(1.0, 1.0, 0.0),
                Shape::rect(Vec2::new(-1.0, f32::NAN)),
                0.0,
                RED,
            );
            let point = WorldPos::new(1.0, 1.0, 0.0);
            assert!(
                debug
                    .lines()
                    .iter()
                    .all(|line| line.from == point && line.to == point)
            );
        }

        #[test]
        fn collider_and_sensor_have_their_colours() {
            let mut debug = shown();
            debug.collider(
                WorldPos::ZERO,
                &Collider::new(Shape::circle(0.3)).with_height(1.0),
            );
            debug.sensor(WorldPos::ZERO, &Sensor::new(Shape::rect(Vec2::ONE)));
            let lines = debug.lines();
            let body_lines = 2 * usize::from(CIRCLE_SEGMENTS) + 2;
            assert_eq!(lines.len(), body_lines + 4);
            assert!(
                lines[..body_lines]
                    .iter()
                    .all(|line| line.color == BODY_COLOR)
            );
            assert!(
                lines[body_lines..]
                    .iter()
                    .all(|line| line.color == SENSOR_COLOR)
            );
        }
    }

    /// The release builds leave the debug drawing out: run with `cargo test --release`.
    #[cfg(not(debug_assertions))]
    mod release {
        use super::*;

        #[test]
        fn no_action_is_declared() {
            let (debug, input) = debug_draw();
            assert_eq!(debug.toggle_action(), None);
            assert_eq!(input.find::<ButtonAction>(TOGGLE_ACTION), None);
        }

        #[test]
        fn nothing_is_shown_nor_drawn() {
            let mut debug = shown();
            assert!(!debug.is_visible());
            debug.line(WorldPos::ZERO, WorldPos::new(1.0, 0.0, 0.0), RED);
            debug.shape(WorldPos::ZERO, Shape::circle(1.0), 1.0, RED);
            debug.collider(WorldPos::ZERO, &Collider::new(Shape::circle(1.0)));
            assert_eq!(debug.lines(), []);
        }
    }
}
