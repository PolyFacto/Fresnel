//! Generates the sprites of the `light_room` demo: simple primitives, each in several
//! materials, with the image and the normal, depth and ORM maps the renderer of the engine reads.
//!
//! Run it by hand, from anywhere, as described in `docs/engine/procedures/engine.md`:
//!
//! ```text
//! cargo run -p light_room --bin generate --release
//! ```
//!
//! It writes the files into the `assets/images` folder of the demo, and prints the size and the
//! anchor of each sprite. The files are committed: the test of this binary checks that they are
//! the ones it generates, which running it again gives back, byte for byte.

mod catalogue;
mod files;
mod render;
mod shapes;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{fs, io};

use crate::catalogue::{MATERIALS, Material, Primitive, primitives, projection};
use crate::files::files;
use crate::render::{Rendered, render};

fn main() -> ExitCode {
    let folder = images_folder();
    match generate(&folder) {
        Ok(()) => {
            println!("Wrote the sprites into {}", folder.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!(
                "Could not write the sprites into {}: {error}",
                folder.display()
            );
            ExitCode::FAILURE
        }
    }
}

/// The folder of the images of the demo.
fn images_folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join("images")
}

/// Renders every primitive in every material, and writes their files into `folder`.
fn generate(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    for (primitive, material, rendered) in sprites() {
        let stem = stem(&primitive, &material);
        for file in files(&stem, &rendered)? {
            fs::write(folder.join(file.name), file.bytes)?;
        }
        let (anchor_x, anchor_y) = rendered.anchor_px;
        println!(
            "{stem}: {}×{} pixels, {:?}, anchor ({}, {}) / ({}, {}) of the size",
            rendered.width,
            rendered.height,
            primitive.orientation,
            anchor_x,
            anchor_y,
            f64::from(anchor_x) / f64::from(rendered.width),
            f64::from(anchor_y) / f64::from(rendered.height),
        );
    }
    Ok(())
}

/// Every primitive rendered in every material.
fn sprites() -> impl Iterator<Item = (Primitive, Material, Rendered)> {
    let projection = projection();
    primitives().into_iter().flat_map(move |primitive| {
        MATERIALS.into_iter().map(move |material| {
            let rendered = render(&primitive, &material, &projection);
            (primitive, material, rendered)
        })
    })
}

/// The start of the names of the files of `primitive` in `material`.
fn stem(primitive: &Primitive, material: &Material) -> String {
    format!("{}_{}", primitive.name, material.name)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fmt::Write as _;

    use fresnel_engine::assets::{AssetLoader, DepthMapLoader, ImageLoader};
    use sha2::{Digest, Sha256};

    use super::*;
    use crate::files::File;

    /// The first line of the pointer Git LFS checks out in place of a file whose content it has
    /// not fetched, as the checkout of the CI does.
    const LFS_POINTER_START: &str = "version https://git-lfs.github.com/spec/v1
";

    /// Whether `committed`, a file as checked out, is `bytes`: the file itself, or the Git LFS
    /// pointer to it, which gives its SHA-256 and its size.
    fn is_committed_as(committed: &[u8], bytes: &[u8]) -> bool {
        let Some(pointer) = std::str::from_utf8(committed)
            .ok()
            .and_then(|text| text.strip_prefix(LFS_POINTER_START))
        else {
            return committed == bytes;
        };
        let hash = Sha256::digest(bytes)
            .iter()
            .fold(String::new(), |mut hex, byte| {
                write!(hex, "{byte:02x}").unwrap();
                hex
            });
        let lines: BTreeSet<&str> = pointer.lines().collect();
        lines.contains(format!("oid sha256:{hash}").as_str())
            && lines.contains(format!("size {}", bytes.len()).as_str())
    }

    #[test]
    fn the_committed_sprites_are_those_the_generator_writes() {
        let folder = images_folder();
        let mut expected = BTreeSet::new();
        for (primitive, material, rendered) in sprites() {
            for File { name, bytes } in files(&stem(&primitive, &material), &rendered).unwrap() {
                let committed = fs::read(folder.join(&name))
                    .unwrap_or_else(|error| panic!("{name} cannot be read: {error}"));
                assert!(
                    is_committed_as(&committed, &bytes),
                    "{name} is not the file the generator writes: run it again (see main.rs)"
                );
                expected.insert(name);
            }
        }
        let present: BTreeSet<String> = fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(
            present, expected,
            "the folder holds files the generator does not write"
        );
    }

    #[test]
    fn the_engine_loads_the_files_as_the_image_and_the_maps_of_a_sprite() {
        for (primitive, material, rendered) in sprites() {
            let [color, normal, depth, orm] =
                files(&stem(&primitive, &material), &rendered).unwrap();
            let size = (rendered.width, rendered.height);
            for file in [color, normal, orm] {
                let image = ImageLoader.load(&file.bytes).unwrap();
                assert_eq!((image.width(), image.height()), size, "{}", file.name);
            }
            assert!(depth.name.ends_with("_depth.png"), "{}", depth.name);
            let depth_map = DepthMapLoader.load(&depth.bytes).unwrap();
            assert_eq!((depth_map.width(), depth_map.height()), size);
            assert_eq!(depth_map.samples(), rendered.depth.as_slice());
        }
    }

    #[test]
    fn a_git_lfs_pointer_stands_for_the_file_of_its_hash_and_size() {
        let bytes = b"abc";
        // The SHA-256 of "abc", from FIPS 180-2.
        let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let pointer = format!(
            "{LFS_POINTER_START}oid sha256:{hash}
size 3
"
        );
        assert!(is_committed_as(pointer.as_bytes(), bytes));
        assert!(!is_committed_as(pointer.as_bytes(), b"abd"));
        let wrong_size = format!(
            "{LFS_POINTER_START}oid sha256:{hash}
size 4
"
        );
        assert!(!is_committed_as(wrong_size.as_bytes(), bytes));
        assert!(is_committed_as(bytes, bytes));
        assert!(!is_committed_as(b"abd", bytes));
    }

    #[test]
    fn the_maps_are_the_size_of_their_image_and_opaque_where_the_shape_is() {
        for (primitive, material, rendered) in sprites() {
            let pixels = rendered.width as usize * rendered.height as usize;
            assert_eq!(rendered.color.len(), pixels * 4);
            assert_eq!(rendered.normal.len(), pixels * 4);
            assert_eq!(rendered.orm.len(), pixels * 4);
            assert_eq!(rendered.depth.len(), pixels);
            let alpha = |image: &[u8], pixel: usize| image[pixel * 4 + 3];
            for pixel in 0..pixels {
                let covered = alpha(&rendered.color, pixel) > 0;
                assert_eq!(alpha(&rendered.normal, pixel) > 0, covered);
                assert_eq!(alpha(&rendered.orm, pixel) > 0, covered);
            }
            let name = stem(&primitive, &material);
            let row = |row: u32| row as usize * rendered.width as usize;
            // The margin is fully transparent.
            let edges = (0..rendered.width as usize)
                .chain(row(rendered.height - 1)..pixels)
                .chain((0..rendered.height).map(row));
            for pixel in edges {
                assert_eq!(alpha(&rendered.color, pixel), 0, "{name}: pixel {pixel}");
            }
        }
    }
}
