//! The text over the light test: the shot, which lights, fog volumes and places are on and their keys, the exposure, the pan
//! and the look, as the volumes blend it at the camera's target. Gone while a capture settles, so that the captured
//! frame shows the scene alone.

use std::fmt::Write as _;

use fresnel_core::math::{Vec2, Vec3};
use fresnel_ecs::{Res, ResMut};
use fresnel_render::{
    BlendedAmbientLight, BlendedFog, Camera, Color, FramePostProcess, ScreenText, TextPlacement,
    Tonemapping,
};

use crate::capture::Captures;
use crate::switchboard::{FIRST_LIGHT_KEY, Switchboard};

/// The legend's place: the window's top-left corner, small.
const PLACEMENT: TextPlacement = TextPlacement {
    anchor: Vec2::ZERO,
    margin: 4.0,
    size: 1,
};
/// The legend's color: light grey, readable over the lit scene and the dark.
const TEXT_COLOR: Color = Color::new(0.85, 0.85, 0.85);
/// A share's percents: a fog's density's variation shows as one.
const PERCENT: f32 = 100.0;

/// Writes the legend, or clears it while a capture is on its way (presentation).
pub fn write(
    board: Res<Switchboard>,
    captures: Res<Captures>,
    look: (Res<FramePostProcess>, Res<Tonemapping>, Res<Camera>),
    mut text: ResMut<ScreenText>,
) {
    text.clear();
    if captures.is_busy() || !board.is_ready() {
        return;
    }
    let (frame, tonemapping, camera) = look;
    let quality = board.quality();
    let switches = board.switches();
    let mut legend = format!(
        "Shot {}/{} (Space): {}\n",
        board.shot() + 1,
        board.shots().len(),
        board.shot_name(board.shot())
    );
    if let Some(ambient) = board.ambient() {
        let _ = writeln!(
            legend,
            "1 ambient     {}  {} lux",
            on(switches.ambient),
            lux(ambient.illuminance_lux)
        );
    }
    let suns = board.suns().count();
    if let Some(sun) = board.suns().nth(switches.sun_index) {
        let _ = writeln!(
            legend,
            "2 sun         {}  directional light {}/{suns} (S): {} lux, {:.0} deg high",
            on(switches.sun),
            switches.sun_index + 1,
            sun.illuminance_lux,
            sun.elevation.to_degrees()
        );
    }
    let _ = writeln!(legend, "3 emission    {}", on(switches.emission));
    write_lamps(&mut legend, &board);
    write_fogs(&mut legend, &board);
    write_places(&mut legend, &board, camera.target);
    let reflections = quality.reflections.map_or_else(
        || "none at this quality".to_owned(),
        |quality| quality.to_string(),
    );
    let _ = writeln!(
        legend,
        "R reflections {}  {reflections}",
        on(board.reflects())
    );
    let preset = quality
        .preset()
        .map_or_else(|| "custom".to_owned(), |preset| format!("{preset:?}"));
    let _ = writeln!(
        legend,
        "EV100 {:.1} (meter {:+.1}, up/down)  T {tonemapping:?}  P {preset}  B bloom {}  F4 debug views  \
         C capture",
        frame.exposure_ev100,
        switches.compensation_ev,
        if frame.bloom_intensity > 0.0 {
            "on"
        } else {
            "off"
        },
        tonemapping = *tonemapping
    );
    let _ = write!(
        legend,
        "Pan {:+.1} m (left/right): white point {:.0} K, tint {:.0}, gain {:.2}, saturation {:.2}",
        board.pan_m(),
        frame.temperature_k,
        frame.tint,
        frame.gain_base,
        frame.saturation
    );
    text.write(legend, PLACEMENT, TEXT_COLOR);
}

/// Writes a line per point, spot and area light, with its key: they take the keys from 4 on, in that order.
fn write_lamps(legend: &mut String, board: &Switchboard) {
    let switches = board.switches();
    let points = board.points().zip(&switches.points).enumerate();
    for (index, (point, is_on)) in points {
        let _ = writeln!(
            legend,
            "{} point {}     {}  {} lm, range {} m",
            FIRST_LIGHT_KEY + index,
            index + 1,
            on(*is_on),
            point.intensity_lm,
            point.range_m
        );
    }
    let first_spot_key = FIRST_LIGHT_KEY + switches.points.len();
    for (index, (spot, is_on)) in board.spots().zip(&switches.spots).enumerate() {
        let _ = writeln!(
            legend,
            "{} spot {}      {}  {} lm, range {} m, cone {:.0} deg, blend {}",
            first_spot_key + index,
            index + 1,
            on(*is_on),
            spot.intensity_lm,
            spot.range_m,
            spot.cone_angle.to_degrees(),
            spot.cone_blend
        );
    }
    let first_area_key = first_spot_key + switches.spots.len();
    for (index, (area, is_on)) in board.areas().zip(&switches.areas).enumerate() {
        let _ = writeln!(
            legend,
            "{} area {}      {}  {} lm, range {} m, {} x {} m, {:.0} cd/m2",
            first_area_key + index,
            index + 1,
            on(*is_on),
            area.intensity_lm,
            area.range_m,
            area.width_m,
            area.height_m,
            area.luminance_nits()
        );
    }
}

/// Writes a line per fog volume, its fields unnamed as the engine's defaults: 0 switches them all.
fn write_fogs(legend: &mut String, board: &Switchboard) {
    let switches = board.switches();
    for (index, (fog, is_on)) in board.fogs().zip(&switches.fogs).enumerate() {
        let _ = writeln!(
            legend,
            "0 fog {}       {}  density {} by {} %, height {} by {} m, falloff {} m, swirls {} m",
            index + 1,
            on(*is_on),
            fog.density.unwrap_or(BlendedFog::DEFAULT.density),
            fog.density_variation
                .unwrap_or(BlendedFog::DEFAULT.density_variation)
                * PERCENT,
            fog.height_m.unwrap_or(BlendedFog::DEFAULT.height_m),
            fog.height_variation_m
                .unwrap_or(BlendedFog::DEFAULT.height_variation_m),
            fog.falloff_m.unwrap_or(BlendedFog::DEFAULT.falloff_m),
            fog.swirl_size_m.unwrap_or(BlendedFog::DEFAULT.swirl_size_m)
        );
    }
}

/// Writes a line per place, then the ambient light the places leave at `camera_target`: L switches them all.
fn write_places(legend: &mut String, board: &Switchboard, camera_target: Vec3) {
    let switches = board.switches();
    for (index, (place, is_on)) in board.places().zip(&switches.places).enumerate() {
        let _ = writeln!(
            legend,
            "L place {}     {}  {} lux",
            index + 1,
            on(*is_on),
            lux(place.light.illuminance_lux)
        );
    }
    if switches.places.contains(&true) {
        let _ = writeln!(
            legend,
            "  ambient light at the camera's target: {:.1} lux",
            board.ambient_at(camera_target).illuminance_lux
        );
    }
}

/// An ambient light's illuminance, the engine's default where the light does not name it.
fn lux(illuminance_lux: Option<f32>) -> f32 {
    illuminance_lux.unwrap_or_else(|| BlendedAmbientLight::default().illuminance_lux)
}

/// How the legend shows a switch.
fn on(is_on: bool) -> &'static str {
    if is_on { "ON " } else { "off" }
}
