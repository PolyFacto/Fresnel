//! Renders a primitive of a material into the image of its sprite and its three maps, as the
//! renderer of the engine reads them.
//!
//! Each pixel of the image is one reference pixel, through the projection of the demo. The lines
//! of sight of a pixel are those of the engine, along the direction of its depth: the shape they
//! meet is where it projects on the screen, and its depth there is the one the renderer gives it.

use fresnel_engine::math::ScreenPos;
use fresnel_engine::math::glam::{DVec3, Mat3, Vec3};
use fresnel_engine::prelude::{IsoProjection, WorldPos};
use fresnel_engine::render::{DEPTH_MAP_ZERO, depth_map_sample, normal_map_texel, world_to_camera};

use crate::catalogue::{Material, Primitive};
use crate::shapes::{Hit, Ray};

/// How many samples a pixel takes across and down, for the edges of the shapes.
const SAMPLES_PER_SIDE: u32 = 4;
/// The bytes of a pixel of an RGBA image.
const RGBA_BYTES: usize = 4;
/// How many fully transparent pixels at least surround the shape, so that the filtering of the
/// engine never reaches the edge of the image.
const MARGIN_PX: i32 = 2;
/// The centre of a pixel, from its top left corner, across and down, in pixels.
const PIXEL_CENTRE: f64 = 0.5;
/// The corners of a box: one bit of their index per axis picks its low or its high side.
const BOX_CORNERS: u32 = 8;

/// The image of a sprite and its maps, each of `width` × `height` pixels, row by row.
pub(crate) struct Rendered {
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// The pixel of the image on the world position of the sprite, from its top left corner.
    pub(crate) anchor_px: (u32, u32),
    /// The image: the colour of the material, in sRGB, and the part of each pixel the shape
    /// covers as its alpha.
    pub(crate) color: Vec<u8>,
    /// The normal map, in RGBA: the pixels the shape does not cover are fully transparent.
    pub(crate) normal: Vec<u8>,
    /// The ORM map, in RGBA: the pixels the shape does not cover are fully transparent.
    pub(crate) orm: Vec<u8>,
    /// The depth map, one sample per pixel.
    pub(crate) depth: Vec<u16>,
}

/// Renders `primitive` in `material` through `projection`.
pub(crate) fn render(
    primitive: &Primitive,
    material: &Material,
    projection: &IsoProjection,
) -> Rendered {
    let (width, height, anchor_px) = layout(primitive, projection);
    let view = View::new(projection);
    let slope = f64::from(primitive.orientation.depth_slope(projection));
    let pixels = width as usize * height as usize;
    let mut rendered = Rendered {
        width,
        height,
        anchor_px,
        color: Vec::with_capacity(pixels * RGBA_BYTES),
        normal: Vec::with_capacity(pixels * RGBA_BYTES),
        orm: Vec::with_capacity(pixels * RGBA_BYTES),
        depth: Vec::with_capacity(pixels),
    };
    let anchor = (f64::from(anchor_px.0), f64::from(anchor_px.1));
    for row in 0..height {
        for column in 0..width {
            // The pixel, from the anchor of the sprite, which projects the origin of the world.
            let left = f64::from(column) - anchor.0;
            let top = f64::from(row) - anchor.1;
            let pixel = view.pixel(primitive, left, top);
            if pixel.covered == 0 {
                rendered.color.extend_from_slice(&[0; RGBA_BYTES]);
                rendered.normal.extend_from_slice(&[0; RGBA_BYTES]);
                rendered.orm.extend_from_slice(&[0; RGBA_BYTES]);
                rendered.depth.push(DEPTH_MAP_ZERO);
                continue;
            }
            let [red, green, blue] = material.color;
            rendered
                .color
                .extend_from_slice(&[red, green, blue, coverage_alpha(pixel.covered)]);
            rendered
                .normal
                .extend_from_slice(&normal_map_texel(pixel.normal_sum));
            // The shapes are convex and alone: nothing hides the ambient light from them.
            rendered.orm.extend_from_slice(&[
                u8::MAX,
                material.roughness,
                material.metallic,
                u8::MAX,
            ]);
            // The depth the sprite gives the centre of the pixel, then the one of the model there.
            let sprite_depth = slope * (top + PIXEL_CENTRE);
            #[expect(
                clippy::cast_possible_truncation,
                reason = "the depth maps hold depths of a few tiles, far within an `f32`"
            )]
            let added = (pixel.depth - sprite_depth) as f32;
            rendered.depth.push(depth_map_sample(added));
        }
    }
    rendered
}

/// The width and the height of the image of `primitive`, and the pixel of its anchor.
///
/// The image holds the screen rectangle of the box around the shape, which holds the shape, with
/// a margin. It is as wide on both sides of the anchor, so that the anchor of its sprite is in the
/// middle of its width.
fn layout(primitive: &Primitive, projection: &IsoProjection) -> (u32, u32, (u32, u32)) {
    let (min, max) = primitive.shape.bounds();
    let corners = (0..BOX_CORNERS).map(|corner| {
        let pick =
            |bit: u32, low: f64, high: f64| if corner & (1 << bit) == 0 { low } else { high };
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the corners are a few tiles from the origin, far within an `f32`"
        )]
        let position = Vec3::new(
            pick(0, min.x, max.x) as f32,
            pick(1, min.y, max.y) as f32,
            pick(2, min.z, max.z) as f32,
        );
        projection.to_screen(WorldPos(position)).0
    });
    let (mut half_width, mut top, mut bottom) = (0.0_f32, 0.0_f32, 0.0_f32);
    for corner in corners {
        half_width = half_width.max(corner.x.abs());
        top = top.min(corner.y);
        bottom = bottom.max(corner.y);
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the images are a few hundred pixels wide and high"
    )]
    let [half_width, top, bottom] =
        [half_width.ceil(), top.floor(), bottom.ceil()].map(|px| px as i32);
    let half_width = half_width + MARGIN_PX;
    let (top, bottom) = (top - MARGIN_PX, bottom + MARGIN_PX);
    let unsigned =
        |px: i32| u32::try_from(px).expect("the image is below the anchor and to its right");
    (
        unsigned(2 * half_width),
        unsigned(bottom - top),
        (unsigned(half_width), unsigned(-top)),
    )
}

/// The alpha of a pixel of which `covered` samples meet the shape.
fn coverage_alpha(covered: u32) -> u8 {
    let samples = SAMPLES_PER_SIDE * SAMPLES_PER_SIDE;
    let alpha = (covered * u32::from(u8::MAX) + samples / 2) / samples;
    u8::try_from(alpha).expect("at most every sample meets the shape")
}

/// What a pixel of the image sees of the shape.
struct Pixel {
    /// How many of its samples meet the shape.
    covered: u32,
    /// The sum of the normals of the shape at its samples, in the space of the camera.
    normal_sum: Vec3,
    /// The depth of the shape at its centre, or at its sample nearest to it when the line of sight
    /// through its centre misses the shape.
    depth: f64,
}

/// The lines of sight of the projection.
struct View {
    projection: IsoProjection,
    /// The direction towards the camera, along which a point keeps its pixel, of length 1: the
    /// depth of a point is its dot product with it.
    towards_camera: DVec3,
    to_camera: Mat3,
}

impl View {
    fn new(projection: &IsoProjection) -> Self {
        let depth_of = |axis: Vec3| f64::from(projection.depth(WorldPos(axis)));
        Self {
            projection: *projection,
            towards_camera: DVec3::new(depth_of(Vec3::X), depth_of(Vec3::Y), depth_of(Vec3::Z)),
            to_camera: world_to_camera(projection),
        }
    }

    /// The line of sight through the screen point `(x, y)`, from the anchor.
    fn ray(&self, x: f64, y: f64) -> Ray {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the points are a few hundred pixels from the anchor, exact in an `f32`"
        )]
        let ground = self
            .projection
            .to_world(ScreenPos::new(x as f32, y as f32), 0.0);
        Ray {
            origin: ground.0.as_dvec3(),
            direction: self.towards_camera,
        }
    }

    fn depth(&self, ray: Ray, hit: Hit) -> f64 {
        ray.at(hit.t).dot(self.towards_camera)
    }

    /// What the pixel whose top left corner is `(left, top)` from the anchor sees of the shape of
    /// `primitive`.
    fn pixel(&self, primitive: &Primitive, left: f64, top: f64) -> Pixel {
        let samples = f64::from(SAMPLES_PER_SIDE);
        let mut pixel = Pixel {
            covered: 0,
            normal_sum: Vec3::ZERO,
            depth: 0.0,
        };
        let mut nearest = f64::INFINITY;
        for down in 0..SAMPLES_PER_SIDE {
            for across in 0..SAMPLES_PER_SIDE {
                let offset = (
                    (f64::from(across) + PIXEL_CENTRE) / samples,
                    (f64::from(down) + PIXEL_CENTRE) / samples,
                );
                let ray = self.ray(left + offset.0, top + offset.1);
                let Some(hit) = primitive.shape.hit(ray) else {
                    continue;
                };
                pixel.covered += 1;
                pixel.normal_sum += self.to_camera * hit.normal.as_vec3();
                let (dx, dy) = (offset.0 - PIXEL_CENTRE, offset.1 - PIXEL_CENTRE);
                let distance = dx * dx + dy * dy;
                if distance < nearest {
                    nearest = distance;
                    pixel.depth = self.depth(ray, hit);
                }
            }
        }
        // The depth of a pixel is not filtered by the engine: it is the one of its centre.
        let centre = self.ray(left + PIXEL_CENTRE, top + PIXEL_CENTRE);
        if let Some(hit) = primitive.shape.hit(centre) {
            pixel.depth = self.depth(centre, hit);
        }
        pixel
    }
}
