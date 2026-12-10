//! A model's collision geometry, exported from Blender next to its sprite (ADR 0056, ADR 0057): triangles in the
//! model's space, each made of a surface, in the engine's own file format (`.fcol`).

mod format;

use std::collections::HashSet;
use std::fmt;

use fresnel_core::math::Vec3;

use crate::{Asset, Surfaces};

/// A triangle of a [`CollisionMesh`]: three corners, indices into its positions, and its surface, an index into
/// its surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CollisionTriangle {
    /// Its corners, in the order of their winding: every triangle of a connected surface turns the same way.
    pub corners: [u32; 3],
    /// Its surface.
    pub surface: u16,
}

/// The collision geometry of a model: triangles in its space, in meters, Z up, from its origin (the sprite's
/// anchor), each made of a surface.
///
/// Written by `fresnel_tools render` from the model's Blender file, next to its sprite, as a `.fcol` file
/// ([`encode`](Self::encode)), which `fresnel_tools pack` carries into the content. It is an [`Asset`]: loading
/// one reads it and checks it ([`decode`](Self::decode)), so that what uses it can trust every index.
///
/// Its triangles collide on both sides. The tool has welded the model's vertices, made the winding of each
/// connected surface consistent and dropped degenerate triangles: the same model always gives the same bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct CollisionMesh {
    surfaces: Vec<String>,
    positions: Vec<Vec3>,
    triangles: Vec<CollisionTriangle>,
}

impl CollisionMesh {
    /// The geometry of `triangles`, whose corners index `positions` and whose surfaces index `surfaces`.
    ///
    /// # Errors
    ///
    /// A [`CollisionProblem`] if it is not whole and consistent: no triangle, more surfaces than a triangle can
    /// name, a surface name that is not valid ([`Surfaces::is_valid_name`]) or listed twice, a position that is
    /// not finite, a corner or a surface out of range, a corner repeated in a triangle.
    pub fn new(
        surfaces: Vec<String>,
        positions: Vec<Vec3>,
        triangles: Vec<CollisionTriangle>,
    ) -> Result<Self, CollisionProblem> {
        let mesh = Self {
            surfaces,
            positions,
            triangles,
        };
        mesh.check()?;
        Ok(mesh)
    }

    /// The surfaces its triangles are made of, each once.
    #[must_use]
    pub fn surfaces(&self) -> &[String] {
        &self.surfaces
    }

    /// The positions of its triangles' corners, in meters in the model's space.
    #[must_use]
    pub fn positions(&self) -> &[Vec3] {
        &self.positions
    }

    /// Its triangles.
    #[must_use]
    pub fn triangles(&self) -> &[CollisionTriangle] {
        &self.triangles
    }

    /// The corners of `triangle`, one of its triangles, in meters in the model's space.
    #[must_use]
    pub fn corners(&self, triangle: &CollisionTriangle) -> [Vec3; 3] {
        triangle
            .corners
            .map(|corner| self.positions[corner as usize])
    }

    /// The surface `triangle`, one of its triangles, is made of.
    #[must_use]
    pub fn surface(&self, triangle: &CollisionTriangle) -> &str {
        &self.surfaces[usize::from(triangle.surface)]
    }

    /// Checks that the geometry is whole and consistent.
    fn check(&self) -> Result<(), CollisionProblem> {
        if self.triangles.is_empty() {
            return Err(CollisionProblem::NoTriangle);
        }
        if u16::try_from(self.surfaces.len()).is_err() {
            return Err(CollisionProblem::TooManySurfaces {
                count: self.surfaces.len(),
            });
        }
        let mut seen = HashSet::new();
        for name in &self.surfaces {
            if !Surfaces::is_valid_name(name) {
                return Err(CollisionProblem::InvalidSurface { name: name.clone() });
            }
            if !seen.insert(name.as_str()) {
                return Err(CollisionProblem::DuplicateSurface { name: name.clone() });
            }
        }
        if let Some(index) = self
            .positions
            .iter()
            .position(|position| !position.is_finite())
        {
            return Err(CollisionProblem::NotFinite { vertex: index });
        }
        for (index, triangle) in self.triangles.iter().enumerate() {
            self.check_triangle(triangle)
                .map_err(|problem| problem.at(index))?;
        }
        Ok(())
    }

    fn check_triangle(&self, triangle: &CollisionTriangle) -> Result<(), TriangleProblem> {
        if let Some(&corner) = triangle
            .corners
            .iter()
            .find(|&&corner| corner as usize >= self.positions.len())
        {
            return Err(TriangleProblem::Corner { corner });
        }
        let [a, b, c] = triangle.corners;
        if a == b || b == c || c == a {
            return Err(TriangleProblem::Repeated);
        }
        if usize::from(triangle.surface) >= self.surfaces.len() {
            return Err(TriangleProblem::Surface {
                surface: triangle.surface,
            });
        }
        Ok(())
    }
}

/// A collision mesh is loaded from its `.fcol` file, as `fresnel_tools` writes it.
impl Asset for CollisionMesh {
    type Error = CollisionProblem;

    fn decode(bytes: &[u8]) -> Result<Self, CollisionProblem> {
        Self::decode(bytes)
    }
}

/// What is wrong with a triangle, before it is known which one it is.
enum TriangleProblem {
    Corner { corner: u32 },
    Repeated,
    Surface { surface: u16 },
}

impl TriangleProblem {
    /// The mesh's problem, for its triangle `triangle`.
    fn at(self, triangle: usize) -> CollisionProblem {
        match self {
            Self::Corner { corner } => CollisionProblem::CornerOutOfRange { triangle, corner },
            Self::Repeated => CollisionProblem::RepeatedCorner { triangle },
            Self::Surface { surface } => CollisionProblem::SurfaceOutOfRange { triangle, surface },
        }
    }
}

/// Why bytes are not a valid [`CollisionMesh`]: the mesh fails to load, and the problem is logged with its path.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CollisionProblem {
    /// The bytes do not start as a `.fcol` file.
    NotCollision,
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
    /// A surface's name is not UTF-8 text.
    NotText {
        /// The surface, from 0.
        surface: usize,
    },
    /// The mesh has no triangle: a model with nothing collided has no collision file.
    NoTriangle,
    /// More surfaces than a triangle can name.
    TooManySurfaces {
        /// Surfaces found.
        count: usize,
    },
    /// A surface's name breaks [`Surfaces::is_valid_name`].
    InvalidSurface {
        /// The name.
        name: String,
    },
    /// A surface is named twice.
    DuplicateSurface {
        /// Its name.
        name: String,
    },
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
    /// A triangle names a surface the mesh does not have.
    SurfaceOutOfRange {
        /// The triangle, from 0.
        triangle: usize,
        /// The surface it names.
        surface: u16,
    },
}

impl fmt::Display for CollisionProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotCollision => write!(f, "not a `.fcol` collision file"),
            Self::Version { found } => write!(
                f,
                "a `.fcol` file of version {found}, where this build reads version {}: render the model again",
                format::VERSION
            ),
            Self::Length {
                found,
                expected: Some(expected),
            } => write!(f, "{found} bytes, where the header announces {expected}"),
            Self::Length {
                found,
                expected: None,
            } => write!(f, "{found} bytes: the file ends before its header does"),
            Self::NotText { surface } => write!(f, "the name of surface {surface} is not UTF-8"),
            Self::NoTriangle => write!(f, "no triangle"),
            Self::TooManySurfaces { count } => {
                write!(f, "{count} surfaces, where at most {} are read", u16::MAX)
            }
            Self::InvalidSurface { name } => write!(
                f,
                "surface `{name}`: names hold lowercase letters, digits, `_` and `-` only"
            ),
            Self::DuplicateSurface { name } => write!(f, "surface `{name}` is named twice"),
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
            Self::SurfaceOutOfRange { triangle, surface } => write!(
                f,
                "triangle {triangle} names surface {surface}, past the mesh's"
            ),
        }
    }
}

impl std::error::Error for CollisionProblem {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two triangles making a square of felt, and a third of wood standing on its edge.
    pub(super) fn mesh() -> CollisionMesh {
        CollisionMesh::new(
            vec!["felt".to_owned(), "wood".to_owned()],
            vec![
                Vec3::new(-0.5, -0.5, 0.0),
                Vec3::new(0.5, -0.5, 0.0),
                Vec3::new(0.5, 0.5, 0.0),
                Vec3::new(-0.5, 0.5, 0.0),
                Vec3::new(0.0, 0.5, 0.1),
            ],
            vec![
                CollisionTriangle {
                    corners: [0, 1, 2],
                    surface: 0,
                },
                CollisionTriangle {
                    corners: [0, 2, 3],
                    surface: 0,
                },
                CollisionTriangle {
                    corners: [2, 3, 4],
                    surface: 1,
                },
            ],
        )
        .expect("the test mesh is valid")
    }

    fn with_triangle(triangle: CollisionTriangle) -> Result<CollisionMesh, CollisionProblem> {
        let mesh = mesh();
        let mut triangles = mesh.triangles.clone();
        triangles.push(triangle);
        CollisionMesh::new(mesh.surfaces, mesh.positions, triangles)
    }

    #[test]
    fn triangles_give_their_corners_and_surface() {
        let mesh = mesh();
        let wall = mesh.triangles()[2];
        assert_eq!(mesh.surface(&wall), "wood");
        assert_eq!(mesh.corners(&wall)[2], Vec3::new(0.0, 0.5, 0.1));
    }

    #[test]
    fn indices_out_of_range_are_refused() {
        assert_eq!(
            with_triangle(CollisionTriangle {
                corners: [0, 1, 5],
                surface: 0
            }),
            Err(CollisionProblem::CornerOutOfRange {
                triangle: 3,
                corner: 5
            })
        );
        assert_eq!(
            with_triangle(CollisionTriangle {
                corners: [0, 1, 2],
                surface: 2
            }),
            Err(CollisionProblem::SurfaceOutOfRange {
                triangle: 3,
                surface: 2
            })
        );
        assert_eq!(
            with_triangle(CollisionTriangle {
                corners: [1, 1, 2],
                surface: 0
            }),
            Err(CollisionProblem::RepeatedCorner { triangle: 3 })
        );
    }

    #[test]
    fn surfaces_are_valid_names_each_once() {
        let mesh = mesh();
        let renamed = |surfaces: [&str; 2]| {
            CollisionMesh::new(
                surfaces.map(str::to_owned).to_vec(),
                mesh.positions.clone(),
                mesh.triangles.clone(),
            )
        };
        assert_eq!(
            renamed(["felt", "Wood"]),
            Err(CollisionProblem::InvalidSurface {
                name: "Wood".to_owned()
            })
        );
        assert_eq!(
            renamed(["felt", "felt"]),
            Err(CollisionProblem::DuplicateSurface {
                name: "felt".to_owned()
            })
        );
    }

    #[test]
    fn a_mesh_has_triangles_at_finite_positions() {
        let mesh = mesh();
        assert_eq!(
            CollisionMesh::new(mesh.surfaces.clone(), mesh.positions.clone(), Vec::new()),
            Err(CollisionProblem::NoTriangle)
        );
        let mut positions = mesh.positions.clone();
        positions[3].z = f32::NAN;
        assert_eq!(
            CollisionMesh::new(mesh.surfaces, positions, mesh.triangles),
            Err(CollisionProblem::NotFinite { vertex: 3 })
        );
    }
}
