//! The files of a rendered sprite: its image and its maps, encoded as the engine loads them.

use png::{BitDepth, ColorType, Encoder, EncodingError};

use crate::render::Rendered;

/// A file of the assets: its name in the folder of the images, and its bytes.
pub(crate) struct File {
    pub(crate) name: String,
    pub(crate) bytes: Vec<u8>,
}

/// The four files of `rendered`, whose names start with `stem`: its image, `<stem>.png`, its
/// normal map, `<stem>_normal.png`, its depth map, `<stem>_depth.png`, and its ORM map,
/// `<stem>_orm.png`.
///
/// # Errors
///
/// Fails when a PNG file cannot be encoded.
pub(crate) fn files(stem: &str, rendered: &Rendered) -> Result<[File; 4], EncodingError> {
    let rgba = |suffix: &str, pixels: &[u8]| {
        Ok::<_, EncodingError>(File {
            name: format!("{stem}{suffix}.png"),
            bytes: encode(rendered, ColorType::Rgba, BitDepth::Eight, pixels)?,
        })
    };
    // The samples of a PNG file are big-endian.
    let depth: Vec<u8> = rendered
        .depth
        .iter()
        .flat_map(|sample| sample.to_be_bytes())
        .collect();
    Ok([
        rgba("", &rendered.color)?,
        rgba("_normal", &rendered.normal)?,
        File {
            name: format!("{stem}_depth.png"),
            bytes: encode(rendered, ColorType::Grayscale, BitDepth::Sixteen, &depth)?,
        },
        rgba("_orm", &rendered.orm)?,
    ])
}

/// The PNG file of the pixels of an image of the size of `rendered`.
fn encode(
    rendered: &Rendered,
    color: ColorType,
    depth: BitDepth,
    pixels: &[u8],
) -> Result<Vec<u8>, EncodingError> {
    let mut bytes = Vec::new();
    let mut encoder = Encoder::new(&mut bytes, rendered.width, rendered.height);
    encoder.set_color(color);
    encoder.set_depth(depth);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(pixels)?;
    writer.finish()?;
    Ok(bytes)
}
