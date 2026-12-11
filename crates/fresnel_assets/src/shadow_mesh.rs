//! A static model's shadow geometry, exported from Blender next to its sprite (ADR 0061): the triangles that cast
//! its shadows into the renderer's shadow maps, in the engine's own file format (`.fshm`).

use std::fmt;

use fresnel_core::math::Vec3;

use crate::Asset;
use crate::binary::{ByteReader, CORNERS_BYTES, VEC3_BYTES, put_corners, put_vec3};

/// The first bytes of every `.fshm` file.
const MAGIC: [u8; 4] = *b"FSHM";
/// The version of the format this build writes and reads.
const VERSION: u16 = 1;
/// Bytes of the header: magic, version, two bytes kept at 0, vertices, triangles.
const HEADER_BYTES: usize = 16;

/// The geometry casting a static model's shadows: triangles in its space, in meters, Z up, from its origin (the
/// sprite's anchor).
///
/// Written by `fresnel_tools render` from the model's Blender file: the objects that are rendered and collide
/// (neither in `Decor` nor in `Collision`), welded and rid of degenerate triangles; carried by `fresnel_tools pack`
/// next to the packed sprite, whose description says it has one (`PackedSprite::shadow_mesh`). The pixels of the
/// sprite showing those objects cast no shadow in screen space: the mesh casts theirs, wherever the camera looks.
///
/// It is an [`Asset`], read from its `.fshm` file ([`encode`](Self::encode)) and checked
/// ([`decode`](Self::decode)), so that what draws it can trust every index. Its triangles cast shadows on both
/// sides.
#[derive(Clone, Debug, PartialEq)]
pub struct ShadowMesh {
    positions: Vec<Vec3>,
    triangles: Vec<[u32; 3]>,
}

impl ShadowMesh {
    /// The geometry of `triangles`, whose corners index `positions`.
    ///
    /// # Errors
    ///
    /// A [`ShadowMeshProblem`] if it is not whole and consistent: no triangle, a position that is not finite, a
    /// corner out of range or repeated in a triangle.
    pub fn new(positions: Vec<Vec3>, triangles: Vec<[u32; 3]>) -> Result<Self, ShadowMeshProblem> {
        if triangles.is_empty() {
            return Err(ShadowMeshProblem::NoTriangle);
        }
        if let Some(vertex) = positions.iter().position(|position| !position.is_finite()) {
            return Err(ShadowMeshProblem::NotFinite { vertex });
        }
        for (triangle, &[a, b, c]) in triangles.iter().enumerate() {
            if let Some(&corner) = [a, b, c]
                .iter()
                .find(|&&corner| corner as usize >= positions.len())
            {
                return Err(ShadowMeshProblem::CornerOutOfRange { triangle, corner });
            }
            if a == b || b == c || c == a {
                return Err(ShadowMeshProblem::RepeatedCorner { triangle });
            }
        }
        Ok(Self {
            positions,
            triangles,
        })
    }

    /// The positions of its triangles' corners, in meters in the model's space.
    #[must_use]
    pub fn positions(&self) -> &[Vec3] {
        &self.positions
    }

    /// Its triangles: three corners each, indices into its positions.
    #[must_use]
    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.triangles
    }

    /// The corners of each of its triangles, in meters in the model's space.
    pub fn corners(&self) -> impl Iterator<Item = [Vec3; 3]> + '_ {
        self.triangles
            .iter()
            .map(|triangle| triangle.map(|corner| self.positions[corner as usize]))
    }

    /// Reads a `.fshm` file, and checks the mesh it holds.
    ///
    /// # Errors
    ///
    /// A [`ShadowMeshProblem`] naming what is wrong: not a `.fshm` file, a version this build does not read, a
    /// length that does not match the header, or a mesh that is not whole and consistent ([`ShadowMesh::new`]).
    pub fn decode(bytes: &[u8]) -> Result<Self, ShadowMeshProblem> {
        let mut reader = ByteReader::new(bytes);
        if reader.take(MAGIC.len()) != Some(&MAGIC[..]) {
            return Err(ShadowMeshProblem::NotShadowMesh);
        }
        let short = || ShadowMeshProblem::Length {
            found: bytes.len(),
            expected: None,
        };
        let version = reader.u16().ok_or_else(short)?;
        if version != VERSION {
            return Err(ShadowMeshProblem::Version { found: version });
        }
        reader.u16().ok_or_else(short)?;
        let vertex_count = reader.u32().ok_or_else(short)? as usize;
        let triangle_count = reader.u32().ok_or_else(short)? as usize;
        let expected = HEADER_BYTES + vertex_count * VEC3_BYTES + triangle_count * CORNERS_BYTES;
        if bytes.len() != expected {
            return Err(ShadowMeshProblem::Length {
                found: bytes.len(),
                expected: Some(expected),
            });
        }
        // The length was checked against the header: every read below succeeds.
        let long = || ShadowMeshProblem::Length {
            found: bytes.len(),
            expected: Some(expected),
        };
        let positions = (0..vertex_count)
            .map(|_| reader.vec3())
            .collect::<Option<_>>()
            .ok_or_else(long)?;
        let triangles = (0..triangle_count)
            .map(|_| reader.corners())
            .collect::<Option<_>>()
            .ok_or_else(long)?;
        Self::new(positions, triangles)
    }

    /// The `.fshm` file of the mesh: a 16-byte header (`FSHM`, the format's version, two bytes at 0, the counts of
    /// vertices and triangles), the vertices (three `f32` each) and the triangles (three `u32` corners each),
    /// little endian.
    ///
    /// # Panics
    ///
    /// If the mesh holds more than `u32::MAX` vertices or triangles: a model's shadow holds thousands.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let count =
            |length: usize| u32::try_from(length).expect("fewer than 2^32 vertices and triangles");
        let mut bytes = Vec::with_capacity(
            HEADER_BYTES + self.positions.len() * VEC3_BYTES + self.triangles.len() * CORNERS_BYTES,
        );
        bytes.extend_from_slice(&MAGIC);
        bytes.extend_from_slice(&VERSION.to_le_bytes());
        bytes.extend_from_slice(&0_u16.to_le_bytes());
        bytes.extend_from_slice(&count(self.positions.len()).to_le_bytes());
        bytes.extend_from_slice(&count(self.triangles.len()).to_le_bytes());
        for &position in &self.positions {
            put_vec3(&mut bytes, position);
        }
        for &corners in &self.triangles {
            put_corners(&mut bytes, corners);
        }
        bytes
    }
}

/// A shadow mesh is loaded from its `.fshm` file, as `fresnel_tools` writes it.
impl Asset for ShadowMesh {
    type Error = ShadowMeshProblem;

    fn decode(bytes: &[u8]) -> Result<Self, ShadowMeshProblem> {
        Self::decode(bytes)
    }
}

/// Why bytes are not a valid [`ShadowMesh`]: the mesh fails to load, and the problem is logged with its path.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ShadowMeshProblem {
    /// The bytes do not start as a `.fshm` file.
    NotShadowMesh,
    /// The file is of a version this build does not read.
    Version {
        /// The file's version.
        found: u16,
    },
    /// The file ends before what its header announces, or goes on after it.
    Length {
        /// Bytes found.
        found: usize,
        /// Bytes the header announces, if the file is long enough to tell.
        expected: Option<usize>,
    },
    /// The mesh has no triangle: a model casting nothing by mesh has no shadow file.
    NoTriangle,
    /// A position is infinite or not a number.
    NotFinite {
        /// The vertex, from 0.
        vertex: usize,
    },
    /// A triangle's corner names a vertex the mesh does not have.
    CornerOutOfRange {
        /// The triangle, from 0.
        triangle: usize,
        /// The corner's vertex.
        corner: u32,
    },
    /// A triangle names one vertex twice.
    RepeatedCorner {
        /// The triangle, from 0.
        triangle: usize,
    },
}

impl fmt::Display for ShadowMeshProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotShadowMesh => write!(f, "not a `.fshm` shadow mesh file"),
            Self::Version { found } => write!(
                f,
                "a `.fshm` file of version {found}, where this build reads version {VERSION}: render the model again"
            ),
            Self::Length {
                found,
                expected: Some(expected),
            } => write!(f, "{found} bytes, where the header announces {expected}"),
            Self::Length {
                found,
                expected: None,
            } => write!(f, "{found} bytes: the file ends before its header does"),
            Self::NoTriangle => write!(f, "no triangle"),
            Self::NotFinite { vertex } => write!(f, "vertex {vertex} is not a finite position"),
            Self::CornerOutOfRange { triangle, corner } => {
                write!(
                    f,
                    "triangle {triangle} names vertex {corner}, past the mesh's"
                )
            }
            Self::RepeatedCorner { triangle } => {
                write!(f, "triangle {triangle} names a vertex twice")
            }
        }
    }
}

impl std::error::Error for ShadowMeshProblem {}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unit square on the ground and a triangle standing on its edge.
    fn mesh() -> ShadowMesh {
        ShadowMesh::new(
            vec![
                Vec3::new(-0.5, -0.5, 0.0),
                Vec3::new(0.5, -0.5, 0.0),
                Vec3::new(0.5, 0.5, 0.0),
                Vec3::new(-0.5, 0.5, 0.0),
                Vec3::new(0.0, 0.5, 0.1),
            ],
            vec![[0, 1, 2], [0, 2, 3], [2, 3, 4]],
        )
        .expect("the test mesh is valid")
    }

    #[test]
    fn a_mesh_reads_back_as_written() {
        let bytes = mesh().encode();
        assert_eq!(ShadowMesh::decode(&bytes), Ok(mesh()));
    }

    #[test]
    fn the_file_is_laid_out_as_documented() {
        let bytes = mesh().encode();
        assert_eq!(bytes.len(), 16 + 5 * 12 + 3 * 12);
        assert_eq!(&bytes[..4], b"FSHM");
        assert_eq!(&bytes[4..16], &[1, 0, 0, 0, 5, 0, 0, 0, 3, 0, 0, 0]);
        // The first vertex's x, -0.5.
        assert_eq!(&bytes[16..20], &(-0.5_f32).to_le_bytes());
    }

    #[test]
    fn triangles_give_their_corners() {
        let mesh = mesh();
        let standing = mesh.corners().nth(2).expect("three triangles");
        assert_eq!(standing[2], Vec3::new(0.0, 0.5, 0.1));
    }

    #[test]
    fn other_files_versions_and_lengths_are_refused() {
        assert_eq!(
            ShadowMesh::decode(b"FCOL and more bytes"),
            Err(ShadowMeshProblem::NotShadowMesh)
        );
        let mut bytes = mesh().encode();
        bytes[4] = 2;
        assert_eq!(
            ShadowMesh::decode(&bytes),
            Err(ShadowMeshProblem::Version { found: 2 })
        );
        bytes[4] = 1;
        bytes.push(0);
        let length = bytes.len();
        assert_eq!(
            ShadowMesh::decode(&bytes),
            Err(ShadowMeshProblem::Length {
                found: length,
                expected: Some(length - 1)
            })
        );
        assert_eq!(
            ShadowMesh::decode(&bytes[..10]),
            Err(ShadowMeshProblem::Length {
                found: 10,
                expected: None
            })
        );
    }

    #[test]
    fn a_mesh_has_valid_triangles_at_finite_positions() {
        let positions = mesh().positions;
        assert_eq!(
            ShadowMesh::new(positions.clone(), Vec::new()),
            Err(ShadowMeshProblem::NoTriangle)
        );
        assert_eq!(
            ShadowMesh::new(positions.clone(), vec![[0, 1, 5]]),
            Err(ShadowMeshProblem::CornerOutOfRange {
                triangle: 0,
                corner: 5
            })
        );
        assert_eq!(
            ShadowMesh::new(positions.clone(), vec![[0, 1, 2], [1, 1, 2]]),
            Err(ShadowMeshProblem::RepeatedCorner { triangle: 1 })
        );
        let mut broken = positions;
        broken[3].z = f32::INFINITY;
        assert_eq!(
            ShadowMesh::new(broken, vec![[0, 1, 2]]),
            Err(ShadowMeshProblem::NotFinite { vertex: 3 })
        );
    }
}
