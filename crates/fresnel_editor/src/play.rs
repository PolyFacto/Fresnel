//! Play mode: the game played in the scene view, in an app of its own that the game's editor binary makes, from the
//! scene as edited, unsaved changes included. The edited app is set aside meanwhile, untouched, and comes back when
//! the game stops: nothing that happened while playing stays in the edited scene (ADR 0068).

use std::error::Error;
use std::fmt;
use std::time::Duration;

use fresnel_app::{App, SimulationTime};
use fresnel_assets::{Asset, Assets, Handle, Scene, SceneProblem};
use fresnel_audio::Audio;
use fresnel_ecs::World;

use crate::document::spawn;

/// How the editor makes the game to play: the app as the game's binary makes it (its content, its systems, its
/// scripts, its input), without its first scene, which Play spawns from the scene being edited.
pub type MakeGame = Box<dyn Fn() -> Result<App, Box<dyn Error>>>;

/// The volume of the game's sounds at first, as a share of the game's own balance: low, since the editor is often
/// heard in headphones.
const DEFAULT_VOLUME: f32 = 0.5;

/// How fast the game plays, against real time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Speed {
    /// Real time.
    #[default]
    Full,
    Half,
    Quarter,
    Eighth,
}

impl Speed {
    /// Every speed, the fastest first.
    pub(crate) const ALL: [Self; 4] = [Self::Full, Self::Half, Self::Quarter, Self::Eighth];

    /// The game's time per real time.
    fn factor(self) -> f32 {
        match self {
            Self::Full => 1.0,
            Self::Half => 0.5,
            Self::Quarter => 0.25,
            Self::Eighth => 0.125,
        }
    }

    /// Its name in the play bar.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Full => "×1",
            Self::Half => "×1/2",
            Self::Quarter => "×1/4",
            Self::Eighth => "×1/8",
        }
    }
}

/// What the developer sets of the game played, kept from one Play to the next: pausing before Play starts the game
/// paused, on its first tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlayControls {
    /// Whether the game's time stands still.
    pub(crate) is_paused: bool,
    /// Whether one tick is to run, the game paused.
    pub(crate) is_step_asked: bool,
    pub(crate) speed: Speed,
    /// The volume of the game's sounds, from 0 to 1: the player's volume of its mixer's root bus.
    pub(crate) volume: f32,
    /// Whether the scene view takes the panels' room while playing.
    pub(crate) is_maximized: bool,
}

impl Default for PlayControls {
    fn default() -> Self {
        Self {
            is_paused: false,
            is_step_asked: false,
            speed: Speed::default(),
            volume: DEFAULT_VOLUME,
            is_maximized: false,
        }
    }
}

impl PlayControls {
    /// Pauses the game and has it run one tick.
    pub(crate) fn step(&mut self) {
        self.is_paused = true;
        self.is_step_asked = true;
    }

    /// The game's time in a frame that lasted `real`, for a game whose ticks last `tick`: none while paused but
    /// one tick for a step asked, the real time slowed down to the speed otherwise.
    pub(crate) fn game_time(&mut self, real: Duration, tick: Duration) -> Duration {
        if !self.is_paused {
            real.mul_f32(self.speed.factor())
        } else if std::mem::take(&mut self.is_step_asked) {
            tick
        } else {
            Duration::ZERO
        }
    }

    /// The volume of the game's sounds now: none while paused.
    fn heard_volume(&self) -> f32 {
        if self.is_paused { 0.0 } else { self.volume }
    }
}

/// Why the game cannot be played.
#[derive(Debug)]
pub(crate) enum PlayError {
    /// The scene as edited cannot be read back.
    Scene(SceneProblem),
    /// The game's editor binary failed to make the game.
    Game(Box<dyn Error>),
}

impl fmt::Display for PlayError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scene(problem) => write!(formatter, "{problem}"),
            Self::Game(source) => write!(formatter, "the game cannot be made: {source}"),
        }
    }
}

/// The game being played, and the edited app set aside.
pub(crate) struct Playing {
    edited: App,
    /// The scene played, in the game's app.
    scene: Handle<Scene>,
    /// How long a tick of the game lasts.
    tick: Duration,
    /// Whether no frame of the game ran yet.
    is_new: bool,
}

impl Playing {
    /// Makes the game with `make`, spawns in it the scene `scene_text`, the edited scene as saved, and puts it in
    /// place of `app`, the edited app, which is set aside.
    ///
    /// # Errors
    ///
    /// [`PlayError`] if the scene cannot be read or the game made: `app` is untouched.
    pub(crate) fn start(
        app: &mut App,
        make: &MakeGame,
        scene_text: &str,
    ) -> Result<Self, PlayError> {
        let scene = Scene::decode(scene_text.as_bytes()).map_err(PlayError::Scene)?;
        let mut game = make().map_err(PlayError::Game)?;
        let world = game.world_mut();
        let mut scenes = world.remove_resource::<Assets<Scene>>().unwrap_or_default();
        let scene = scenes.add(scene);
        world.insert_resource(scenes);
        spawn(world, scene);
        let tick = world
            .resource::<SimulationTime>()
            .map_or(Duration::ZERO, |time| {
                Duration::from_secs_f32(time.step_secs())
            });
        std::mem::swap(app, &mut game);
        Ok(Self {
            edited: game,
            scene,
            tick,
            is_new: true,
        })
    }

    /// Stops the game in `app`, which is dropped, and puts the edited app back in its place.
    pub(crate) fn stop(mut self, app: &mut App) {
        std::mem::swap(app, &mut self.edited);
    }

    /// The scene played, in the game's app.
    pub(crate) fn scene(&self) -> Handle<Scene> {
        self.scene
    }

    /// The game's time in a frame that lasted `real`: none in its first frame, whose real time is mostly the
    /// time spent making the game; then as `controls` say.
    pub(crate) fn game_time(&mut self, controls: &mut PlayControls, real: Duration) -> Duration {
        if std::mem::take(&mut self.is_new) {
            Duration::ZERO
        } else {
            controls.game_time(real, self.tick)
        }
    }
}

/// Sets the volume of the game's sounds in `world`, the game's, as `controls` say, if it changed.
pub(crate) fn apply_volume(world: &mut World, controls: &PlayControls) {
    let Some(audio) = world.resource_mut::<Audio>() else {
        return;
    };
    let volume = controls.heard_volume();
    let root = audio.root_bus().to_owned();
    if audio.bus_volume(&root) != Some(volume) {
        audio.set_bus_volume(&root, volume);
    }
}

#[cfg(test)]
mod tests {
    use fresnel_app::AppSettings;
    use fresnel_assets::SceneSpawner;
    use fresnel_ecs::Resource;

    use super::*;

    /// A real frame, long enough for its slowed-down times to be exact.
    const FRAME: Duration = Duration::from_millis(500);
    /// A tick of the tests' game.
    const TICK: Duration = Duration::from_millis(10);
    /// A scene of no entity.
    const EMPTY_SCENE: &str = "(entities: {})";

    /// Which app a world is.
    struct Name(&'static str);
    impl Resource for Name {}

    fn named(name: &'static str) -> App {
        let mut app = App::new(AppSettings::new(0));
        app.world_mut().insert_resource(Name(name));
        app
    }

    fn name(app: &App) -> &'static str {
        app.world().resource::<Name>().expect("named").0
    }

    #[test]
    fn the_game_plays_in_place_of_the_edited_app_until_it_stops() {
        let mut app = named("edited");
        let make: MakeGame = Box::new(|| Ok(named("game")));
        let mut playing = Playing::start(&mut app, &make, EMPTY_SCENE).expect("the scene reads");
        assert_eq!(name(&app), "game");
        let spawner = app.world().resource::<SceneSpawner>();
        assert!(spawner.is_some(), "the scene is asked for");
        let mut controls = PlayControls::default();
        assert_eq!(
            playing.game_time(&mut controls, FRAME),
            Duration::ZERO,
            "the frame the game was made in"
        );
        assert_eq!(playing.game_time(&mut controls, FRAME), FRAME);
        playing.stop(&mut app);
        assert_eq!(name(&app), "edited");
    }

    #[test]
    fn a_game_that_cannot_be_made_leaves_the_edited_app() {
        let mut app = named("edited");
        let make: MakeGame = Box::new(|| Err("no content".into()));
        assert!(matches!(
            Playing::start(&mut app, &make, EMPTY_SCENE),
            Err(PlayError::Game(_))
        ));
        let make: MakeGame = Box::new(|| Ok(named("game")));
        assert!(matches!(
            Playing::start(&mut app, &make, "not a scene"),
            Err(PlayError::Scene(_))
        ));
        assert_eq!(name(&app), "edited");
    }

    #[test]
    fn the_game_time_follows_the_speed_and_stands_still_while_paused() {
        let mut controls = PlayControls::default();
        assert_eq!(controls.game_time(FRAME, TICK), FRAME);
        controls.speed = Speed::Quarter;
        assert_eq!(controls.game_time(FRAME, TICK), FRAME / 4);
        controls.is_paused = true;
        assert_eq!(controls.game_time(FRAME, TICK), Duration::ZERO);
        assert_eq!(controls.heard_volume(), 0.0);
    }

    #[test]
    fn a_step_runs_one_tick_then_the_game_stays_paused() {
        let mut controls = PlayControls::default();
        controls.step();
        assert_eq!(controls.game_time(FRAME, TICK), TICK);
        assert_eq!(controls.game_time(FRAME, TICK), Duration::ZERO);
        assert!(controls.is_paused);
    }
}
