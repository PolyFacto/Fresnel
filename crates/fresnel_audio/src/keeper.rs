//! Memory the audio thread reads, kept by the game until the audio thread is done with it, so that it is never
//! freed there: freeing may lock, or take long.

use std::sync::Arc;

use crate::sound::SoundData;
use crate::streaming::KeptStream;

/// What the game sent to the audio thread, kept until nothing else holds it.
#[derive(Default)]
pub(crate) struct Keeper {
    /// Each sound sent once, whatever the voices playing it.
    sounds: Vec<Arc<SoundData>>,
    streams: Vec<KeptStream>,
}

impl Keeper {
    /// Keeps `sound`, about to be sent to the audio thread.
    pub(crate) fn keep_sound(&mut self, sound: &Arc<SoundData>) {
        if !self.sounds.iter().any(|kept| Arc::ptr_eq(kept, sound)) {
            self.sounds.push(Arc::clone(sound));
        }
    }

    /// Keeps a stream about to be played.
    pub(crate) fn keep_stream(&mut self, stream: KeptStream) {
        self.streams.push(stream);
    }

    /// Frees what nothing else holds any more: neither the audio thread nor the game's assets.
    pub(crate) fn release_unused(&mut self) {
        self.sounds.retain(|sound| Arc::strong_count(sound) > 1);
        self.streams.retain(KeptStream::is_in_use);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::Channels;

    #[test]
    fn a_sound_is_kept_once_until_nothing_else_holds_it() {
        let sound = Arc::new(
            SoundData::new(Box::new([0.0]), Channels::Mono, 8_000).expect("the sound is valid"),
        );
        let mut keeper = Keeper::default();
        keeper.keep_sound(&sound);
        keeper.keep_sound(&sound);
        assert_eq!(Arc::strong_count(&sound), 2);
        keeper.release_unused();
        assert_eq!(Arc::strong_count(&sound), 2);
        let weak = Arc::downgrade(&sound);
        drop(sound);
        keeper.release_unused();
        assert!(weak.upgrade().is_none());
    }
}
