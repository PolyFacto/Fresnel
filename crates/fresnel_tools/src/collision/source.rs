//! What the Blender render script exports of a model's collision: each collided object's triangles, as Blender
//! evaluates them (modifiers and transforms applied), with the materials of its slots. The tool checks and fixes
//! them; the script only reads Blender.

use std::fmt;

use fresnel_assets::Surfaces;
use fresnel_core::math::Vec3;
use serde::Deserialize;

/// The collided objects of a model, as the render script writes them, in RON: objects by name, each its own
/// vertices.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct CollisionSource {
    pub(super) objects: Vec<SourceObject>,
}

/// One collided object: its triangles in the model's space.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct SourceObject {
    /// Its name in Blender.
    pub(super) name: String,
    /// The material of each of its slots, by name: `None` for an empty slot.
    pub(super) materials: Vec<Option<String>>,
    /// Its vertices, in meters in the model's space (Z up, from the model's origin).
    pub(super) positions: Vec<Vec3>,
    /// Its triangles: three vertices, then the slot of the face's material, which may lie past the slots (a
    /// face whose slot was removed: no material).
    pub(super) triangles: Vec<(u32, u32, u32, u32)>,
}

/// A collided face: its corners, in meters in the model's space, and the surface it is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Face<'a> {
    pub(super) corners: [Vec3; 3],
    pub(super) surface: &'a str,
}

/// Why a collided face cannot be exported: the founder's to fix in the model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FaceProblem {
    /// Faces of the object have no material.
    NoMaterial {
        /// The object.
        object: String,
    },
    /// Faces of the object have a material whose surface the game does not list.
    UnlistedSurface {
        /// The object.
        object: String,
        /// The material.
        material: String,
        /// The surface its name gives.
        surface: String,
    },
}

impl fmt::Display for FaceProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoMaterial { object } => write!(
                f,
                "object `{object}` has collided faces without material: give them a material named after a \
                 surface, or put the object in the `Decor` collection"
            ),
            Self::UnlistedSurface {
                object,
                material,
                surface,
            } => write!(
                f,
                "object `{object}`, material `{material}`: surface `{surface}` is not one of the game's"
            ),
        }
    }
}

/// The surface a material's name gives: the name up to its first dot. `felt`, `felt.dark` and `felt.001` (the
/// suffix Blender gives a copy) are all felt.
fn surface_of(material: &str) -> &str {
    material.split('.').next().unwrap_or(material)
}

impl CollisionSource {
    /// Every collided face, object after object, each with the surface its material gives, among `surfaces`.
    ///
    /// # Errors
    ///
    /// `Ok(Err(problems))` lists the founder's mistakes, each once in the order met: faces without material,
    /// faces whose surface `surfaces` does not list. `Err(problem)` says that the script wrote a triangle naming
    /// a vertex its object lacks: a bug of the script.
    pub(super) fn faces<'a>(
        &'a self,
        surfaces: &Surfaces,
    ) -> Result<Result<Vec<Face<'a>>, Vec<FaceProblem>>, String> {
        let mut faces = Vec::new();
        let mut problems = Vec::new();
        for object in &self.objects {
            for &(a, b, c, slot) in &object.triangles {
                let corner = |index: u32| {
                    object
                        .positions
                        .get(index as usize)
                        .copied()
                        .ok_or_else(|| {
                            format!(
                                "object `{}` has a triangle naming vertex {index} of {}",
                                object.name,
                                object.positions.len()
                            )
                        })
                };
                let corners = [corner(a)?, corner(b)?, corner(c)?];
                let material = object
                    .materials
                    .get(slot as usize)
                    .and_then(Option::as_deref);
                let problem = match material {
                    None => FaceProblem::NoMaterial {
                        object: object.name.clone(),
                    },
                    Some(material) if surfaces.contains(surface_of(material)) => {
                        faces.push(Face {
                            corners,
                            surface: surface_of(material),
                        });
                        continue;
                    }
                    Some(material) => FaceProblem::UnlistedSurface {
                        object: object.name.clone(),
                        material: material.to_owned(),
                        surface: surface_of(material).to_owned(),
                    },
                };
                if !problems.contains(&problem) {
                    problems.push(problem);
                }
            }
        }
        Ok(if problems.is_empty() {
            Ok(faces)
        } else {
            Err(problems)
        })
    }
}

#[cfg(test)]
mod tests {
    use fresnel_assets::Asset;

    use super::*;

    fn surfaces() -> Surfaces {
        Surfaces::decode(crate::collision::surfaces_text(&["felt", "wood"]).as_bytes())
            .expect("the list is valid")
    }

    /// An object of one triangle per slot of `materials`, each made of that slot's material.
    fn object(name: &str, materials: &[Option<&str>]) -> SourceObject {
        SourceObject {
            name: name.to_owned(),
            materials: materials
                .iter()
                .map(|material| material.map(str::to_owned))
                .collect(),
            positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y],
            triangles: (0..materials.len() as u32)
                .map(|slot| (0, 1, 2, slot))
                .collect(),
        }
    }

    #[test]
    fn the_source_reads_as_the_script_writes_it() {
        let text = "// Exported by Fresnel's Blender render script.\nCollisionSource(objects: [(name: \"lane\", \
                    materials: [Some(\"felt\"), None], positions: [(0.5, -0.5, 0.1)], triangles: [(0, 0, 0, 1)])])";
        let source: CollisionSource = ron::from_str(text).expect("the source is valid");
        assert_eq!(source.objects[0].materials, [Some("felt".to_owned()), None]);
        assert_eq!(source.objects[0].positions, [Vec3::new(0.5, -0.5, 0.1)]);
    }

    #[test]
    fn a_face_is_made_of_its_materials_name_up_to_the_first_dot() {
        let source = CollisionSource {
            objects: vec![object("lane", &[Some("felt.dark.001"), Some("wood")])],
        };
        let surfaces = surfaces();
        let faces = source
            .faces(&surfaces)
            .expect("the source is valid")
            .expect("every face is listed");
        assert_eq!(
            faces.iter().map(|face| face.surface).collect::<Vec<_>>(),
            ["felt", "wood"]
        );
        assert_eq!(faces[0].corners, [Vec3::ZERO, Vec3::X, Vec3::Y]);
    }

    #[test]
    fn every_mistake_is_listed_once_naming_the_object_and_the_material() {
        let mut lane = object("lane", &[None, Some("Felt"), Some("felt")]);
        // A face whose slot was removed, and a second face of the same unlisted material.
        lane.triangles.extend([(0, 1, 2, 7), (0, 1, 2, 1)]);
        let source = CollisionSource {
            objects: vec![lane, object("rail", &[Some("sand.001")])],
        };
        let problems = source
            .faces(&surfaces())
            .expect("the source is valid")
            .expect_err("mistakes");
        assert_eq!(
            problems,
            [
                FaceProblem::NoMaterial {
                    object: "lane".to_owned()
                },
                FaceProblem::UnlistedSurface {
                    object: "lane".to_owned(),
                    material: "Felt".to_owned(),
                    surface: "Felt".to_owned(),
                },
                FaceProblem::UnlistedSurface {
                    object: "rail".to_owned(),
                    material: "sand.001".to_owned(),
                    surface: "sand".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn a_triangle_beyond_its_objects_vertices_is_a_bug_of_the_script() {
        let mut lane = object("lane", &[Some("felt")]);
        lane.triangles.push((0, 1, 3, 0));
        let source = CollisionSource {
            objects: vec![lane],
        };
        assert_eq!(
            source.faces(&surfaces()),
            Err("object `lane` has a triangle naming vertex 3 of 3".to_owned())
        );
    }
}
