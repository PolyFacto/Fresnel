//! The scorecard: what the hole's rules (`content/scripts/rules.luau`) keep of the round, a component the scripts
//! write, and the text the presentation shows from it with the engine's screen text, until the game UI exists. The
//! text is written here, never in the scripts, which will name localized strings (docs/architecture/scripting.md).

use std::fmt;

use fresnel_core::math::Vec2;
use fresnel_ecs::{Component, Query, ResMut, World};
use fresnel_render::{Color, ScreenText, TextPlacement};
use fresnel_script::{ComponentDescription, ScriptComponent};

/// The score, top left.
const SCORE: TextPlacement = TextPlacement {
    anchor: Vec2::ZERO,
    margin: 4.0,
    size: 2,
};
/// The end of the round, in large text in the middle of the screen, above the ball, then how to play again.
const RESULT: TextPlacement = TextPlacement {
    anchor: Vec2::new(0.5, 0.25),
    margin: 4.0,
    size: 3,
};
const AGAIN: TextPlacement = TextPlacement {
    anchor: Vec2::new(0.5, 0.4),
    margin: 4.0,
    size: 2,
};
/// The controls, bottom left, small.
const CONTROLS: TextPlacement = TextPlacement {
    anchor: Vec2::Y,
    margin: 4.0,
    size: 1,
};
const SCORE_COLOR: Color = Color::new(0.95, 0.85, 0.6);
const RESULT_COLOR: Color = Color::new(1.0, 0.75, 0.35);
const CONTROLS_COLOR: Color = Color::new(0.55, 0.55, 0.6);
const CONTROLS_TEXT: &str = "Mouse: press on the ball, pull back, release. Gamepad: left stick, hold A.\n\
    Look around: WASD (ZQSD on AZERTY), arrows, middle button drag, right stick. Back to the ball: Space, R3.\n\
    Start again: Enter, Start.";

/// The round as the rules keep it, a component of one entity: the strokes played, the hole's par, and whether the
/// ball is in the cup. Scripts write it as `Scorecard[card].strokes`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Scorecard {
    strokes: f32,
    par: f32,
    is_holed: bool,
}

impl Component for Scorecard {}

impl ScriptComponent for Scorecard {
    const NAME: &'static str = "Scorecard";

    fn describe(description: &mut ComponentDescription<Self>) {
        description
            .field(
                "strokes",
                |card| card.strokes,
                |card, strokes| card.strokes = strokes,
            )
            .field("par", |card| card.par, |card, par| card.par = par)
            .field(
                "is_holed",
                |card| card.is_holed,
                |card, is_holed| card.is_holed = is_holed,
            );
    }
}

/// Makes the scorecard known to the scripts and spawns it, empty until the rules fill it.
pub fn spawn(world: &mut World) {
    fresnel_script::register_component::<Scorecard>(world);
    world.spawn((Scorecard::default(),));
}

/// Presentation: writes the score, the result once the ball is in the cup, and the controls.
pub fn draw(cards: Query<&Scorecard>, mut text: ResMut<ScreenText>) {
    text.clear();
    text.write(CONTROLS_TEXT, CONTROLS, CONTROLS_COLOR);
    let Some(card) = cards.iter().next() else {
        return;
    };
    // Lossless: a few strokes, whole numbers in the scripts.
    let (strokes, par) = (card.strokes.round() as i32, card.par.round() as i32);
    text.write(
        format_args!("Par {par}   Strokes {strokes}"),
        SCORE,
        SCORE_COLOR,
    );
    if card.is_holed {
        text.write(
            format_args!(
                "{}\nIn the cup in {strokes} {}",
                RoundName { strokes, par },
                if strokes == 1 { "stroke" } else { "strokes" }
            ),
            RESULT,
            RESULT_COLOR,
        );
        text.write("Enter or Start: play again", AGAIN, SCORE_COLOR);
    }
}

/// The name of a round of `strokes` on a hole of `par`.
struct RoundName {
    strokes: i32,
    par: i32,
}

impl fmt::Display for RoundName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let over = self.strokes - self.par;
        match (self.strokes, over) {
            (1, _) => formatter.write_str("Hole in one!"),
            (_, ..=-3) => write!(formatter, "{} under par!", -over),
            (_, -2) => formatter.write_str("Eagle!"),
            (_, -1) => formatter.write_str("Birdie!"),
            (_, 0) => formatter.write_str("Par"),
            (_, 1) => formatter.write_str("Bogey"),
            (_, 2) => formatter.write_str("Double bogey"),
            _ => write!(formatter, "{over} over par"),
        }
    }
}
