//! The lights of the light test, switched on and off by the keys or by the shots, the exposure, metered from the
//! lights that are on, the fog volumes, the places with their own ambient light, the screen-space reflections, and the
//! camera, panned across the scene's grading volumes (docs/architecture/rendering.md#light-test).
//!
//! The scene's lights are taken stock of once its entities are spawned: its ambient light, its directional lights (one
//! at a time is on: the renderer uses a single one), its point lights, its spot lights, its area lights, what glows
//! (every animated sprite's emission), its fog volumes and its places (the volumes carrying an ambient light of their
//! own, ADR 0084). A light, a fog volume or a place switched off loses its component, kept here until it is switched
//! on again; the scene's ambient light goes dark instead, the renderer lighting a world without one with a white one.
//! The reflections are the quality's, kept here: switched off, the world's quality loses them.

use std::f32::consts::PI;

use fresnel_app::Position;
use fresnel_core::info;
use fresnel_core::math::{Vec2, Vec3};
use fresnel_ecs::{Commands, Component, Entity, Query, Res, ResMut, Resource, With, Without};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_render::{
    AmbientLight, AnimatedSprite, AreaLight, BlendedAmbientLight, Bloom, Camera, Color,
    DirectionalLight, Fog, PointLight, PostProcess, QualityPreset, RenderQuality, SpotLight,
    Tonemapping,
};
use fresnel_volumes::{Volume, VolumeEffect};

use crate::CAMERA_TARGET;

/// Steps of the exposure keys, in exposure values.
const EXPOSURE_STEP_EV: f32 = 0.5;
/// The exposure meter's constant: a white matte surface lit by the metered illuminance shows as white (1 in the
/// light buffer), middle grey as middle grey. `1 / (1.2 × 2^EV100)` turns luminance into what is shown, and a
/// white matte surface sends `E / π` (docs/architecture/rendering.md#lighting).
const METER_LUX_PER_UNIT: f32 = 1.2 * PI;
/// Rec. 709's luminance of each linear primary: how bright a light of a color is.
const LUMINANCE_WEIGHTS: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);
/// The bloom's intensity when the bloom key turns it on: the engine's default. Off at first, for the comparison
/// with Blender, which has none.
const BLOOM_ON: f32 = Bloom::DEFAULT_INTENSITY;
/// Meters of each step of the pan keys, along the screen's horizontal, and the most steps each way: the scene's
/// grading volumes stand 3 m from the camera's target on each side, their blend margins starting halfway.
const PAN_STEP_M: f32 = 0.5;
const PAN_STEPS: i32 = 6;
/// The pans, in steps, of the views captured after the shots: every light under the first directional light, deep
/// in the cold volume, at its margin's middle, then the same in the warm one.
const CAPTURED_PANS: [i32; 4] = [-PAN_STEPS, -PAN_STEPS / 2, PAN_STEPS / 2, PAN_STEPS];

const NEXT_SHOT: ButtonAction = ButtonAction::new("demo.next_shot");
const SWITCH_AMBIENT: ButtonAction = ButtonAction::new("demo.switch_ambient");
const SWITCH_SUN: ButtonAction = ButtonAction::new("demo.switch_sun");
const SWITCH_EMISSION: ButtonAction = ButtonAction::new("demo.switch_emission");
const SWITCH_FOG: ButtonAction = ButtonAction::new("demo.switch_fog");
const SWITCH_PLACES: ButtonAction = ButtonAction::new("demo.switch_places");
const SWITCH_REFLECTIONS: ButtonAction = ButtonAction::new("demo.switch_reflections");
const NEXT_SUN: ButtonAction = ButtonAction::new("demo.next_sun");
const BRIGHTER: ButtonAction = ButtonAction::new("demo.brighter");
const DARKER: ButtonAction = ButtonAction::new("demo.darker");
const NEXT_PRESET: ButtonAction = ButtonAction::new("demo.next_preset");
const NEXT_TONEMAPPING: ButtonAction = ButtonAction::new("demo.next_tonemapping");
const SWITCH_BLOOM: ButtonAction = ButtonAction::new("demo.switch_bloom");
const PAN_LEFT: ButtonAction = ButtonAction::new("demo.pan_left");
const PAN_RIGHT: ButtonAction = ButtonAction::new("demo.pan_right");
/// The switches of the lights at a place, the point lights, then the spot lights, then the area lights, each in the
/// scene's order: as many as keys 4 to 9.
const SWITCH_LIGHTS: [ButtonAction; 6] = [
    ButtonAction::new("demo.switch_light_1"),
    ButtonAction::new("demo.switch_light_2"),
    ButtonAction::new("demo.switch_light_3"),
    ButtonAction::new("demo.switch_light_4"),
    ButtonAction::new("demo.switch_light_5"),
    ButtonAction::new("demo.switch_light_6"),
];
/// The keys of [`SWITCH_LIGHTS`], from [`FIRST_LIGHT_KEY`] on.
const LIGHT_KEYS: [KeyCode; 6] = [
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

/// The digit of the first of the keys switching the lights at a place, the legend says.
pub const FIRST_LIGHT_KEY: usize = 4;

/// Binds the keys, by their place on the keyboard (the digits' row, and letters at the same place on QWERTY and
/// AZERTY keyboards): Space, 0 to 9, L, S, R, P, T, B and the arrows.
pub fn bind(bindings: &mut Bindings) {
    for (action, key) in [
        (NEXT_SHOT, KeyCode::Space),
        (SWITCH_AMBIENT, KeyCode::Digit1),
        (SWITCH_SUN, KeyCode::Digit2),
        (SWITCH_EMISSION, KeyCode::Digit3),
        (SWITCH_FOG, KeyCode::Digit0),
        (SWITCH_PLACES, KeyCode::KeyL),
        (SWITCH_REFLECTIONS, KeyCode::KeyR),
        (NEXT_SUN, KeyCode::KeyS),
        (BRIGHTER, KeyCode::ArrowUp),
        (DARKER, KeyCode::ArrowDown),
        (NEXT_PRESET, KeyCode::KeyP),
        (NEXT_TONEMAPPING, KeyCode::KeyT),
        (SWITCH_BLOOM, KeyCode::KeyB),
        (PAN_LEFT, KeyCode::ArrowLeft),
        (PAN_RIGHT, KeyCode::ArrowRight),
    ] {
        bindings.bind_button(action, ButtonInput::Key(key));
    }
    for (action, key) in SWITCH_LIGHTS.into_iter().zip(LIGHT_KEYS) {
        bindings.bind_button(action, ButtonInput::Key(key));
    }
}

/// A view of the scene to compare with Blender's: lights in clear air, a fog volume under the ambient light, lights
/// in every fog volume, lights and what the polished surfaces reflect of them, or a place under its own ambient
/// light.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shot {
    /// The lights of a shot in clear air.
    Clear(Lit),
    /// The fog volume of this index, in the scene's order, under the ambient light alone.
    Fog(usize),
    /// The lights of a shot in every fog volume: the light they scatter towards the camera.
    Fogged(Lit),
    /// The lights of a shot in clear air, with the screen-space reflections: Blender renders one glossy bounce.
    Reflected(Lit),
    /// The place of this index, in the scene's order, alone, under the ambient light alone, with the screen-space
    /// reflections: Blender renders the whole scene under that place's ambient light, to compare inside the place.
    Place(usize),
}

/// The lights of a [`Shot`]: one light alone, or every light under one of the directional lights.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lit {
    Ambient,
    /// The directional light of this index, in the scene's order.
    Sun(usize),
    /// The point light of this index, in the scene's order.
    Point(usize),
    /// The spot light of this index, in the scene's order.
    Spot(usize),
    /// The area light of this index, in the scene's order.
    Area(usize),
    Emission,
    /// Every light, under the directional light of this index.
    All(usize),
}

impl Lit {
    /// The name of the lights, for the screen.
    fn name(self) -> String {
        match self {
            Lit::Ambient => "the ambient light alone".to_owned(),
            Lit::Sun(sun) => format!("directional light {} alone", sun + 1),
            Lit::Point(point) => format!("point light {} alone", point + 1),
            Lit::Spot(spot) => format!("spot light {} alone", spot + 1),
            Lit::Area(area) => format!("area light {} alone", area + 1),
            Lit::Emission => "the emission alone".to_owned(),
            Lit::All(sun) => format!("every light, under directional light {}", sun + 1),
        }
    }
}

/// The scene's lights, as spawned: each entity and its light.
struct Inventory {
    ambient: Option<(Entity, AmbientLight)>,
    suns: Vec<(Entity, DirectionalLight)>,
    points: Vec<(Entity, PointLight)>,
    spots: Vec<(Entity, SpotLight)>,
    areas: Vec<(Entity, AreaLight)>,
    /// Every animated sprite that may glow (its emission layer says where), and how bright.
    emitters: Vec<(Entity, f32)>,
    fogs: Vec<(Entity, Fog)>,
    /// The places, in the order they apply: by priority, then in the scene's order.
    places: Vec<(Entity, Place)>,
}

/// A place of the scene: a volume carrying an ambient light of its own, and where it stands.
#[derive(Clone, Copy)]
pub struct Place {
    volume: Volume,
    pub light: AmbientLight,
    /// `None` for a global volume without a position.
    position: Option<Vec3>,
}

/// Which lights are on, and the exposure.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Switches {
    pub ambient: bool,
    pub sun: bool,
    /// The directional light used when the sun is on, by its index in the scene's order.
    pub sun_index: usize,
    pub points: Vec<bool>,
    pub spots: Vec<bool>,
    pub areas: Vec<bool>,
    pub emission: bool,
    pub fogs: Vec<bool>,
    pub places: Vec<bool>,
    /// Exposure values added to the meter's: the arrows' steps.
    pub compensation_ev: f32,
}

impl Switches {
    /// What is on, as a name for a file: `ambient+sun2+point1+spot1+area1+emission+fog1+place1`, `dark` when nothing
    /// is.
    pub fn slug(&self) -> String {
        let mut parts = Vec::new();
        if self.ambient {
            parts.push("ambient".to_owned());
        }
        if self.sun {
            parts.push(format!("sun{}", self.sun_index + 1));
        }
        for (kind, lights) in [
            ("point", &self.points),
            ("spot", &self.spots),
            ("area", &self.areas),
        ] {
            for (index, _) in lights.iter().enumerate().filter(|(_, on)| **on) {
                parts.push(format!("{kind}{}", index + 1));
            }
        }
        if self.emission {
            parts.push("emission".to_owned());
        }
        for (kind, volumes) in [("fog", &self.fogs), ("place", &self.places)] {
            for (index, _) in volumes.iter().enumerate().filter(|(_, on)| **on) {
                parts.push(format!("{kind}{}", index + 1));
            }
        }
        if parts.is_empty() {
            "dark".to_owned()
        } else {
            parts.join("+")
        }
    }
}

/// The look everywhere, below the scene's grading volumes: the meter sets its exposure, the bloom key its bloom.
pub struct MeteredLook;

impl Component for MeteredLook {}

/// The demo's lights: what the scene holds, what is on, the shot shown, the quality chosen, and where the camera is
/// panned.
pub struct Switchboard {
    inventory: Option<Inventory>,
    /// The quality the command line and the preset key chose: the world's, but for the reflections, which the
    /// switches turn off.
    quality: RenderQuality,
    /// Whether the screen-space reflections are on, where the quality has them.
    reflects: bool,
    switches: Switches,
    shots: Vec<Shot>,
    /// The index of the shot the switches were last set to.
    shot: usize,
    /// Whether the switches changed since they were last applied to the world.
    is_changed: bool,
    /// Steps of the pan keys from [`CAMERA_TARGET`], to the right when positive.
    pan_steps: i32,
}

impl Resource for Switchboard {}

impl Switchboard {
    /// The board of a scene not yet taken stock of, drawn at `quality`.
    pub fn new(quality: RenderQuality) -> Self {
        Self {
            inventory: None,
            quality,
            reflects: false,
            switches: Switches::default(),
            shots: Vec::new(),
            shot: 0,
            is_changed: false,
            pan_steps: 0,
        }
    }

    /// The quality the command line and the preset key chose, its reflections whether they are switched on or not.
    pub fn quality(&self) -> &RenderQuality {
        &self.quality
    }

    /// Whether the screen-space reflections are switched on.
    pub fn reflects(&self) -> bool {
        self.reflects
    }

    /// Whether the scene's lights have been taken stock of.
    pub fn is_ready(&self) -> bool {
        self.inventory.is_some()
    }

    pub fn switches(&self) -> &Switches {
        &self.switches
    }

    /// Every shot of the scene, in the order Space goes through them.
    pub fn shots(&self) -> &[Shot] {
        &self.shots
    }

    /// The index of the shot the switches were last set to.
    pub fn shot(&self) -> usize {
        self.shot
    }

    /// Meters the camera is panned from [`CAMERA_TARGET`], to the right when positive.
    pub fn pan_m(&self) -> f32 {
        self.pan_steps as f32 * PAN_STEP_M
    }

    /// How many views `--capture-all` captures: every shot, then every light panned across the grading volumes.
    pub fn views(&self) -> usize {
        self.shots.len() + CAPTURED_PANS.len()
    }

    /// Sets the switches and the pan to the view of index `index`, as [`views`](Self::views) counts them.
    pub fn select_view(&mut self, index: usize) {
        let shots = self.shots.len();
        let every_light = self
            .shots
            .iter()
            .position(|shot| matches!(shot, Shot::Clear(Lit::All(_))));
        match (index.checked_sub(shots), every_light) {
            (Some(pan), Some(every_light)) => {
                self.select(every_light);
                self.pan_steps = CAPTURED_PANS[pan];
            }
            _ => {
                self.select(index);
                self.pan_steps = 0;
            }
        }
    }

    /// What the view shows, as a name for a file: what is on ([`Switches::slug`]), the reflections if they are, then
    /// the pan, if any: `ambient+sun1+emission+reflections_pan-1.5m`.
    pub fn view_slug(&self) -> String {
        let mut lights = self.switches.slug();
        if self.reflects {
            lights.push_str("+reflections");
        }
        if self.pan_steps == 0 {
            lights
        } else {
            format!("{lights}_pan{:+}m", self.pan_m())
        }
    }

    /// Sets the switches to the shot of index `index` (modulo the shots' count), the exposure to the meter's.
    pub fn select(&mut self, index: usize) {
        let Some(inventory) = &self.inventory else {
            return;
        };
        self.shot = index % self.shots.len();
        let shot = self.shots[self.shot];
        let fogs = inventory.fogs.len();
        let (lit, fogs) = match shot {
            Shot::Clear(lit) | Shot::Reflected(lit) => (lit, vec![false; fogs]),
            Shot::Fog(fog) => (Lit::Ambient, (0..fogs).map(|index| index == fog).collect()),
            Shot::Fogged(lit) => (lit, vec![true; fogs]),
            Shot::Place(_) => (Lit::Ambient, vec![false; fogs]),
        };
        let places = (0..inventory.places.len())
            .map(|index| shot == Shot::Place(index))
            .collect();
        let all = matches!(lit, Lit::All(_));
        let on = |count, light: fn(usize) -> Lit| -> Vec<bool> {
            (0..count).map(|index| all || lit == light(index)).collect()
        };
        self.switches = Switches {
            ambient: matches!(lit, Lit::Ambient | Lit::All(_)),
            sun: matches!(lit, Lit::Sun(_) | Lit::All(_)),
            sun_index: match lit {
                Lit::Sun(index) | Lit::All(index) => index,
                _ => self.switches.sun_index,
            },
            points: on(inventory.points.len(), Lit::Point),
            spots: on(inventory.spots.len(), Lit::Spot),
            areas: on(inventory.areas.len(), Lit::Area),
            emission: matches!(lit, Lit::Emission | Lit::All(_)),
            fogs,
            places,
            compensation_ev: 0.0,
        };
        self.reflects = matches!(shot, Shot::Reflected(_) | Shot::Place(_));
        self.is_changed = true;
    }

    /// The name of the shot of index `index`, for the screen.
    pub fn shot_name(&self, index: usize) -> String {
        match self.shots[index] {
            Shot::Clear(lit) => lit.name(),
            Shot::Fog(fog) => format!("fog volume {} under the ambient light", fog + 1),
            Shot::Fogged(lit) => format!("{} in every fog volume", lit.name()),
            Shot::Reflected(lit) => format!("{} with reflections", lit.name()),
            Shot::Place(place) => format!("place {} under its own ambient light", place + 1),
        }
    }

    /// The directional lights of the scene, in its order.
    pub fn suns(&self) -> impl Iterator<Item = &DirectionalLight> {
        self.inventory
            .iter()
            .flat_map(|inventory| inventory.suns.iter().map(|(_, sun)| sun))
    }

    /// The point lights of the scene, in its order.
    pub fn points(&self) -> impl Iterator<Item = &PointLight> {
        self.inventory
            .iter()
            .flat_map(|inventory| inventory.points.iter().map(|(_, point)| point))
    }

    /// The spot lights of the scene, in its order.
    pub fn spots(&self) -> impl Iterator<Item = &SpotLight> {
        self.inventory
            .iter()
            .flat_map(|inventory| inventory.spots.iter().map(|(_, spot)| spot))
    }

    /// The area lights of the scene, in its order.
    pub fn areas(&self) -> impl Iterator<Item = &AreaLight> {
        self.inventory
            .iter()
            .flat_map(|inventory| inventory.areas.iter().map(|(_, area)| area))
    }

    /// The fog volumes of the scene, in its order.
    pub fn fogs(&self) -> impl Iterator<Item = &Fog> {
        self.inventory
            .iter()
            .flat_map(|inventory| inventory.fogs.iter().map(|(_, fog)| fog))
    }

    /// The places of the scene, in the order they apply.
    pub fn places(&self) -> impl Iterator<Item = &Place> {
        self.inventory
            .iter()
            .flat_map(|inventory| inventory.places.iter().map(|(_, place)| place))
    }

    /// The ambient light of the scene, if it has one.
    pub fn ambient(&self) -> Option<&AmbientLight> {
        self.inventory
            .as_ref()
            .and_then(|inventory| inventory.ambient.as_ref().map(|(_, ambient)| ambient))
    }

    /// The ambient light at `point`, as the switches leave it: the scene's, then each place that is on, by its weight
    /// there. The engine's before the scene's lights are taken stock of.
    pub fn ambient_at(&self, point: Vec3) -> BlendedAmbientLight {
        self.inventory
            .as_ref()
            .map_or_else(BlendedAmbientLight::default, |inventory| {
                ambient_at(inventory, &self.switches, point)
            })
    }

    /// The ambient light Blender's world stands for, which is the same everywhere, the camera looking at
    /// `camera_target`: that of the place of a place's shot, as it is inside it; that at the camera's target otherwise.
    pub fn reference_ambient(&self, camera_target: Vec3) -> BlendedAmbientLight {
        let place = match self.shots.get(self.shot) {
            Some(Shot::Place(place)) => self.places().nth(*place),
            _ => None,
        };
        let inside = place.and_then(|place| place.position);
        self.ambient_at(inside.unwrap_or(camera_target))
    }
}

/// The ambient light at `point`, the lights of `inventory` switched as `switches` says: the scene's light, dark when
/// off, then each place that is on, in the order they apply, by its weight there, as the renderer blends them.
fn ambient_at(inventory: &Inventory, switches: &Switches, point: Vec3) -> BlendedAmbientLight {
    let mut blended = BlendedAmbientLight::default();
    if let Some((_, ambient)) = inventory.ambient {
        shown_ambient(ambient, switches.ambient).blend_into(&mut blended, 1.0);
    }
    for ((_, place), _) in inventory
        .places
        .iter()
        .zip(&switches.places)
        .filter(|(_, on)| **on)
    {
        let weight = place.volume.weight(place.position, point);
        place.light.blend_into(&mut blended, weight);
    }
    blended
}

/// The scene's `ambient` light when `on`; off, the same light giving nothing: without an ambient light, the renderer
/// lights with a white one, and it is dark instead.
fn shown_ambient(ambient: AmbientLight, on: bool) -> AmbientLight {
    if on {
        ambient
    } else {
        AmbientLight {
            illuminance_lux: Some(0.0),
            ..ambient
        }
    }
}

/// An entity of the scene and one of what [`take_stock`] switches.
type Switched<T> = (Entity, &'static T);

/// The scene's own ambient light: that of an entity without a volume.
type SceneAmbient<'w> = Query<'w, Switched<AmbientLight>, Without<Volume>>;

/// A volume of the scene carrying an ambient light, and its position if it has one.
type PlaceVolume = (
    Entity,
    &'static AmbientLight,
    &'static Volume,
    Option<&'static Position>,
);

/// Takes stock of the scene's lights, glowing sprites, fog volumes and places once they are spawned, then shows the
/// first shot (presentation).
pub fn take_stock(
    mut board: ResMut<Switchboard>,
    ambients: (SceneAmbient, Query<PlaceVolume>),
    suns: Query<(Entity, &DirectionalLight)>,
    points: Query<(Entity, &PointLight)>,
    spots: Query<(Entity, &SpotLight)>,
    areas: Query<(Entity, &AreaLight)>,
    sprites: (Query<Switched<AnimatedSprite>>, Query<Switched<Fog>>),
) {
    let (sprites, fogs) = sprites;
    let (ambients, places) = ambients;
    let mut places = sorted(places.iter().map(|(entity, light, volume, position)| {
        let place = Place {
            volume: *volume,
            light: *light,
            position: position.map(|position| position.current),
        };
        (entity, place)
    }));
    places.sort_by_key(|(_, place)| place.volume.priority);
    let has_lights = ambients.iter().next().is_some()
        || suns.iter().next().is_some()
        || points.iter().next().is_some()
        || spots.iter().next().is_some()
        || areas.iter().next().is_some();
    if board.is_ready() || !has_lights {
        return;
    }
    let inventory = Inventory {
        ambient: sorted(ambients.iter().map(|(e, a)| (e, *a)))
            .into_iter()
            .next(),
        suns: sorted(suns.iter().map(|(e, s)| (e, *s))),
        points: sorted(points.iter().map(|(e, p)| (e, *p))),
        spots: sorted(spots.iter().map(|(e, s)| (e, *s))),
        areas: sorted(areas.iter().map(|(e, a)| (e, *a))),
        emitters: sprites
            .iter()
            .filter(|(_, sprite)| sprite.emission_nits > 0.0)
            .map(|(entity, sprite)| (entity, sprite.emission_nits))
            .collect(),
        fogs: sorted(fogs.iter().map(|(e, f)| (e, *f))),
        places,
    };
    info!(
        "light test: {}, {}, {}, {}, {}, {} whose emission is switched, {}, {}",
        counted(usize::from(inventory.ambient.is_some()), "ambient light"),
        counted(inventory.suns.len(), "directional light"),
        counted(inventory.points.len(), "point light"),
        counted(inventory.spots.len(), "spot light"),
        counted(inventory.areas.len(), "area light"),
        counted(inventory.emitters.len(), "sprite"),
        counted(inventory.fogs.len(), "fog volume"),
        counted(inventory.places.len(), "place")
    );
    board.shots = shots(&inventory);
    board.inventory = Some(inventory);
    board.select(0);
}

/// `count` `noun`s, the noun in the singular for one.
fn counted(count: usize, noun: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {noun}{plural}")
}

/// Every shot of a scene holding `inventory`: each light alone, then every light under each directional light, then
/// each fog volume under the ambient light; then, if it has fog volumes, each light but the ambient one and the
/// emission (the fog volumes' own shots show the first, the second lights nothing) alone in every fog volume, then
/// every light under the first directional light in them; then, with reflections, the emission alone, and every light
/// under each directional light; then each place under its own ambient light.
fn shots(inventory: &Inventory) -> Vec<Shot> {
    let suns = 0..inventory.suns.len();
    let lights = || {
        suns.clone()
            .map(Lit::Sun)
            .chain((0..inventory.points.len()).map(Lit::Point))
            .chain((0..inventory.spots.len()).map(Lit::Spot))
            .chain((0..inventory.areas.len()).map(Lit::Area))
    };
    let fogged = lights().chain(suns.clone().take(1).map(Lit::All));
    let has_fog = !inventory.fogs.is_empty();
    let emission = (!inventory.emitters.is_empty()).then_some(Lit::Emission);
    let reflected = emission.into_iter().chain(suns.clone().map(Lit::All));
    inventory
        .ambient
        .iter()
        .map(|_| Lit::Ambient)
        .chain(lights())
        .chain(emission)
        .chain(suns.clone().map(Lit::All))
        .map(Shot::Clear)
        .chain((0..inventory.fogs.len()).map(Shot::Fog))
        .chain(fogged.filter(|_| has_fog).map(Shot::Fogged))
        .chain(reflected.map(Shot::Reflected))
        .chain((0..inventory.places.len()).map(Shot::Place))
        .collect()
}

/// Applies the keys pressed since the previous frame (presentation).
pub fn control(
    actions: Res<Actions>,
    mut board: ResMut<Switchboard>,
    mut tonemapping: ResMut<Tonemapping>,
    mut camera: ResMut<Camera>,
    mut looks: Query<&mut PostProcess, With<MeteredLook>>,
) {
    if !board.is_ready() {
        return;
    }
    if actions.just_pressed(NEXT_SHOT) {
        let next = board.shot + 1;
        board.select(next);
        info!("shot {}: {}", board.shot + 1, board.shot_name(board.shot));
    }
    let suns = board.suns().count();
    let switches = &mut board.switches;
    let before = switches.clone();
    switches.ambient ^= actions.just_pressed(SWITCH_AMBIENT);
    switches.sun ^= actions.just_pressed(SWITCH_SUN);
    switches.emission ^= actions.just_pressed(SWITCH_EMISSION);
    for (action, volumes) in [
        (SWITCH_FOG, &mut switches.fogs),
        (SWITCH_PLACES, &mut switches.places),
    ] {
        if actions.just_pressed(action) {
            // All on, unless some were: then all off.
            let on = !volumes.iter().any(|on| *on);
            volumes.fill(on);
        }
    }
    let lights = switches
        .points
        .iter_mut()
        .chain(&mut switches.spots)
        .chain(&mut switches.areas);
    for (on, action) in lights.zip(SWITCH_LIGHTS) {
        *on ^= actions.just_pressed(action);
    }
    if actions.just_pressed(NEXT_SUN) && suns > 0 {
        switches.sun_index = (switches.sun_index + 1) % suns;
    }
    if actions.just_pressed(BRIGHTER) {
        switches.compensation_ev -= EXPOSURE_STEP_EV;
    }
    if actions.just_pressed(DARKER) {
        switches.compensation_ev += EXPOSURE_STEP_EV;
    }
    if *switches != before {
        board.is_changed = true;
    }
    if actions.just_pressed(SWITCH_REFLECTIONS) {
        board.reflects = !board.reflects;
        board.is_changed = true;
    }
    if actions.just_pressed(NEXT_PRESET) {
        let next = board
            .quality
            .preset()
            .map_or(QualityPreset::DEFAULT, |preset| {
                let index = QualityPreset::ALL.iter().position(|p| *p == preset);
                QualityPreset::ALL[index.map_or(0, |index| (index + 1) % QualityPreset::ALL.len())]
            });
        board.quality = next.quality();
        board.is_changed = true;
        info!("quality preset: {next:?}");
    }
    if actions.just_pressed(NEXT_TONEMAPPING) {
        *tonemapping = match *tonemapping {
            Tonemapping::AgX => Tonemapping::AcesFilmic,
            Tonemapping::AcesFilmic => Tonemapping::AgX,
        };
        info!("tonemapping: {:?}", *tonemapping);
    }
    if actions.just_pressed(SWITCH_BLOOM) {
        for look in looks.iter_mut() {
            let is_on = look
                .bloom_intensity
                .is_some_and(|intensity| intensity > 0.0);
            let intensity = if is_on { 0.0 } else { BLOOM_ON };
            look.bloom_intensity = Some(intensity);
            info!("bloom intensity: {intensity}");
        }
    }
    let pan =
        i32::from(actions.just_pressed(PAN_RIGHT)) - i32::from(actions.just_pressed(PAN_LEFT));
    let pan_steps = (board.pan_steps + pan).clamp(-PAN_STEPS, PAN_STEPS);
    if pan_steps != board.pan_steps {
        board.pan_steps = pan_steps;
        info!("camera panned {:+} m", board.pan_m());
    }
    let right = camera.angle.ground_direction(Vec2::X).extend(0.0);
    camera.target = CAMERA_TARGET + right * board.pan_m();
}

/// Gives the lights, fog volumes and places that are on their component, takes it from the others, sets the sprites'
/// emission, the quality (its reflections if they are on) and the exposure, metered at [`CAMERA_TARGET`] wherever the
/// camera is panned, when the switches changed (presentation).
pub fn apply(
    mut board: ResMut<Switchboard>,
    mut quality: ResMut<RenderQuality>,
    mut looks: Query<&mut PostProcess, With<MeteredLook>>,
    positions: Query<(Entity, &Position)>,
    mut sprites: Query<(Entity, &mut AnimatedSprite)>,
    mut commands: Commands,
) {
    if !std::mem::take(&mut board.is_changed) {
        return;
    }
    let Some(inventory) = &board.inventory else {
        return;
    };
    let switches = &board.switches;
    *quality = RenderQuality {
        reflections: board.quality.reflections.filter(|_| board.reflects),
        ..board.quality
    };
    if let Some((entity, ambient)) = inventory.ambient {
        commands.insert(entity, shown_ambient(ambient, switches.ambient));
    }
    for (index, (entity, sun)) in inventory.suns.iter().enumerate() {
        switch(
            &mut commands,
            *entity,
            *sun,
            switches.sun && index == switches.sun_index,
        );
    }
    for ((entity, point), on) in inventory.points.iter().zip(&switches.points) {
        switch(&mut commands, *entity, *point, *on);
    }
    for ((entity, spot), on) in inventory.spots.iter().zip(&switches.spots) {
        switch(&mut commands, *entity, *spot, *on);
    }
    for ((entity, area), on) in inventory.areas.iter().zip(&switches.areas) {
        switch(&mut commands, *entity, *area, *on);
    }
    for ((entity, fog), on) in inventory.fogs.iter().zip(&switches.fogs) {
        switch(&mut commands, *entity, *fog, *on);
    }
    for ((entity, place), on) in inventory.places.iter().zip(&switches.places) {
        switch(&mut commands, *entity, place.light, *on);
    }
    for (entity, sprite) in sprites.iter_mut() {
        if let Some((_, nits)) = inventory.emitters.iter().find(|(e, _)| *e == entity) {
            sprite.emission_nits = if switches.emission { *nits } else { 0.0 };
        }
    }
    let position = |entity| {
        positions
            .iter()
            .find(|(e, _)| *e == entity)
            .map_or(Vec3::ZERO, |(_, p)| p.current)
    };
    let metered = metered_lux(inventory, switches, CAMERA_TARGET, position);
    let lux = if metered > 0.0 {
        metered
    } else {
        // Nothing lit (the emission alone): the exposure of every light, under the chosen directional light.
        let all = Switches {
            ambient: true,
            sun: true,
            points: vec![true; inventory.points.len()],
            spots: vec![true; inventory.spots.len()],
            areas: vec![true; inventory.areas.len()],
            ..switches.clone()
        };
        metered_lux(inventory, &all, CAMERA_TARGET, position)
    };
    let ev100 = (lux.max(f32::MIN_POSITIVE) / METER_LUX_PER_UNIT).log2() + switches.compensation_ev;
    for look in looks.iter_mut() {
        look.exposure_ev100 = Some(ev100);
    }
}

/// Gives `entity` its `light` when `on`, takes it away otherwise.
fn switch<L: fresnel_ecs::Component + Copy>(
    commands: &mut Commands,
    entity: Entity,
    light: L,
    on: bool,
) {
    if on {
        commands.insert(entity, light);
    } else {
        commands.remove::<L>(entity);
    }
}

/// `lights` sorted by their entities: the scene's order.
fn sorted<L: Copy>(lights: impl Iterator<Item = (Entity, L)>) -> Vec<(Entity, L)> {
    let mut lights: Vec<(Entity, L)> = lights.collect();
    lights.sort_by_key(|(entity, _)| entity.index());
    lights
}

/// The illuminance at `target` from the lights `switches` turns on, weighted by their colors' luminance: what an
/// incident light meter held there, facing each light, reads. `position` gives an entity's place.
fn metered_lux(
    inventory: &Inventory,
    switches: &Switches,
    target: Vec3,
    position: impl Fn(Entity) -> Vec3,
) -> f32 {
    let brightness =
        |color: Color| Vec3::new(color.red, color.green, color.blue).dot(LUMINANCE_WEIGHTS);
    let around = ambient_at(inventory, switches, target);
    let ambient = around.illuminance_lux * brightness(around.sky);
    let sun = inventory
        .suns
        .get(switches.sun_index)
        .filter(|_| switches.sun)
        .map_or(0.0, |(_, sun)| sun.illuminance_lux * brightness(sun.color));
    // A light of `intensity_cd` and `range_m` at `at`: its illuminance at the target, as the lighting fades it.
    let lamp = |at: Vec3, intensity_cd: f32, range_m: f32| {
        let distance_squared = at.distance_squared(target);
        let reach = distance_squared / (range_m * range_m);
        let fade = (1.0 - reach * reach).clamp(0.0, 1.0);
        intensity_cd * fade * fade / distance_squared
    };
    // A bare bulb of `intensity_lm`: its lumens spread over the sphere.
    let bulb =
        |at: Vec3, intensity_lm: f32, range_m: f32| lamp(at, intensity_lm / (4.0 * PI), range_m);
    let points: f32 = inventory
        .points
        .iter()
        .zip(&switches.points)
        .filter(|(_, on)| **on)
        .map(|((entity, point), _)| {
            bulb(position(*entity), point.intensity_lm, point.range_m) * brightness(point.color)
        })
        .sum();
    let spots: f32 = inventory
        .spots
        .iter()
        .zip(&switches.spots)
        .filter(|(_, on)| **on)
        .map(|((entity, spot), _)| {
            let at = position(*entity);
            let cone = spot.cone_mask((target - at).normalize_or_zero());
            bulb(at, spot.intensity_lm, spot.range_m) * cone * brightness(spot.color)
        })
        .sum();
    // An area light, seen from afar from its center: Φ / π candelas along its normal, falling with the cosine.
    let areas: f32 = inventory
        .areas
        .iter()
        .zip(&switches.areas)
        .filter(|(_, on)| **on)
        .map(|((entity, area), _)| {
            let at = position(*entity);
            let facing = area.aim().dot((target - at).normalize_or_zero()).max(0.0);
            lamp(at, area.intensity_lm / PI * facing, area.range_m) * brightness(area.color)
        })
        .sum();
    ambient + sun + points + spots + areas
}
