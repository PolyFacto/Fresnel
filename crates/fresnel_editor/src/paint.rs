//! egui's output turned into what the engine's painter draws ([`UiFrame`]): the changes of its textures and its
//! triangles, so that egui and its version never reach the renderer (ADR 0065).

use egui::epaint::{ImageDelta, Primitive};
use egui::{ClippedPrimitive, ImageData, Rect, TextureFilter, TextureId, TexturesDelta};
use fresnel_assets::Handle;
use fresnel_core::math::{UVec2, Vec2};
use fresnel_core::warn;
use fresnel_render::{Texture, UiFilter, UiFrame, UiImage, UiRect, UiTexture, UiVertex};

/// The texture egui shows the scene's image through, drawn by the renderer each frame.
pub(crate) const SCENE_TEXTURE: TextureId = TextureId::User(0);
/// The first of the textures egui shows the world's textures through (thumbnails): the texture of handle index `i`
/// is `User(FIRST_WORLD_TEXTURE + i)`.
const FIRST_WORLD_TEXTURE: u64 = 1;

/// Fills `frame` with egui's output: the changes of `textures`, then the triangles of `primitives`, at
/// `pixels_per_point`. Callbacks and clears, which the editor never paints, are left out.
pub(crate) fn fill_frame(
    frame: &mut UiFrame,
    textures: &TexturesDelta,
    primitives: &[ClippedPrimitive],
    pixels_per_point: f32,
) {
    frame.begin(pixels_per_point);
    for (&id, deltas) in &textures.set {
        let Some(id) = image_id(id) else {
            continue;
        };
        for delta in deltas {
            match image_change(delta) {
                Some((origin, image)) => frame.set_texture(id, origin, image),
                None => warn!("egui's image {id} is too large to draw"),
            }
        }
    }
    for primitive in primitives {
        let Primitive::Mesh(mesh) = &primitive.primitive else {
            continue;
        };
        let Some(texture) = ui_texture(mesh.texture_id) else {
            continue;
        };
        let vertices = mesh.vertices.iter().map(|vertex| UiVertex {
            position: Vec2::new(vertex.pos.x, vertex.pos.y),
            uv: Vec2::new(vertex.uv.x, vertex.uv.y),
            color: vertex.color.to_array(),
        });
        frame.push_mesh(
            ui_rect(primitive.clip_rect),
            texture,
            vertices,
            &mesh.indices,
        );
    }
    for &id in &textures.free {
        if let Some(id) = image_id(id) {
            frame.free_texture(id);
        }
    }
}

/// The texture egui shows the world's texture of `handle` through: a sprite's albedo, as a thumbnail.
pub(crate) fn texture_id(handle: Handle<Texture>) -> TextureId {
    TextureId::User(FIRST_WORLD_TEXTURE + u64::from(handle.index()))
}

/// The renderer's texture egui's `id` names: its own images, the scene's, or a texture of the world. `None` for a
/// texture of the editor that does not exist.
fn ui_texture(id: TextureId) -> Option<UiTexture> {
    match id {
        TextureId::Managed(id) => Some(UiTexture::Image(id)),
        _ if id == SCENE_TEXTURE => Some(UiTexture::Scene),
        TextureId::User(user) => {
            let index = u32::try_from(user.checked_sub(FIRST_WORLD_TEXTURE)?).ok()?;
            Some(UiTexture::Texture(Handle::from_index(index)))
        }
    }
}

/// The number of the renderer's image egui's `id` names, if it is one of egui's own images.
fn image_id(id: TextureId) -> Option<u64> {
    match ui_texture(id)? {
        UiTexture::Image(id) => Some(id),
        UiTexture::Scene | UiTexture::Texture(_) => None,
    }
}

/// Where `delta` changes its texture (`None`: the whole texture) and the pixels it gives; `None` if its size or
/// position do not fit in 32 bits.
fn image_change(delta: &ImageDelta) -> Option<(Option<UVec2>, UiImage)> {
    let ImageData::Color(image) = &delta.image;
    let origin = match delta.pos {
        Some(position) => Some(to_uvec2(position)?),
        None => None,
    };
    let image = UiImage {
        size: to_uvec2(image.resolution())?,
        pixels: image
            .pixels()
            .iter()
            .flat_map(|color| color.to_array())
            .collect(),
        filter: match delta.options.magnification {
            TextureFilter::Nearest => UiFilter::Nearest,
            TextureFilter::Linear => UiFilter::Linear,
        },
    };
    Some((origin, image))
}

fn to_uvec2([x, y]: [usize; 2]) -> Option<UVec2> {
    Some(UVec2::new(u32::try_from(x).ok()?, u32::try_from(y).ok()?))
}

fn ui_rect(rect: Rect) -> UiRect {
    UiRect {
        min: Vec2::new(rect.min.x, rect.min.y),
        max: Vec2::new(rect.max.x, rect.max.y),
    }
}

#[cfg(test)]
mod tests {
    use egui::epaint::Vertex;
    use egui::{Color32, ColorImage, Mesh, Pos2, TextureOptions};

    use super::*;

    fn clipped(texture: TextureId) -> ClippedPrimitive {
        let mut mesh = Mesh::with_texture(texture);
        for (x, y) in [(1.0, 2.0), (3.0, 2.0), (1.0, 4.0)] {
            mesh.vertices.push(Vertex {
                pos: Pos2::new(x, y),
                uv: Pos2::ZERO,
                color: Color32::RED,
            });
        }
        mesh.add_triangle(0, 1, 2);
        ClippedPrimitive {
            clip_rect: Rect::from_min_max(Pos2::ZERO, Pos2::new(10.0, 10.0)),
            primitive: Primitive::Mesh(mesh),
        }
    }

    #[test]
    fn egui_textures_are_images_the_scene_is_its_own_and_the_world_s_follow() {
        assert_eq!(ui_texture(TextureId::Managed(4)), Some(UiTexture::Image(4)));
        assert_eq!(ui_texture(SCENE_TEXTURE), Some(UiTexture::Scene));
        let albedo = Handle::from_index(6);
        assert_eq!(
            ui_texture(texture_id(albedo)),
            Some(UiTexture::Texture(albedo))
        );
        assert_eq!(
            ui_texture(TextureId::User(u64::MAX)),
            None,
            "no such handle"
        );
        assert_eq!(image_id(SCENE_TEXTURE), None);
        assert_eq!(image_id(texture_id(albedo)), None);
    }

    #[test]
    fn images_keep_their_pixels_premultiplied_and_their_filter() {
        let pixels = vec![Color32::from_rgba_premultiplied(10, 20, 30, 40); 6];
        let delta = ImageDelta::partial(
            [2, 1],
            ColorImage::new([3, 2], pixels),
            TextureOptions::NEAREST,
        );
        let (origin, image) = image_change(&delta).expect("a small image fits");
        assert_eq!(origin, Some(UVec2::new(2, 1)));
        assert_eq!(image.size, UVec2::new(3, 2));
        assert_eq!(image.pixels[..4], [10, 20, 30, 40]);
        assert_eq!(image.pixels.len(), 24);
        assert_eq!(image.filter, UiFilter::Nearest);
    }

    #[test]
    fn meshes_become_triangles_in_points_unless_their_texture_is_unknown() {
        let mut frame = UiFrame::new();
        let primitives = [clipped(TextureId::User(u64::MAX)), clipped(SCENE_TEXTURE)];
        fill_frame(&mut frame, &TexturesDelta::default(), &primitives, 1.5);
        let red = Color32::RED.to_array();
        let corner = |x, y| UiVertex {
            position: Vec2::new(x, y),
            uv: Vec2::ZERO,
            color: red,
        };
        let mut expected = UiFrame::new();
        expected.begin(1.5);
        expected.push_mesh(
            UiRect {
                min: Vec2::ZERO,
                max: Vec2::splat(10.0),
            },
            UiTexture::Scene,
            [corner(1.0, 2.0), corner(3.0, 2.0), corner(1.0, 4.0)],
            &[0, 1, 2],
        );
        assert_eq!(frame, expected);
    }
}
