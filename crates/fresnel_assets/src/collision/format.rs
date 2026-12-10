//! The `.fcol` file of a [`CollisionMesh`]: one definition, which `fresnel_tools` writes through and the engine
//! reads through (docs/asset-pipeline.md#the-fcol-format).

use fresnel_core::math::Vec3;

use super::{CollisionMesh, CollisionProblem, CollisionTriangle};

/// The first bytes of every `.fcol` file.
const MAGIC: [u8; 4] = *b"FCOL";
/// The version of the format this build writes and reads.
pub(super) const VERSION: u16 = 1;
/// Bytes of the header: magic, version, surfaces, vertices, triangles.
const HEADER_BYTES: usize = 16;
/// Bytes of a vertex: three `f32`.
const VERTEX_BYTES: usize = 12;
/// Bytes of a triangle: three `u32` corners and a `u16` surface.
const TRIANGLE_BYTES: usize = 14;

impl CollisionMesh {
    /// Reads a `.fcol` file, and checks the mesh it holds.
    ///
    /// # Errors
    ///
    /// A [`CollisionProblem`] naming what is wrong: not a `.fcol` file, a version this build does not read, a
    /// length that does not match the header, or a mesh that is not whole and consistent
    /// ([`CollisionMesh::new`]).
    pub fn decode(bytes: &[u8]) -> Result<Self, CollisionProblem> {
        let mut reader = Reader { bytes, at: 0 };
        if reader.take(MAGIC.len()) != Some(&MAGIC[..]) {
            return Err(CollisionProblem::NotCollision);
        }
        let short = || CollisionProblem::Length {
            found: bytes.len(),
            expected: None,
        };
        let version = reader.u16().ok_or_else(short)?;
        if version != VERSION {
            return Err(CollisionProblem::Version { found: version });
        }
        let surface_count = reader.u16().ok_or_else(short)?;
        let vertex_count = reader.u32().ok_or_else(short)? as usize;
        let triangle_count = reader.u32().ok_or_else(short)? as usize;
        let mut surfaces = Vec::with_capacity(usize::from(surface_count));
        for surface in 0..usize::from(surface_count) {
            let length = reader.u8().ok_or_else(short)?;
            let name = reader.take(usize::from(length)).ok_or_else(short)?;
            let name =
                std::str::from_utf8(name).map_err(|_| CollisionProblem::NotText { surface })?;
            surfaces.push(name.to_owned());
        }
        let expected = reader.at + vertex_count * VERTEX_BYTES + triangle_count * TRIANGLE_BYTES;
        if bytes.len() != expected {
            return Err(CollisionProblem::Length {
                found: bytes.len(),
                expected: Some(expected),
            });
        }
        // The length was checked against the header: every read below succeeds.
        let long = || CollisionProblem::Length {
            found: bytes.len(),
            expected: Some(expected),
        };
        let positions = (0..vertex_count)
            .map(|_| Some(Vec3::new(reader.f32()?, reader.f32()?, reader.f32()?)))
            .collect::<Option<_>>()
            .ok_or_else(long)?;
        let triangles = (0..triangle_count)
            .map(|_| {
                Some(CollisionTriangle {
                    corners: [reader.u32()?, reader.u32()?, reader.u32()?],
                    surface: reader.u16()?,
                })
            })
            .collect::<Option<_>>()
            .ok_or_else(long)?;
        Self::new(surfaces, positions, triangles)
    }

    /// The `.fcol` file of the mesh: a 16-byte header (`FCOL`, the format's version, the counts of surfaces,
    /// vertices and triangles), the surfaces' names (each a byte of length then its UTF-8 bytes), the vertices
    /// (three `f32` each) and the triangles (three `u32` corners and a `u16` surface each), little endian.
    ///
    /// # Panics
    ///
    /// If a surface's name is longer than 255 bytes, or the mesh holds more than `u32::MAX` vertices or
    /// triangles: names are short words, and a model's collision holds thousands of triangles.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let count =
            |length: usize| u32::try_from(length).expect("fewer than 2^32 vertices and triangles");
        let mut bytes = Vec::with_capacity(
            HEADER_BYTES
                + self
                    .surfaces
                    .iter()
                    .map(|name| 1 + name.len())
                    .sum::<usize>()
                + self.positions.len() * VERTEX_BYTES
                + self.triangles.len() * TRIANGLE_BYTES,
        );
        bytes.extend_from_slice(&MAGIC);
        bytes.extend_from_slice(&VERSION.to_le_bytes());
        let surface_count =
            u16::try_from(self.surfaces.len()).expect("checked by `CollisionMesh::new`");
        bytes.extend_from_slice(&surface_count.to_le_bytes());
        bytes.extend_from_slice(&count(self.positions.len()).to_le_bytes());
        bytes.extend_from_slice(&count(self.triangles.len()).to_le_bytes());
        for name in &self.surfaces {
            bytes.push(u8::try_from(name.len()).expect("surface names are shorter than 256 bytes"));
            bytes.extend_from_slice(name.as_bytes());
        }
        for position in &self.positions {
            for value in position.to_array() {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        for triangle in &self.triangles {
            for corner in triangle.corners {
                bytes.extend_from_slice(&corner.to_le_bytes());
            }
            bytes.extend_from_slice(&triangle.surface.to_le_bytes());
        }
        bytes
    }
}

/// Reads little-endian values from the start of bytes, one after the other.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    /// The next `length` bytes, if there are that many.
    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let taken = self.bytes.get(self.at..self.at.checked_add(length)?)?;
        self.at += length;
        Some(taken)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }

    fn u8(&mut self) -> Option<u8> {
        self.array().map(u8::from_le_bytes)
    }

    fn u16(&mut self) -> Option<u16> {
        self.array().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    fn f32(&mut self) -> Option<f32> {
        self.array().map(f32::from_le_bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::mesh;
    use super::*;

    #[test]
    fn a_mesh_reads_back_as_written() {
        let bytes = mesh().encode();
        assert_eq!(CollisionMesh::decode(&bytes), Ok(mesh()));
    }

    #[test]
    fn the_file_is_laid_out_as_documented() {
        let bytes = mesh().encode();
        // Header, `felt` and `wood` with their lengths, 5 vertices, 3 triangles.
        assert_eq!(bytes.len(), 16 + 5 + 5 + 5 * 12 + 3 * 14);
        assert_eq!(&bytes[..4], b"FCOL");
        assert_eq!(&bytes[4..16], &[1, 0, 2, 0, 5, 0, 0, 0, 3, 0, 0, 0]);
        assert_eq!(&bytes[16..21], b"\x04felt");
        // The first vertex's x, -0.5.
        assert_eq!(&bytes[26..30], &(-0.5_f32).to_le_bytes());
    }

    #[test]
    fn other_files_versions_and_lengths_are_refused() {
        assert_eq!(
            CollisionMesh::decode(b"FTEX and more bytes"),
            Err(CollisionProblem::NotCollision)
        );
        let mut bytes = mesh().encode();
        bytes[4] = 2;
        assert_eq!(
            CollisionMesh::decode(&bytes),
            Err(CollisionProblem::Version { found: 2 })
        );
        bytes[4] = 1;
        bytes.push(0);
        let length = bytes.len();
        assert_eq!(
            CollisionMesh::decode(&bytes),
            Err(CollisionProblem::Length {
                found: length,
                expected: Some(length - 1)
            })
        );
        assert_eq!(
            CollisionMesh::decode(&bytes[..10]),
            Err(CollisionProblem::Length {
                found: 10,
                expected: None
            })
        );
    }

    #[test]
    fn surface_names_are_text() {
        let mut bytes = mesh().encode();
        // The first byte of `wood`.
        bytes[22] = 0xFF;
        assert_eq!(
            CollisionMesh::decode(&bytes),
            Err(CollisionProblem::NotText { surface: 1 })
        );
    }
}
