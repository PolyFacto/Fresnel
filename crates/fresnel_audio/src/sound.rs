//! The sounds: the assets read from the sound files, decoded at once or while they play.

use std::error::Error;
use std::fmt;
use std::io::Cursor;
use std::sync::Arc;
use std::time::Duration;

use fresnel_assets::{Asset, AssetLoader};
use kira::sound::FromFileError;
use kira::sound::static_sound::StaticSoundData;
use kira::sound::streaming::StreamingSoundData;

/// The extensions of the sound files, without the dot: WAV, Ogg Vorbis and FLAC.
pub const SOUND_EXTENSIONS: &[&str] = &["wav", "ogg", "flac"];

/// A sound decoded once, when it loads, for the short sounds played often, such as the effects.
///
/// It is read by the [`SoundLoader`], from the files of [`SOUND_EXTENSIONS`]. Its samples stay in
/// memory, and each play shares them.
pub struct Sound {
    data: StaticSoundData,
}

impl Asset for Sound {}

impl Sound {
    /// How long the sound lasts, played once.
    #[must_use]
    pub fn duration(&self) -> Duration {
        self.data.duration()
    }

    /// The samples of the sound, to play.
    pub(crate) fn data(&self) -> &StaticSoundData {
        &self.data
    }
}

/// A sound decoded while it plays, for the long sounds, such as the music and the ambiences.
///
/// It is read by the [`StreamedSoundLoader`], from the files of [`SOUND_EXTENSIONS`]. Only the
/// file stays in memory: a few minutes of music decoded at once would take tens of megabytes.
pub struct StreamedSound {
    file: Arc<[u8]>,
    duration: Duration,
}

impl Asset for StreamedSound {}

impl StreamedSound {
    /// How long the sound lasts, played once.
    #[must_use]
    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// A decoder of the sound, from its start, to play.
    pub(crate) fn decoder(&self) -> Result<StreamingSoundData<FromFileError>, SoundError> {
        StreamingSoundData::from_cursor(Cursor::new(Arc::clone(&self.file))).map_err(SoundError)
    }
}

/// Reads a [`Sound`] from a file of [`SOUND_EXTENSIONS`], and decodes it.
pub struct SoundLoader;

impl AssetLoader for SoundLoader {
    type Asset = Sound;
    type Error = SoundError;

    fn extensions(&self) -> &[&str] {
        SOUND_EXTENSIONS
    }

    fn load(&self, bytes: &[u8]) -> Result<Sound, SoundError> {
        let data = StaticSoundData::from_cursor(Cursor::new(bytes)).map_err(SoundError)?;
        Ok(Sound { data })
    }
}

/// Reads a [`StreamedSound`] from a file of [`SOUND_EXTENSIONS`], and checks that it can be
/// decoded.
pub struct StreamedSoundLoader;

impl AssetLoader for StreamedSoundLoader {
    type Asset = StreamedSound;
    type Error = SoundError;

    fn extensions(&self) -> &[&str] {
        SOUND_EXTENSIONS
    }

    fn load(&self, bytes: &[u8]) -> Result<StreamedSound, SoundError> {
        let mut sound = StreamedSound {
            file: Arc::from(bytes),
            duration: Duration::ZERO,
        };
        // Reading the header of the file finds its errors now rather than when it plays.
        sound.duration = sound.decoder()?.duration();
        Ok(sound)
    }
}

/// Why a sound file cannot be read: its format is not one of [`SOUND_EXTENSIONS`], or its data is
/// not valid.
#[derive(Debug)]
pub struct SoundError(FromFileError);

impl fmt::Display for SoundError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the sound cannot be decoded: {}", self.0)
    }
}

impl Error for SoundError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.0)
    }
}
