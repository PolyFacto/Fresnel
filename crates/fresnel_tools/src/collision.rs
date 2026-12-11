//! A model's collision (ADR 0056, ADR 0057): what the Blender render script exports of its collided objects,
//! checked against the game's surfaces, welded, wound consistently and rid of degenerate triangles, then written
//! next to the rendered sprite as a `.fcol` file, which `pack` carries into the content.

mod error;
mod source;
mod weld;
mod winding;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use fresnel_assets::{Asset, CollisionMesh, CollisionTriangle, Surfaces};
use fresnel_core::math::Vec3;

use crate::error::Error;
use source::{CollisionSource, Face};
use weld::Welder;

pub(crate) use error::CollisionError;
pub(crate) use source::FaceProblem;

/// Name of the collision file, next to the sprite's description: rendered, or packed.
pub(crate) const COLLISION_FILE: &str = "collision.fcol";
/// Name of the file the render script exports the collided objects into, in the rendered sprite's directory: read,
/// then removed, by the tool.
pub(crate) const SOURCE_FILE: &str = "collision_source.ron";
/// The game's list of surfaces when the command line names none: in the content, at the root of the game's
/// repository, where the tools run from.
pub(crate) const DEFAULT_SURFACES_FILE: &str = "content/physics/surfaces.ron";
/// Triangles smaller than this are dropped, in square meters: a hundredth of a square millimeter, slivers left by
/// booleans, which no ball can touch.
const MIN_TRIANGLE_AREA_M2: f32 = 1.0e-8;
/// Triangles of a model above which a warning suggests simplifying its collision: six times the most of the test
/// kit's pieces (the cup, 164 triangles). A hole is tens of pieces; every triangle near the ball is tested at
/// each substep.
const TRIANGLE_BUDGET: usize = 1_000;

/// Writes the collision the render script exported into `directory`, the rendered sprite's, as its
/// [`COLLISION_FILE`]; `surfaces` names the game's list of surfaces, [`DEFAULT_SURFACES_FILE`] if `None`.
///
/// A model with nothing collided, or rendered for a game without a list of surfaces (no file where `surfaces`
/// is `None`, with a warning), has no collision file: one a former render left is removed.
///
/// # Errors
///
/// [`Error::Collision`]: the list cannot be read or is not valid, collided faces carry no material or a surface
/// the game does not list, the script's export cannot be read (a bug of the script). [`Error::WriteOutput`] if a
/// file cannot be written or removed.
pub(crate) fn export(directory: &Path, surfaces: Option<&Path>) -> Result<(), Error> {
    let collision = directory.join(COLLISION_FILE);
    let Some(text) = take(&directory.join(SOURCE_FILE))? else {
        fresnel_core::info!("nothing collides: no collision file");
        return remove(&collision);
    };
    let Some((surfaces_file, surfaces)) = load_surfaces(surfaces)? else {
        fresnel_core::warn!(
            "the model collides, but the game lists no surfaces in `{DEFAULT_SURFACES_FILE}`: its collision is not \
             exported (`--surfaces <file>` names another list; objects of the `Decor` collection do not collide)"
        );
        return remove(&collision);
    };
    let source: CollisionSource =
        ron::from_str(&text).map_err(|error| CollisionError::InvalidSource {
            problem: error.to_string(),
        })?;
    let faces = source
        .faces(&surfaces)
        .map_err(|problem| CollisionError::InvalidSource { problem })?
        .map_err(|problems| CollisionError::CollidedFaces {
            surfaces: surfaces_file,
            listed: surfaces.names().to_vec(),
            problems,
        })?;
    let built = build(&faces);
    let Some(mesh) = built.mesh else {
        fresnel_core::warn!("every collided triangle is degenerate: no collision file");
        return remove(&collision);
    };
    fs::write(&collision, mesh.encode()).map_err(|source| Error::WriteOutput {
        path: collision.clone(),
        source,
    })?;
    fresnel_core::info!(
        "collision: {} triangles, {} vertices, of {}; {} degenerate triangle(s) dropped, {} turned to agree with \
         their neighbors",
        mesh.triangles().len(),
        mesh.positions().len(),
        mesh.surfaces().join(", "),
        built.dropped,
        built.turned
    );
    if mesh.triangles().len() > TRIANGLE_BUDGET {
        fresnel_core::warn!(
            "the collision has {} triangles, above the {TRIANGLE_BUDGET} a piece should need: simplify it, \
             with a simpler stand-in in the `Collision` collection and the detail in `Decor`",
            mesh.triangles().len()
        );
    }
    Ok(())
}

/// The bytes of the collision rendered into `directory`, checked, if it has one.
///
/// # Errors
///
/// [`Error::Collision`] if it cannot be read, or is not a valid [`CollisionMesh`].
pub(crate) fn rendered(directory: &Path) -> Result<Option<Vec<u8>>, Error> {
    let path = directory.join(COLLISION_FILE);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(CollisionError::Read { path, source }.into()),
    };
    CollisionMesh::decode(&bytes).map_err(|problem| CollisionError::Invalid { path, problem })?;
    Ok(Some(bytes))
}

/// The text of the file at `path`, which is then removed; `None` if there is none.
fn take(path: &Path) -> Result<Option<String>, Error> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(CollisionError::Read {
                path: path.to_owned(),
                source,
            }
            .into());
        }
    };
    remove(path)?;
    Ok(Some(text))
}

/// Removes the file at `path`, if there is one.
pub(crate) fn remove(path: &Path) -> Result<(), Error> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(Error::WriteOutput {
            path: path.to_owned(),
            source,
        }),
    }
}

/// The game's list of surfaces, from `named`, or from [`DEFAULT_SURFACES_FILE`] if `None`, with its path: `None`
/// if the default file does not exist (a game without collisions).
fn load_surfaces(named: Option<&Path>) -> Result<Option<(PathBuf, Surfaces)>, Error> {
    let path = named.map_or_else(|| PathBuf::from(DEFAULT_SURFACES_FILE), Path::to_owned);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if named.is_none() && error.kind() == io::ErrorKind::NotFound => {
            return Ok(None);
        }
        Err(source) => return Err(CollisionError::ReadSurfaces { path, source }.into()),
    };
    match Surfaces::decode(&bytes) {
        Ok(surfaces) => Ok(Some((path, surfaces))),
        Err(problem) => Err(CollisionError::InvalidSurfaces { path, problem }.into()),
    }
}

/// What [`build`] made of the collided faces.
#[derive(Debug)]
struct Built {
    /// The mesh: `None` if every face was degenerate.
    mesh: Option<CollisionMesh>,
    /// Degenerate triangles dropped.
    dropped: usize,
    /// Triangles turned to wind as their neighbors.
    turned: usize,
}

/// The mesh of `faces`: corners welded, each connected surface wound one way, degenerate triangles dropped.
/// Vertices, triangles and surfaces keep the order the faces give them: the same faces give the same mesh.
fn build(faces: &[Face<'_>]) -> Built {
    let mut welder = Welder::default();
    let mut triangles: Vec<([u32; 3], &str)> = faces
        .iter()
        .map(|face| {
            (
                face.corners.map(|corner| welder.vertex(corner)),
                face.surface,
            )
        })
        .collect();
    let welded_positions = welder.into_positions();
    // Triangles two of whose corners were welded into one have no edge to share. Slivers do: Blender's booleans
    // leave flat triangles along the edges they split, the only link between the faces on each side. They are
    // wound with their neighbors, so that a closed solid stays closed, then dropped.
    triangles.retain(|(corners, _)| !is_collapsed(*corners));
    let mut corners: Vec<[u32; 3]> = triangles.iter().map(|(corners, _)| *corners).collect();
    let turned = winding::make_consistent(&welded_positions, &mut corners);
    let mut surfaces: Vec<String> = Vec::new();
    let mut kept = Vec::with_capacity(corners.len());
    let mut kept_surfaces = Vec::with_capacity(corners.len());
    for (corners, (_, surface)) in corners.into_iter().zip(triangles) {
        if is_sliver(&welded_positions, corners) {
            continue;
        }
        let index = surfaces
            .iter()
            .position(|known| known == surface)
            .unwrap_or_else(|| {
                surfaces.push(surface.to_owned());
                surfaces.len() - 1
            });
        kept.push(corners);
        kept_surfaces.push(u16::try_from(index).expect("the game lists fewer than 2^16 surfaces"));
    }
    let dropped = faces.len() - kept.len();
    let positions = compact(&welded_positions, &mut kept);
    let triangles = kept
        .into_iter()
        .zip(kept_surfaces)
        .map(|(corners, surface)| CollisionTriangle { corners, surface })
        .collect();
    Built {
        mesh: CollisionMesh::new(surfaces, positions, triangles).ok(),
        dropped,
        turned,
    }
}

/// Whether two corners of a triangle were welded into one.
fn is_collapsed([a, b, c]: [u32; 3]) -> bool {
    a == b || b == c || c == a
}

/// Whether the triangle of `corners`, indices into `positions`, is smaller than [`MIN_TRIANGLE_AREA_M2`]: too
/// thin for a ball to touch.
fn is_sliver(positions: &[Vec3], corners: [u32; 3]) -> bool {
    let [a, b, c] = corners.map(|corner| positions[corner as usize]);
    let twice_area = (b - a).cross(c - a).length();
    twice_area < 2.0 * MIN_TRIANGLE_AREA_M2
}

/// The vertices of `positions` that `triangles` use, in the order they first use them, with the triangles'
/// corners renumbered.
fn compact(positions: &[Vec3], triangles: &mut [[u32; 3]]) -> Vec<Vec3> {
    let mut renumbered = vec![None; positions.len()];
    let mut used = Vec::new();
    for corner in triangles.iter_mut().flatten() {
        *corner = *renumbered[*corner as usize].get_or_insert_with(|| {
            used.push(positions[*corner as usize]);
            u32::try_from(used.len() - 1).expect("fewer than 2^32 vertices")
        });
    }
    used
}

/// The text of a list of surfaces named `names`, each with the same valid values: the game's surfaces in tests.
#[cfg(test)]
pub(crate) fn surfaces_text(names: &[&str]) -> String {
    let entries: Vec<String> = names
        .iter()
        .map(|name| {
            format!("(name: \"{name}\", sliding_friction: 0.2, rolling_resistance: 0.05, restitution: 0.5)")
        })
        .collect();
    format!("Surfaces([{}])", entries.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TemporaryDirectory;

    /// A unit square of felt at the height `z`, as two triangles, its second wound the other way.
    fn square(z: f32) -> [Face<'static>; 2] {
        let corner = |x: f32, y: f32| Vec3::new(x, y, z);
        [
            Face {
                corners: [corner(0.0, 0.0), corner(1.0, 0.0), corner(1.0, 1.0)],
                surface: "felt",
            },
            Face {
                corners: [corner(0.0, 0.0), corner(0.0, 1.0), corner(1.0, 1.0)],
                surface: "felt",
            },
        ]
    }

    #[test]
    fn faces_are_welded_wound_alike_and_rid_of_degenerate_ones() {
        let [first, mut second] = square(0.0);
        // A transform's rounding.
        second.corners[2].x += 2.0e-5;
        let sliver = Face {
            corners: [
                Vec3::ZERO,
                Vec3::new(0.5, 0.0, 0.0),
                Vec3::new(1.0, 1.0e-9, 0.0),
            ],
            surface: "stone",
        };
        let wall = Face {
            corners: [
                Vec3::new(1.0, 1.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::new(0.0, 1.0, 0.1),
            ],
            surface: "wood",
        };
        let built = build(&[first, sliver, second, wall]);
        assert_eq!((built.dropped, built.turned), (1, 2));
        let mesh = built.mesh.expect("faces remain");
        assert_eq!(mesh.surfaces(), ["felt", "wood"]);
        assert_eq!(
            mesh.positions().len(),
            5,
            "the sliver's own corner is not kept"
        );
        let corners: Vec<_> = mesh
            .triangles()
            .iter()
            .map(|triangle| triangle.corners)
            .collect();
        assert_eq!(corners, [[0, 1, 2], [0, 2, 3], [2, 4, 3]]);
        assert_eq!(mesh.triangles()[2].surface, 1);
    }

    #[test]
    fn slivers_keep_a_solid_closed_while_it_is_wound() {
        // A tetrahedron whose bottom edge along X is split at its middle on the bottom face alone, as a boolean
        // leaves it: the flat triangle along that edge links the bottom to the side.
        let [a, b, c, d, middle] = [
            Vec3::ZERO,
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
            Vec3::new(0.0, 0.0, 2.0),
            Vec3::new(1.0, 0.0, 0.0),
        ];
        // Wound inwards: each is outwards backwards.
        let faces = [
            [a, c, middle],
            [middle, c, b],
            [a, b, d],
            [a, d, c],
            [b, c, d],
            [a, middle, b],
        ]
        .map(|[first, second, third]| Face {
            corners: [third, second, first],
            surface: "stone",
        });
        let built = build(&faces);
        assert_eq!((built.dropped, built.turned), (1, faces.len()));
        let mesh = built.mesh.expect("the solid has area");
        let volume: f32 = mesh
            .triangles()
            .iter()
            .map(|triangle| {
                let [a, b, c] = mesh.corners(triangle);
                a.dot(b.cross(c)) / 6.0
            })
            .sum();
        assert!(volume > 0.0, "wound outwards: {volume}");
    }

    #[test]
    fn the_same_faces_give_the_same_bytes() {
        let faces = square(0.25);
        let encode = || build(&faces).mesh.expect("faces remain").encode();
        assert_eq!(encode(), encode());
    }

    #[test]
    fn only_degenerate_faces_give_no_mesh() {
        let point = Face {
            corners: [Vec3::ONE; 3],
            surface: "felt",
        };
        assert!(build(&[point]).mesh.is_none());
    }

    /// The directory of a rendered sprite whose script exported `source`, and the game's list `surfaces`.
    fn rendered_directory(test: &str, source: Option<&str>, surfaces: &str) -> TemporaryDirectory {
        let directory = TemporaryDirectory::new(test);
        if let Some(source) = source {
            directory.write(Path::new(SOURCE_FILE), source.as_bytes());
        }
        directory.write(Path::new("surfaces.ron"), surfaces.as_bytes());
        directory
    }

    const LANE: &str = "CollisionSource(objects: [(name: \"lane\", materials: [Some(\"felt.001\")], positions: \
                        [(0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (1.0, 1.0, 0.0)], triangles: [(0, 1, 2, 0)])])";

    #[test]
    fn the_export_is_written_and_its_source_removed() {
        let directory =
            rendered_directory("collision_export", Some(LANE), &surfaces_text(&["felt"]));
        let surfaces = directory.path().join("surfaces.ron");
        export(directory.path(), Some(&surfaces)).expect("the lane is valid");
        assert!(!directory.path().join(SOURCE_FILE).exists());
        let bytes = rendered(directory.path())
            .expect("it is valid")
            .expect("it was written");
        let mesh = CollisionMesh::decode(&bytes).expect("it is valid");
        assert_eq!(mesh.surfaces(), ["felt"]);

        // Rendered again with nothing collided: the former collision goes.
        export(directory.path(), Some(&surfaces)).expect("nothing to export");
        assert_eq!(rendered(directory.path()).expect("nothing to read"), None);
    }

    #[test]
    fn unlisted_surfaces_refuse_the_export() {
        let directory =
            rendered_directory("collision_unlisted", Some(LANE), &surfaces_text(&["wood"]));
        let surfaces = directory.path().join("surfaces.ron");
        match export(directory.path(), Some(&surfaces)) {
            Err(Error::Collision(CollisionError::CollidedFaces {
                problems, listed, ..
            })) => {
                assert_eq!(listed, ["wood"]);
                assert_eq!(problems.len(), 1);
            }
            other => panic!("expected the faces to be refused, got {other:?}"),
        }
        assert!(!directory.path().join(COLLISION_FILE).exists());
    }

    #[test]
    fn a_list_named_on_the_command_line_must_exist() {
        let directory = rendered_directory("collision_no_list", Some(LANE), "");
        let missing = directory.path().join("missing.ron");
        assert!(matches!(
            export(directory.path(), Some(&missing)),
            Err(Error::Collision(CollisionError::ReadSurfaces { .. }))
        ));
    }
}
