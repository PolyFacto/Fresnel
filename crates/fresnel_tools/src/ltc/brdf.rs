//! The engine's specular BRDF as the lighting computes it (`direct_light` in `fresnel_render`'s
//! `shaders/lighting.wgsl`): GGX, Smith's height-correlated visibility, Schlick's Fresnel kept apart. Here in double
//! precision, for a surface whose normal is +Z.

use std::f64::consts::PI;

use fresnel_core::math::{DVec2, DVec3};

/// The least roughness the lighting computes with (`MIN_ROUGHNESS` in `shaders/lighting.wgsl`): rougher than a
/// mirror, so that highlights stay steady.
pub(super) const MIN_ROUGHNESS: f64 = 0.045;

/// Smallest denominator of a sample's density: keeps grazing samples finite.
const MIN_DENOMINATOR: f64 = 1e-12;

/// GGX's alpha for `roughness`, as the lighting takes it: the roughness, at least [`MIN_ROUGHNESS`], squared.
pub(super) fn alpha(roughness: f64) -> f64 {
    let roughness = roughness.max(MIN_ROUGHNESS);
    roughness * roughness
}

/// GGX's distribution of microfacet normals: how many face `normal_dot_half`.
fn ggx_distribution(normal_dot_half: f64, alpha: f64) -> f64 {
    let alpha_squared = alpha * alpha;
    let f = (normal_dot_half * alpha_squared - normal_dot_half) * normal_dot_half + 1.0;
    alpha_squared / (PI * f * f)
}

/// Smith's visibility, height-correlated, for GGX, divided by the cosines of the microfacet model's denominator.
fn smith_visibility(normal_dot_view: f64, normal_dot_light: f64, alpha: f64) -> f64 {
    let alpha_squared = alpha * alpha;
    let view_term = normal_dot_light
        * (normal_dot_view * normal_dot_view * (1.0 - alpha_squared) + alpha_squared).sqrt();
    let light_term = normal_dot_view
        * (normal_dot_light * normal_dot_light * (1.0 - alpha_squared) + alpha_squared).sqrt();
    0.5 / (view_term + light_term)
}

/// The specular BRDF times the cosine of the light, Fresnel taken as 1, from `to_view` to `to_light` (unit
/// vectors), at `alpha`: 0 below the horizon.
pub(super) fn reflected(to_view: DVec3, to_light: DVec3, alpha: f64) -> f64 {
    if to_light.z <= 0.0 || to_view.z <= 0.0 {
        return 0.0;
    }
    let half_way = (to_view + to_light).normalize();
    ggx_distribution(half_way.z, alpha)
        * smith_visibility(to_view.z, to_light.z, alpha)
        * to_light.z
}

/// The share of Schlick's Fresnel that rises at grazing angles, `(1 − v·h)⁵`, from `to_view` to `to_light`.
pub(super) fn fresnel_weight(to_view: DVec3, to_light: DVec3) -> f64 {
    let half_way = (to_view + to_light).normalize();
    (1.0 - to_view.dot(half_way).max(0.0)).powi(5)
}

/// A direction of light reflected towards `to_view` drawn through GGX's normals at `alpha`, from `random`, two
/// numbers from 0 to 1.
pub(super) fn sample(to_view: DVec3, alpha: f64, random: DVec2) -> DVec3 {
    let phi = 2.0 * PI * random.x;
    let tan_squared = alpha * alpha * random.y / (1.0 - random.y).max(MIN_DENOMINATOR);
    let cos_theta = 1.0 / (1.0 + tan_squared).sqrt();
    let sin_theta = (1.0 - cos_theta * cos_theta).max(0.0).sqrt();
    let half_way = DVec3::new(sin_theta * phi.cos(), sin_theta * phi.sin(), cos_theta);
    half_way * (2.0 * to_view.dot(half_way)) - to_view
}

/// The density of [`sample`] drawing `to_light`, per steradian: 0 below the horizon.
pub(super) fn sample_density(to_view: DVec3, to_light: DVec3, alpha: f64) -> f64 {
    if to_light.z <= 0.0 || to_view.z <= 0.0 {
        return 0.0;
    }
    let half_way = (to_view + to_light).normalize();
    ggx_distribution(half_way.z, alpha) * half_way.z
        / (4.0 * to_view.dot(half_way)).max(MIN_DENOMINATOR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_least_roughness_is_the_lighting_s() {
        let shader = include_str!("../../../fresnel_render/src/shaders/lighting.wgsl");
        assert!(shader.contains(&format!("const MIN_ROUGHNESS: f32 = {MIN_ROUGHNESS};")));
        assert!((alpha(0.0) - MIN_ROUGHNESS * MIN_ROUGHNESS).abs() < f64::EPSILON);
        assert!((alpha(0.5) - 0.25).abs() < f64::EPSILON);
    }

    #[test]
    fn samples_are_drawn_as_their_density_says() {
        // The density integrates to the share of reflected directions above the horizon (at most 1: some reflect
        // below it), and its samples average the reflection's albedo as integrating over the hemisphere does.
        let to_view = DVec3::new(0.5, 0.0, 0.75_f64.sqrt());
        let alpha = alpha(0.5);
        let steps = 400;
        let mut density = 0.0;
        let mut albedo = 0.0;
        for row in 0..steps {
            let cos_theta = (row as f64 + 0.5) / steps as f64;
            let sin_theta = (1.0 - cos_theta * cos_theta).sqrt();
            for column in 0..2 * steps {
                let phi = PI * (column as f64 + 0.5) / steps as f64;
                let to_light = DVec3::new(sin_theta * phi.cos(), sin_theta * phi.sin(), cos_theta);
                let solid_angle = (1.0 / steps as f64) * (PI / steps as f64);
                density += sample_density(to_view, to_light, alpha) * solid_angle;
                albedo += reflected(to_view, to_light, alpha) * solid_angle;
            }
        }
        assert!(density > 0.9 && density < 1.0 + 1e-3, "{density}");
        let mut sampled = 0.0;
        for row in 0..steps {
            for column in 0..steps {
                let random = DVec2::new(
                    (column as f64 + 0.5) / steps as f64,
                    (row as f64 + 0.5) / steps as f64,
                );
                let to_light = sample(to_view, alpha, random);
                let pdf = sample_density(to_view, to_light, alpha);
                if pdf > 0.0 {
                    sampled += reflected(to_view, to_light, alpha) / pdf;
                }
            }
        }
        sampled /= (steps * steps) as f64;
        assert!((sampled / albedo - 1.0).abs() < 0.01, "{sampled} {albedo}");
    }
}
