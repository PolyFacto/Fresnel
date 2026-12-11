//! Little-endian values read from, and written to, the engine's own binary files (`.fcol`, `.fshm`).

use fresnel_core::math::Vec3;

/// Reads little-endian values from the start of bytes, one after the other.
pub(crate) struct ByteReader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> ByteReader<'a> {
    /// A reader at the start of `bytes`.
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    /// Bytes read so far.
    pub(crate) fn position(&self) -> usize {
        self.at
    }

    /// The next `length` bytes, if there are that many.
    pub(crate) fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let taken = self.bytes.get(self.at..self.at.checked_add(length)?)?;
        self.at += length;
        Some(taken)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }

    pub(crate) fn u8(&mut self) -> Option<u8> {
        self.array().map(u8::from_le_bytes)
    }

    pub(crate) fn u16(&mut self) -> Option<u16> {
        self.array().map(u16::from_le_bytes)
    }

    pub(crate) fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    pub(crate) fn f32(&mut self) -> Option<f32> {
        self.array().map(f32::from_le_bytes)
    }

    /// Three `f32`, x then y then z.
    pub(crate) fn vec3(&mut self) -> Option<Vec3> {
        Some(Vec3::new(self.f32()?, self.f32()?, self.f32()?))
    }

    /// Three `u32`: a triangle's corners.
    pub(crate) fn corners(&mut self) -> Option<[u32; 3]> {
        Some([self.u32()?, self.u32()?, self.u32()?])
    }
}

/// Bytes of a [`Vec3`] as [`put_vec3`] writes it.
pub(crate) const VEC3_BYTES: usize = 12;
/// Bytes of a triangle's corners as [`put_corners`] writes them.
pub(crate) const CORNERS_BYTES: usize = 12;

/// Appends `value` to `bytes`: three little-endian `f32`, x then y then z.
pub(crate) fn put_vec3(bytes: &mut Vec<u8>, value: Vec3) {
    for component in value.to_array() {
        bytes.extend_from_slice(&component.to_le_bytes());
    }
}

/// Appends a triangle's `corners` to `bytes`: three little-endian `u32`.
pub(crate) fn put_corners(bytes: &mut Vec<u8>, corners: [u32; 3]) {
    for corner in corners {
        bytes.extend_from_slice(&corner.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_read_back_as_written() {
        let mut bytes = vec![7];
        put_vec3(&mut bytes, Vec3::new(-0.5, 1.0, 2.5));
        put_corners(&mut bytes, [1, 2, 70_000]);
        assert_eq!(bytes.len(), 1 + VEC3_BYTES + CORNERS_BYTES);
        let mut reader = ByteReader::new(&bytes);
        assert_eq!(reader.u8(), Some(7));
        assert_eq!(reader.vec3(), Some(Vec3::new(-0.5, 1.0, 2.5)));
        assert_eq!(reader.corners(), Some([1, 2, 70_000]));
        assert_eq!(reader.position(), bytes.len());
        assert_eq!(reader.u8(), None, "nothing left");
    }
}
