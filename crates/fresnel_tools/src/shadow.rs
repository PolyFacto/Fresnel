//! A static model's shadow mesh (ADR 0061): what the Blender render script exports of the objects casting through
//! it, as the model's pack settings choose (ADR 0073: what it renders and collides, or its collision), welded and
//! rid of degenerate triangles, then written next to the rendered sprite as a `.fshm` file, which `pack` carries
//! into the content.

use std::path::Path;

use fresnel_assets::{PackedSprite, ShadowMesh};
use fresnel_core::math::Vec3;
use serde::Deserialize;

use crate::error::Error;
use crate::exported;
use crate::triangles::{Welder, compact, is_collapsed, is_sliver};

/// Name of the file the render script exports the shadow's objects into, in the rendered sprite's directory: read,
/// then removed, by the tool.
pub(crate) const SOURCE_FILE: &str = "shadow_source.ron";
/// Triangles of a model's shadow above which a warning suggests simplifying it: twice a model's collision budget
/// (`collision::TRIANGLE_BUDGET`). A light moving among the pieces (the ball's) draws every triangle of the level
/// six times a frame.
const TRIANGLE_BUDGET: usize = 2_000;

/// The objects whose shadows a mesh casts, as the render script writes them, in RON: objects by name, each its own
/// vertices.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct ShadowSource {
    objects: Vec<SourceObject>,
}

/// One object: its triangles in the model's space.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct SourceObject {
    /// Its name in Blender.
    name: String,
    /// Its vertices, in meters in the model's space (Z up, from the model's origin).
    positions: Vec<Vec3>,
    /// Its triangles: three vertices each.
    triangles: Vec<[u32; 3]>,
}

/// Writes the shadow mesh the render script exported into `directory`, the rendered sprite's, as its
/// [`PackedSprite::SHADOW_MESH_FILE`]. A model whose shadows no mesh casts (animated, cast in screen space, or with
/// nothing rendered that collides) has none: one a former render left is removed.
///
/// # Errors
///
/// [`Error::InvalidShadowSource`] or [`Error::ReadShadow`] if the script's export cannot be read (a bug of the
/// script); [`Error::WriteOutput`] if a file cannot be written or removed.
pub(crate) fn export(directory: &Path) -> Result<(), Error> {
    let shadow = directory.join(PackedSprite::SHADOW_MESH_FILE);
    let source_file = directory.join(SOURCE_FILE);
    let Some(text) = exported::take(&source_file, |source| Error::ReadShadow {
        path: source_file.clone(),
        source,
    })?
    else {
        fresnel_core::info!("no shadow mesh: the model casts its shadows in screen space");
        return exported::remove(&shadow);
    };
    let source: ShadowSource =
        ron::from_str(&text).map_err(|error| Error::InvalidShadowSource {
            problem: error.to_string(),
        })?;
    let Some(mesh) = build(&source).map_err(|problem| Error::InvalidShadowSource { problem })?
    else {
        fresnel_core::warn!("every triangle casting the shadow is degenerate: no shadow mesh");
        return exported::remove(&shadow);
    };
    exported::write(&shadow, &mesh.encode())?;
    fresnel_core::info!(
        "shadow mesh: {} triangles, {} vertices",
        mesh.triangles().len(),
        mesh.positions().len()
    );
    if mesh.triangles().len() > TRIANGLE_BUDGET {
        fresnel_core::warn!(
            "the shadow mesh has {} triangles, above the {TRIANGLE_BUDGET} a piece should need: simplify the \
             collided objects, with the detail in the `Decor` collection, or cast through a simpler collision \
             (`shadow: collision` in the model's pack settings)",
            mesh.triangles().len()
        );
    }
    Ok(())
}

/// The bytes of the shadow mesh rendered into `directory`, checked, if it has one.
///
/// # Errors
///
/// [`Error::ReadShadow`] if it cannot be read, [`Error::InvalidShadow`] if it is not a valid [`ShadowMesh`].
pub(crate) fn rendered(directory: &Path) -> Result<Option<Vec<u8>>, Error> {
    let path = directory.join(PackedSprite::SHADOW_MESH_FILE);
    let bytes = match exported::read(&path) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Ok(None),
        Err(source) => return Err(Error::ReadShadow { path, source }),
    };
    ShadowMesh::decode(&bytes).map_err(|problem| Error::InvalidShadow { path, problem })?;
    Ok(Some(bytes))
}

/// The mesh of every object of `source`: corners welded, degenerate triangles dropped; `None` if every triangle was
/// degenerate. The same source gives the same mesh.
///
/// # Errors
///
/// What is wrong if a triangle names a vertex its object lacks: a bug of the script.
fn build(source: &ShadowSource) -> Result<Option<ShadowMesh>, String> {
    let mut welder = Welder::default();
    let mut triangles = Vec::new();
    for object in &source.objects {
        for corners in &object.triangles {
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
            let [a, b, c] = [
                corner(corners[0])?,
                corner(corners[1])?,
                corner(corners[2])?,
            ];
            triangles.push([a, b, c].map(|corner| welder.vertex(corner)));
        }
    }
    let welded = welder.into_positions();
    triangles.retain(|&corners| !is_collapsed(corners) && !is_sliver(&welded, corners));
    let positions = compact(&welded, &mut triangles);
    Ok(ShadowMesh::new(positions, triangles).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TemporaryDirectory;

    /// A unit square at the height 0.1, as two objects of a triangle each, meeting along the diagonal, and a
    /// degenerate triangle.
    const SQUARE: &str = "// Exported by Fresnel's Blender render script.\nShadowSource(objects: [\
        (name: \"a\", positions: [(0.0, 0.0, 0.1), (1.0, 0.0, 0.1), (1.0, 1.0, 0.1)], triangles: [(0, 1, 2)]), \
        (name: \"b\", positions: [(0.0, 0.0, 0.1), (1.0, 1.0, 0.1), (0.0, 1.0, 0.1), (0.5, 0.5, 0.1)], \
        triangles: [(0, 1, 2), (0, 3, 1)])])";

    #[test]
    fn objects_are_welded_into_one_mesh_without_degenerate_triangles() {
        let source: ShadowSource = ron::from_str(SQUARE).expect("the source is valid");
        let mesh = build(&source)
            .expect("the source is valid")
            .expect("triangles remain");
        assert_eq!(mesh.positions().len(), 4, "the diagonal is shared");
        assert_eq!(mesh.triangles(), [[0, 1, 2], [0, 2, 3]]);
    }

    #[test]
    fn a_triangle_beyond_its_objects_vertices_is_a_bug_of_the_script() {
        let source = ShadowSource {
            objects: vec![SourceObject {
                name: "post".to_owned(),
                positions: vec![Vec3::ZERO, Vec3::X],
                triangles: vec![[0, 1, 2]],
            }],
        };
        assert_eq!(
            build(&source),
            Err("object `post` has a triangle naming vertex 2 of 2".to_owned())
        );
    }

    #[test]
    fn the_export_is_written_its_source_removed_and_a_former_one_removed_once_gone() {
        let directory = TemporaryDirectory::new("shadow_export");
        directory.write(Path::new(SOURCE_FILE), SQUARE.as_bytes());
        export(directory.path()).expect("the square is valid");
        assert!(!directory.path().join(SOURCE_FILE).exists());
        let bytes = rendered(directory.path())
            .expect("it is valid")
            .expect("it was written");
        assert_eq!(
            ShadowMesh::decode(&bytes).map(|mesh| mesh.triangles().len()),
            Ok(2)
        );

        // Rendered again as an animated model: no source, the former mesh goes.
        export(directory.path()).expect("nothing to export");
        assert_eq!(rendered(directory.path()).expect("nothing to read"), None);
    }
}
