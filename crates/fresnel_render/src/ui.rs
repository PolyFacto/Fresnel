//! What an interface drawn over the window gives the renderer each frame: triangles, clipped and textured, and the
//! textures it changes. An editor's panels are drawn through it (ADR 0065); the interface library that makes them
//! (egui) stays out of the renderer, which sees only these types.

use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use fresnel_assets::Handle;
use fresnel_core::math::{UVec2, Vec2};

use crate::camera::Camera;
use crate::texture::Texture;

/// A corner of an interface's triangle.
///
/// Positions are in points from the window's top-left corner, y going down: logical pixels, which
/// [`UiFrame::begin`]'s pixels per point turn into the window's pixels.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct UiVertex {
    /// Where the corner is, in points.
    pub position: Vec2,
    /// Where it reads its texture, from 0 to 1 across and down.
    pub uv: Vec2,
    /// Its color, multiplying the texture's: red, green, blue sRGB-encoded, alpha, the colors premultiplied by
    /// alpha.
    pub color: [u8; 4],
}

/// The texture an interface's triangles read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiTexture {
    /// An image the interface gave, by the number it chose ([`UiFrame::set_texture`]).
    Image(u64),
    /// The scene, as the renderer drew it this frame through the scene view's camera
    /// ([`Renderer::render_ui`](crate::Renderer::render_ui)).
    Scene,
    /// A texture of the world's [`Assets<Texture>`](fresnel_assets::Assets), as the scene's sprites read it: a
    /// sprite's albedo, shown as a thumbnail. Its colors are not premultiplied: the renderer premultiplies them. Not
    /// drawn while it loads.
    Texture(Handle<Texture>),
}

/// The scene as an interface's panel shows it ([`UiTexture::Scene`]): seen through a camera of its own, into an
/// image of the panel's size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScenePanel {
    /// The panel's camera, not the game's.
    pub camera: Camera,
    /// The panel's size, in the window's pixels.
    pub size: UVec2,
}

/// A rectangle of the window, in points from its top-left corner, y going down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiRect {
    /// The top-left corner.
    pub min: Vec2,
    /// The bottom-right corner.
    pub max: Vec2,
}

/// How a texture is read between its pixels when it is stretched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiFilter {
    /// Blends the nearest pixels: smooth.
    #[default]
    Linear,
    /// Takes the nearest pixel: sharp.
    Nearest,
}

/// An image an interface draws with: red, green, blue sRGB-encoded and alpha per pixel, the colors premultiplied
/// by alpha, row after row from the top-left corner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiImage {
    /// Width and height, in pixels.
    pub size: UVec2,
    /// Four bytes per pixel.
    pub pixels: Vec<u8>,
    /// How it is read when stretched.
    pub filter: UiFilter,
}

/// Triangles drawn with one texture, within a rectangle: an interface's draw call.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UiDraw {
    /// What it may draw over: the rest of the window is left as it is.
    pub(crate) clip: UiRect,
    pub(crate) texture: UiTexture,
    /// Its indices, in [`UiFrame::indices`].
    pub(crate) indices: Range<u32>,
    /// Where its vertices start in [`UiFrame::vertices`]: its indices count from there.
    pub(crate) base_vertex: i32,
}

/// A change of an interface's texture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum UiTextureChange {
    /// Gives the texture numbered `id` the pixels of `image`, from `origin` (`None`: the whole texture, made
    /// again at the image's size).
    Set {
        id: u64,
        origin: Option<UVec2>,
        image: UiImage,
    },
    /// The texture numbered `id` is no longer drawn.
    Free(u64),
}

/// What an interface draws over the window in a frame, over a cleared background: triangles, each draw call
/// within its rectangle, in the order given (later ones cover earlier ones), and the changes of its textures.
///
/// Keep it from frame to frame: [`begin`](Self::begin) empties it but keeps its memory.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiFrame {
    pixels_per_point: f32,
    vertices: Vec<UiVertex>,
    indices: Vec<u32>,
    draws: Vec<UiDraw>,
    texture_changes: Vec<UiTextureChange>,
}

impl UiFrame {
    /// An empty frame.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a new frame, at `pixels_per_point` of the window's pixels per point (1.5 at 150 %): forgets the
    /// previous frame's triangles and texture changes.
    pub fn begin(&mut self, pixels_per_point: f32) {
        self.pixels_per_point = pixels_per_point;
        self.vertices.clear();
        self.indices.clear();
        self.draws.clear();
        self.texture_changes.clear();
    }

    /// Adds the triangles of `indices` (three per triangle, into `vertices`) reading `texture`, drawn only within
    /// `clip`. Nothing is added without a triangle.
    ///
    /// # Panics
    ///
    /// If the frame holds more than `i32::MAX` vertices: no interface comes near.
    pub fn push_mesh(
        &mut self,
        clip: UiRect,
        texture: UiTexture,
        vertices: impl IntoIterator<Item = UiVertex>,
        indices: &[u32],
    ) {
        if indices.is_empty() {
            return;
        }
        let base_vertex = i32::try_from(self.vertices.len()).expect("fewer than 2³¹ vertices");
        self.vertices.extend(vertices);
        let first = u32::try_from(self.indices.len()).expect("fewer than 2³² indices");
        self.indices.extend_from_slice(indices);
        let end = u32::try_from(self.indices.len()).expect("fewer than 2³² indices");
        self.draws.push(UiDraw {
            clip,
            texture,
            indices: first..end,
            base_vertex,
        });
    }

    /// Gives the texture numbered `id` the pixels of `image`: the whole texture if `origin` is `None` (made at the
    /// image's size, or made again), otherwise the part of it from `origin`, in pixels from its top-left corner.
    /// Applied before the frame's triangles are drawn.
    pub fn set_texture(&mut self, id: u64, origin: Option<UVec2>, image: UiImage) {
        self.texture_changes
            .push(UiTextureChange::Set { id, origin, image });
    }

    /// Forgets the texture numbered `id`, after the frame's triangles are drawn.
    pub fn free_texture(&mut self, id: u64) {
        self.texture_changes.push(UiTextureChange::Free(id));
    }

    /// The window's pixels per point.
    pub(crate) fn pixels_per_point(&self) -> f32 {
        self.pixels_per_point
    }

    pub(crate) fn vertices(&self) -> &[UiVertex] {
        &self.vertices
    }

    pub(crate) fn indices(&self) -> &[u32] {
        &self.indices
    }

    pub(crate) fn draws(&self) -> &[UiDraw] {
        &self.draws
    }

    pub(crate) fn texture_changes(&self) -> &[UiTextureChange] {
        &self.texture_changes
    }
}

impl UiRect {
    /// The rectangle in pixels, at `pixels_per_point`, clamped to a target of `size` pixels: its top-left corner
    /// and its size, whole pixels, the edges rounded to the nearest pixel. `None` if nothing of it is left.
    pub(crate) fn to_pixels(self, pixels_per_point: f32, size: UVec2) -> Option<(UVec2, UVec2)> {
        let bounds = size.as_vec2();
        let min = (self.min * pixels_per_point)
            .round()
            .clamp(Vec2::ZERO, bounds);
        let max = (self.max * pixels_per_point)
            .round()
            .clamp(Vec2::ZERO, bounds);
        let extent = max - min;
        (extent.x > 0.0 && extent.y > 0.0).then(|| (min.as_uvec2(), extent.as_uvec2()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: [u8; 4] = [255; 4];
    const CLIP: UiRect = UiRect {
        min: Vec2::ZERO,
        max: Vec2::new(100.0, 50.0),
    };

    fn corner(x: f32, y: f32) -> UiVertex {
        UiVertex {
            position: Vec2::new(x, y),
            uv: Vec2::ZERO,
            color: WHITE,
        }
    }

    fn triangle() -> [UiVertex; 3] {
        [corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0)]
    }

    #[test]
    fn meshes_follow_each_other_with_their_own_vertices() {
        let mut frame = UiFrame::new();
        frame.begin(1.0);
        frame.push_mesh(CLIP, UiTexture::Image(1), triangle(), &[0, 1, 2]);
        frame.push_mesh(CLIP, UiTexture::Scene, triangle(), &[2, 1, 0]);
        assert_eq!(frame.vertices().len(), 6);
        assert_eq!(frame.indices(), [0, 1, 2, 2, 1, 0]);
        let draws = frame.draws();
        assert_eq!((draws[0].indices.clone(), draws[0].base_vertex), (0..3, 0));
        assert_eq!((draws[1].indices.clone(), draws[1].base_vertex), (3..6, 3));
        assert_eq!(draws[1].texture, UiTexture::Scene);
    }

    #[test]
    fn a_mesh_without_triangles_draws_nothing() {
        let mut frame = UiFrame::new();
        frame.begin(1.0);
        frame.push_mesh(CLIP, UiTexture::Scene, triangle(), &[]);
        assert!(frame.draws().is_empty());
        assert!(frame.vertices().is_empty());
    }

    #[test]
    fn a_new_frame_forgets_the_previous_one() {
        let mut frame = UiFrame::new();
        frame.begin(1.0);
        frame.push_mesh(CLIP, UiTexture::Scene, triangle(), &[0, 1, 2]);
        frame.free_texture(3);
        frame.begin(2.0);
        assert!(frame.draws().is_empty());
        assert!(frame.indices().is_empty());
        assert!(frame.texture_changes().is_empty());
        assert_eq!(frame.pixels_per_point(), 2.0);
    }

    #[test]
    fn clips_become_whole_pixels_inside_the_target() {
        let clip = UiRect {
            min: Vec2::new(-10.0, 10.2),
            max: Vec2::new(30.0, 40.0),
        };
        // At 1.5 pixels per point: from (-15, 15.3) to (45, 60), clamped to 40×50.
        assert_eq!(
            clip.to_pixels(1.5, UVec2::new(40, 50)),
            Some((UVec2::new(0, 15), UVec2::new(40, 35)))
        );
    }

    #[test]
    fn a_clip_outside_the_target_draws_nothing() {
        let clip = UiRect {
            min: Vec2::new(200.0, 0.0),
            max: Vec2::new(300.0, 10.0),
        };
        assert_eq!(clip.to_pixels(1.0, UVec2::new(100, 100)), None);
    }
}
