//! How a static model casts its shadows (ADR 0073): a setting of its [`PackSettings`](crate::PackSettings), read
//! by `fresnel_tools render`, which exports the model's shadow mesh and marks what it stands for in the sprite.

use serde::Deserialize;

/// What casts a static model's shadows in the game. An animated model casts in screen space whatever it says:
/// a mesh would not follow its poses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShadowCasting {
    /// The model's own mesh: what it renders and collides casts through its 3D shape, exactly, out of view
    /// included; what its `Decor` collection holds casts in screen space, as detail (ADR 0061).
    #[default]
    Object,
    /// Its collision mesh, the `Collision` collection's stand-ins included, for the whole model: nothing it
    /// renders casts in screen space. A stand-in larger than what it stands for shades the model itself.
    Collision,
    /// Its sprite, in screen space (ADR 0052): only what the camera sees, and as far as the march reaches.
    ScreenSpace,
}

impl ShadowCasting {
    /// Every way to cast, in the order the editor offers them.
    pub const ALL: [Self; 3] = [Self::Object, Self::Collision, Self::ScreenSpace];

    /// Its name, as files and the render script write it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Object => "object",
            Self::Collision => "collision",
            Self::ScreenSpace => "screen_space",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_is_read_by_its_name() {
        for casting in ShadowCasting::ALL {
            let read: ShadowCasting = ron::from_str(casting.name()).expect("a known name");
            assert_eq!(read, casting);
        }
    }

    #[test]
    fn a_model_casts_through_its_object_by_default() {
        assert_eq!(ShadowCasting::default(), ShadowCasting::Object);
    }
}
