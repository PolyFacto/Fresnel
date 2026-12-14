//! Captures for the comparison with Blender (docs/architecture/rendering.md#light-test): C saves what the window
//! shows, `--capture-all` saves every shot, then every light panned across the grading volumes, then quits. Each capture is a directory of the output, named after what
//! is on: `fresnel.png`, the frame as the window showed it, and `shot.json`, what Blender needs to render the same
//! view (`fresnel_tools light-reference`): the camera, the exposure and the grading the volumes blend there, the
//! lights that are on, the fog volumes that are on, the sprites, the decals, and whether the screen-space reflections
//! were on, for Blender to render one glossy bounce.
//!
//! Before a capture, the text leaves the screen and the frames settle (the temporal anti-aliasing's and the shadows'
//! histories), then the window's frame is copied back (`Renderer::capture_next_frame`).
//!
//! `--capture-run` captures a run of frames of one view instead, to measure how steady they are (`frame_run.rs`).

use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use fresnel_app::{App, FrameTime, Position};
use fresnel_assets::{Assets, PackedSprite, ProjectSettings};
use fresnel_core::math::Vec3;
use fresnel_core::{error, info};
use fresnel_ecs::{Entity, Query, Res, ResMut, Resource};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_platform::{Host, HostFlow};
use fresnel_render::{
    AmbientLight, AnimatedSprite, AreaLight, BlendedFog, Camera, Color, Decal, DirectionalLight,
    Fog, FramePostProcess, PointLight, RenderQuality, Renderer, SpotLight, Texture, Tonemapping,
};
use fresnel_volumes::{Volume, VolumeShape};
use winit::event::WindowEvent;
use winit::window::Window;

use crate::frame_run::{self, FrameRun};
use crate::switchboard::Switchboard;

/// How long the frames settle before a capture: the temporal anti-aliasing and the shadows blend a twentieth of each
/// frame, and shadows changing lights fade over a quarter of a second.
const SETTLE_SECS: f32 = 2.0;
/// The command line's option capturing every shot, then quitting.
pub const CAPTURE_ALL_OPTION: &str = "--capture-all";
/// The files of a capture.
const FRAME_FILE: &str = "fresnel.png";
const DESCRIPTION_FILE: &str = "shot.json";
/// The directory of the packed sprites in the content, whose subdirectories name the models: `sprites/ball/...`.
const SPRITES_DIRECTORY: &str = "sprites";

const CAPTURE: ButtonAction = ButtonAction::new("demo.capture");

/// Binds C to a capture.
pub fn bind(bindings: &mut Bindings) {
    bindings.bind_button(CAPTURE, ButtonInput::Key(KeyCode::KeyC));
}

/// Where a capture stands.
#[derive(Debug, Default)]
enum Step {
    /// No capture on its way.
    #[default]
    Idle,
    /// The text is gone; the frames settle for this long before the capture.
    Settling { name: String, left_secs: f32 },
    /// Described: the host asks the renderer for the next frame.
    Ready { name: String, description: String },
    /// The frame is on its way back.
    Sent,
}

/// The captures: the one on its way, with `--capture-all`, the views left, and with `--capture-run`, the run.
#[derive(Debug, Default)]
pub struct Captures {
    step: Step,
    /// With `--capture-all`: the index of the next view to capture (`Switchboard::views`).
    next_view: Option<usize>,
    is_finished: bool,
    /// With `--capture-run`: the run of frames captured, in place of everything else.
    pub run: Option<FrameRun>,
}

impl Resource for Captures {}

impl Captures {
    /// Captures every view, one after the other, then finishes.
    pub fn all() -> Self {
        Self {
            next_view: Some(0),
            ..Self::default()
        }
    }

    /// Captures `run`, then finishes.
    pub fn run(run: FrameRun) -> Self {
        Self {
            run: Some(run),
            ..Self::default()
        }
    }

    /// Whether a capture is on its way, or a run of them: the screen shows no text.
    pub fn is_busy(&self) -> bool {
        !matches!(self.step, Step::Idle) || self.run.is_some()
    }

    fn start(&mut self, name: String) {
        info!("capturing `{name}`: the frames settle");
        self.step = Step::Settling {
            name,
            left_secs: SETTLE_SECS,
        };
    }
}

/// Starts a capture when C is pressed, or the next view's with `--capture-all`; shows the run's view with
/// `--capture-run` (presentation).
pub fn request(
    actions: Res<Actions>,
    mut captures: ResMut<Captures>,
    mut board: ResMut<Switchboard>,
) {
    if !board.is_ready() {
        return;
    }
    if let Some(run) = &mut captures.run {
        run.select_view(&mut board);
        return;
    }
    if captures.is_busy() {
        return;
    }
    if let Some(next) = captures.next_view {
        if next == board.views() {
            captures.next_view = None;
            captures.is_finished = true;
            return;
        }
        board.select_view(next);
        captures.next_view = Some(next + 1);
        let name = format!("{:02}_{}", next + 1, board.view_slug());
        captures.start(name);
    } else if actions.just_pressed(CAPTURE) {
        captures.start(board.view_slug());
    }
}

/// Counts the settling time down, then describes the view for Blender (presentation).
pub fn describe(
    time: Res<FrameTime>,
    mut captures: ResMut<Captures>,
    view: (
        Res<Camera>,
        Res<FramePostProcess>,
        Res<Tonemapping>,
        Res<RenderQuality>,
    ),
    models: (Res<ProjectSettings>, Res<Assets<PackedSprite>>),
    sky: (Query<&AmbientLight>, Query<&DirectionalLight>),
    bulbs: (Query<Bulb>, Query<FogVolume>),
    sprites: (Query<Placed<AnimatedSprite>>, Query<Placed<Decal>>),
) {
    let (bulbs, fogs) = bulbs;
    let Step::Settling { name, left_secs } = &mut captures.step else {
        return;
    };
    *left_secs -= time.frame_secs();
    if *left_secs > 0.0 {
        return;
    }
    let (camera, frame, tonemapping, quality) = view;
    let (project, packed) = models;
    let mut json = String::from("{\n");
    let _ = writeln!(
        json,
        "  \"camera\": {{\"target\": {}, \"elevation_rad\": {}, \"yaw_rad\": {}, \"view_height_m\": {}}},",
        vector(camera.target),
        camera.angle.elevation,
        camera.angle.yaw,
        camera.view_height
    );
    let _ = writeln!(json, "  \"exposure_ev100\": {},", frame.exposure_ev100);
    let _ = writeln!(json, "  \"tonemapping\": \"{:?}\",", *tonemapping);
    let _ = writeln!(json, "  \"bloom_intensity\": {},", frame.bloom_intensity);
    let _ = writeln!(
        json,
        "  \"reflections\": {},",
        quality.reflections.is_some()
    );
    describe_grading(&mut json, &frame);
    let _ = writeln!(
        json,
        "  \"sprite_directions\": {},",
        project.sprite_directions
    );
    describe_lights(&mut json, &sky.0, &sky.1, &bulbs);
    describe_fogs(&mut json, &fogs);
    // The model a packed sprite was rendered from: `sprites/ball/sprite.ron` is the model `ball`.
    let model = |sprite| {
        let directory = packed.path(sprite)?.parent();
        let model = directory.as_str().strip_prefix(SPRITES_DIRECTORY)?;
        Some(model.trim_start_matches('/').to_owned())
    };
    let (sprites, decals) = sprites;
    let decals: Vec<String> = decals
        .iter()
        .filter_map(|(decal, position)| {
            Some(format!(
                "    {{\"model\": \"{}\", \"position\": {}, \"aim_heading_rad\": {}, \"aim_elevation_rad\": {}, \
                 \"scale\": {}, \"albedo\": {}}}",
                model(decal.sprite)?,
                vector(position.current),
                decal.aim_heading,
                decal.aim_elevation,
                decal.scale,
                decal.layers.albedo
            ))
        })
        .collect();
    let _ = writeln!(json, "  \"decals\": [\n{}\n  ],", decals.join(",\n"));
    let sprites: Vec<String> = sprites
        .iter()
        .filter_map(|(sprite, position)| {
            Some(format!(
                "    {{\"model\": \"{}\", \"animation\": \"{}\", \"position\": {}, \"heading_rad\": {}, \
                 \"emission_nits\": {}}}",
                model(sprite.sprite)?,
                sprite.animation,
                vector(position.current),
                sprite.heading,
                sprite.emission_nits
            ))
        })
        .collect();
    let _ = writeln!(json, "  \"sprites\": [\n{}\n  ]", sprites.join(",\n"));
    json.push('}');
    let name = std::mem::take(name);
    captures.step = Step::Ready {
        name,
        description: json,
    };
}

/// Something of the scene and its place.
type Placed<T> = (&'static T, &'static Position);

/// Writes the grading of `frame` into `json`, as Blender's compositor nodes name it: the Color Balance's white point
/// and lift, gamma and gain, the saturation, the vignette and the film grain.
fn describe_grading(json: &mut String, frame: &FramePostProcess) {
    let _ = writeln!(
        json,
        "  \"grading\": {{\"temperature_k\": {}, \"tint\": {}, \"lift_base\": {}, \"lift_color\": {}, \
         \"gamma_base\": {}, \"gamma_color\": {}, \"gain_base\": {}, \"gain_color\": {}, \"saturation\": {}, \
         \"vignette\": {}, \"film_grain\": {}}},",
        frame.temperature_k,
        frame.tint,
        frame.lift_base,
        color(frame.lift_color),
        frame.gamma_base,
        color(frame.gamma_color),
        frame.gain_base,
        color(frame.gain_color),
        frame.saturation,
        frame.vignette,
        frame.film_grain
    );
}

/// The lights at a place: an entity's point, spot and area light, if it has them, and its position.
type Bulb = (
    Option<&'static PointLight>,
    Option<&'static SpotLight>,
    Option<&'static AreaLight>,
    &'static Position,
);

/// Writes the lights that are on into `json`: the ambient light, the directional light, the point, spot and area
/// lights (`bulbs`).
fn describe_lights(
    json: &mut String,
    ambients: &Query<&AmbientLight>,
    suns: &Query<&DirectionalLight>,
    bulbs: &Query<Bulb>,
) {
    let ambient = ambients.iter().next().map_or_else(
        || "null".to_owned(),
        |ambient| {
            format!(
                "{{\"sky\": {}, \"ground\": {}, \"illuminance_lux\": {}}}",
                color(ambient.sky),
                color(ambient.ground),
                ambient.illuminance_lux
            )
        },
    );
    let _ = writeln!(json, "  \"ambient\": {ambient},");
    let sun = suns.iter().next().map_or_else(
        || "null".to_owned(),
        |sun| {
            format!(
                "{{\"color\": {}, \"illuminance_lux\": {}, \"direction\": {}}}",
                color(sun.color),
                sun.illuminance_lux,
                vector(sun.direction())
            )
        },
    );
    let _ = writeln!(json, "  \"sun\": {sun},");
    let points: Vec<String> = bulbs
        .iter()
        .filter_map(|(point, _, _, position)| point.map(|point| (point, position)))
        .map(|(point, position)| {
            format!(
                "    {{\"color\": {}, \"intensity_lm\": {}, \"range_m\": {}, \"position\": {}}}",
                color(point.color),
                point.intensity_lm,
                point.range_m,
                vector(position.current)
            )
        })
        .collect();
    let _ = writeln!(json, "  \"points\": [\n{}\n  ],", points.join(",\n"));
    let spots: Vec<String> = bulbs
        .iter()
        .filter_map(|(_, spot, _, position)| spot.map(|spot| (spot, position)))
        .map(|(spot, position)| {
            format!(
                "    {{\"color\": {}, \"intensity_lm\": {}, \"range_m\": {}, \"position\": {}, \"aim\": {}, \
                 \"cone_angle_rad\": {}, \"cone_blend\": {}}}",
                color(spot.color),
                spot.intensity_lm,
                spot.range_m,
                vector(position.current),
                vector(spot.aim()),
                spot.cone_angle,
                spot.cone_blend
            )
        })
        .collect();
    let _ = writeln!(json, "  \"spots\": [\n{}\n  ],", spots.join(",\n"));
    let areas: Vec<String> = bulbs
        .iter()
        .filter_map(|(_, _, area, position)| area.map(|area| (area, position)))
        .map(|(area, position)| {
            format!(
                "    {{\"color\": {}, \"intensity_lm\": {}, \"range_m\": {}, \"position\": {}, \"aim\": {}, \
                 \"right\": {}, \"width_m\": {}, \"height_m\": {}}}",
                color(area.color),
                area.intensity_lm,
                area.range_m,
                vector(position.current),
                vector(area.aim()),
                vector(area.right()),
                area.width_m,
                area.height_m
            )
        })
        .collect();
    let _ = writeln!(json, "  \"areas\": [\n{}\n  ],", areas.join(",\n"));
}

/// A volume carrying fog: its entity, the volume, its fog and its position, if it has one.
type FogVolume = (
    Entity,
    &'static Volume,
    &'static Fog,
    Option<&'static Position>,
);

/// Writes the fog volumes that are on into `json`, in the order they apply, and the engine's defaults they blend
/// from: each volume's shape, place, margin and the fields its fog names (`null` for the others).
fn describe_fogs(json: &mut String, fogs: &Query<FogVolume>) {
    let defaults = BlendedFog::DEFAULT;
    let _ = writeln!(
        json,
        "  \"fog_defaults\": {{\"density\": {}, \"height_m\": {}, \"falloff_m\": {}, \"color\": {}, \
         \"height_variation_m\": {}, \"density_variation\": {}, \"swirl_size_m\": {}}},",
        defaults.density,
        defaults.height_m,
        defaults.falloff_m,
        color(defaults.color),
        defaults.height_variation_m,
        defaults.density_variation,
        defaults.swirl_size_m
    );
    let mut ordered: Vec<_> = fogs.iter().collect();
    ordered.sort_by_key(|(entity, volume, _, _)| (volume.priority, *entity));
    let described: Vec<String> = ordered
        .into_iter()
        .map(|(_, volume, fog, position)| {
            let shape = match volume.shape {
                VolumeShape::Box { size_m, heading } => {
                    format!("\"size_m\": {}, \"heading_rad\": {heading}", vector(size_m))
                }
                VolumeShape::Cylinder { radius_m, height_m } => {
                    format!("\"radius_m\": {radius_m}, \"height_m\": {height_m}")
                }
                VolumeShape::Sphere { radius_m } => format!("\"radius_m\": {radius_m}"),
                VolumeShape::Everywhere => String::new(),
            };
            let shape = if shape.is_empty() {
                String::new()
            } else {
                format!(", {shape}")
            };
            format!(
                "    {{\"shape\": \"{}\"{shape}, \"position\": {}, \"margin_m\": {}, \"fog\": {{\"density\": {}, \
                 \"height_m\": {}, \"falloff_m\": {}, \"color\": {}, \"height_variation_m\": {}, \
                 \"density_variation\": {}, \"swirl_size_m\": {}}}}}",
                volume.shape.name(),
                position.map_or_else(|| "null".to_owned(), |p| vector(p.current)),
                volume.margin_m,
                named(fog.density),
                named(fog.height_m),
                named(fog.falloff_m),
                fog.color.map_or_else(|| "null".to_owned(), color),
                named(fog.height_variation_m),
                named(fog.density_variation),
                named(fog.swirl_size_m)
            )
        })
        .collect();
    let _ = writeln!(json, "  \"fogs\": [\n{}\n  ],", described.join(",\n"));
}

/// An optional value as JSON: `null` when not named.
fn named(value: Option<f32>) -> String {
    value.map_or_else(|| "null".to_owned(), |value| value.to_string())
}

/// A vector as JSON: `[x, y, z]`.
fn vector(vector: Vec3) -> String {
    format!("[{}, {}, {}]", vector.x, vector.y, vector.z)
}

/// A linear color as JSON: `[red, green, blue]`.
fn color(color: Color) -> String {
    format!("[{}, {}, {}]", color.red, color.green, color.blue)
}

/// The window's host: draws the game as the runner would, asks the renderer for the frame a capture is ready for,
/// and writes it with its description when it comes back. Closes the window once every shot is captured, or the
/// run of frames (`frame_run::render`).
pub struct CaptureHost {
    output: PathBuf,
    /// The capture whose frame is on its way back: its name and description.
    sent: Option<(String, String)>,
}

impl CaptureHost {
    /// Writes the captures into `output`.
    pub fn new(output: PathBuf) -> Self {
        Self { output, sent: None }
    }

    /// Writes the capture `name`: its `frame` and its `description`.
    fn write(&self, name: &str, description: &str, frame: &Texture) {
        let directory = self.output.join(name);
        let written = fs::create_dir_all(&directory)
            .map_err(|error| error.to_string())
            .and_then(|()| frame.encode_png().map_err(|error| error.to_string()))
            .and_then(|png| fs::write(directory.join(FRAME_FILE), png).map_err(|e| e.to_string()))
            .and_then(|()| {
                let description = format!(
                    "{{\n  \"size_px\": [{}, {}],{}",
                    frame.width(),
                    frame.height(),
                    &description[1..]
                );
                fs::write(directory.join(DESCRIPTION_FILE), description).map_err(|e| e.to_string())
            });
        match written {
            Ok(()) => info!("captured `{}`", directory.display()),
            Err(problem) => error!(
                "cannot write the capture `{}`: {problem}",
                directory.display()
            ),
        }
    }
}

impl Host for CaptureHost {
    fn open(&mut self, _: &Window, _: &Renderer) {}

    fn window_event(&mut self, _: &Window, _: &WindowEvent) -> bool {
        false
    }

    fn render(
        &mut self,
        window: &Window,
        app: &mut App,
        renderer: &mut Renderer,
    ) -> Result<HostFlow, fresnel_render::Error> {
        let world = app.world_mut();
        let has_run = |captures: &Captures| captures.run.is_some();
        if world.resource::<Captures>().is_some_and(has_run) {
            return frame_run::render(window, world, renderer, &self.output);
        }
        if let Some(captures) = world.resource_mut::<Captures>()
            && matches!(captures.step, Step::Ready { .. })
            && let Step::Ready { name, description } =
                std::mem::replace(&mut captures.step, Step::Sent)
        {
            renderer.capture_next_frame();
            self.sent = Some((name, description));
        }
        renderer.render(world)?;
        let Some(captures) = world.resource_mut::<Captures>() else {
            return Ok(HostFlow::Continue);
        };
        if let Some(frame) = renderer.take_captured_frame() {
            if let Some((name, description)) = self.sent.take() {
                self.write(&name, &description, &frame);
            }
            captures.step = Step::Idle;
        }
        let flow = if captures.is_finished {
            info!("every shot captured into `{}`", self.output.display());
            HostFlow::Exit
        } else {
            HostFlow::Continue
        };
        Ok(flow)
    }
}
