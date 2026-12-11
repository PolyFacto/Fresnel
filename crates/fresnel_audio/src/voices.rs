//! The game's side of the voices: which slots play, at which priority, and which voice to cut when too many
//! play.

use crate::shared::Shared;

/// Bits of a voice's number that hold its slot, below its generation: voice slots fit in 16 bits.
const SLOT_BITS: u32 = 16;
/// Every voice's number is below it: exact in a Luau number (an `f64`, exact up to 2⁵³).
const NUMBER_LIMIT: f64 = (1_u64 << (SLOT_BITS + u32::BITS)) as f64;

/// A sound playing, as the game names it to change or stop it: given by [`Audio::play`](crate::Audio::play).
///
/// Once its sound is over, or it was stopped or cut, it names nothing: what is asked of it does nothing, even
/// when its slot plays another sound since, the same way a despawned entity's handle matches nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Voice {
    slot: u16,
    /// Counts the voices played in the slot, from 1.
    generation: u32,
}

impl Voice {
    pub(crate) fn slot(self) -> usize {
        usize::from(self.slot)
    }

    pub(crate) fn generation(self) -> u32 {
        self.generation
    }

    /// The number scripts see the voice as: a whole number, the same for the same voice.
    pub(crate) fn to_number(self) -> f64 {
        f64::from(self.generation) * f64::from(1_u32 << SLOT_BITS) + f64::from(self.slot)
    }

    /// The voice a script's number names, if it is the number of a voice.
    pub(crate) fn from_number(number: f64) -> Option<Self> {
        if !(0.0..NUMBER_LIMIT).contains(&number) || number.fract() != 0.0 {
            return None;
        }
        // Exact: a whole number below 2⁴⁸.
        let bits = number as u64;
        Some(Self {
            slot: (bits & u64::from(u16::MAX)) as u16,
            generation: u32::try_from(bits >> SLOT_BITS).ok()?,
        })
    }
}

/// Where a slot stands, as the game sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum SlotState {
    /// No voice, or the last one is over.
    Free,
    /// A voice plays, counted in the voice limit.
    Playing {
        priority: u8,
        volume: f32,
        /// When it started, counted in voices: the oldest is cut first among equals.
        order: u64,
    },
    /// A voice fades out after being stopped or cut, no longer counted in the limit.
    Releasing,
}

#[derive(Clone, Copy, Debug)]
struct Slot {
    /// The generation of the slot's latest voice.
    generation: u32,
    state: SlotState,
}

/// What [`VoiceTable::allocate`] found for a new voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Allocation {
    /// A slot for the new voice.
    Voice(Voice),
    /// A slot for the new voice, the limit reached: `cut` must fade out to make room.
    Cutting { voice: Voice, cut: Voice },
    /// Every voice playing matters more: the new one does not play.
    Refused,
}

/// The voice slots, as the game sees them: the mixer's own may lag behind by a few frames.
pub(crate) struct VoiceTable {
    slots: Vec<Slot>,
    /// How many voices play at once.
    limit: usize,
    /// Slots [`Playing`](SlotState::Playing).
    playing: usize,
    /// The order of the next voice.
    next_order: u64,
}

impl VoiceTable {
    /// `slots` free slots, `limit` of them playing at once at most.
    pub(crate) fn new(slots: usize, limit: usize) -> Self {
        Self {
            slots: vec![
                Slot {
                    generation: 0,
                    state: SlotState::Free,
                };
                slots
            ],
            limit,
            playing: 0,
            next_order: 0,
        }
    }

    /// How many voices play at once from now on: voices beyond a lowered limit play on, and new ones cut them.
    pub(crate) fn set_limit(&mut self, limit: usize) {
        self.limit = limit;
    }

    /// How many voices play, those fading out after a stop not counted.
    pub(crate) fn playing(&self) -> usize {
        self.playing
    }

    /// Frees the slots whose voice the audio thread ended.
    pub(crate) fn collect_finished(&mut self, shared: &Shared) {
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if slot.state != SlotState::Free && shared.finished(index) == slot.generation {
                if matches!(slot.state, SlotState::Playing { .. }) {
                    self.playing -= 1;
                }
                slot.state = SlotState::Free;
            }
        }
    }

    /// A slot for a new voice of `priority` playing at `volume`; when the limit is reached, the voice to cut
    /// for it: the one of lowest priority, then the quietest, then the oldest, if its priority is not above
    /// `priority`.
    pub(crate) fn allocate(&mut self, priority: u8, volume: f32) -> Allocation {
        let cut = if self.playing >= self.limit {
            match self.voice_to_cut(priority) {
                Some(cut) => Some(cut),
                None => return Allocation::Refused,
            }
        } else {
            None
        };
        let Some(index) = self
            .slots
            .iter()
            .position(|slot| slot.state == SlotState::Free)
        else {
            // Every slot plays or fades out: far more voices were cut within a few milliseconds than play.
            return Allocation::Refused;
        };
        if let Some(cut) = cut {
            self.release(cut);
        }
        let slot = &mut self.slots[index];
        slot.generation = slot.generation.wrapping_add(1).max(1);
        slot.state = SlotState::Playing {
            priority,
            volume,
            order: self.next_order,
        };
        self.next_order += 1;
        self.playing += 1;
        let voice = Voice {
            slot: index as u16,
            generation: slot.generation,
        };
        match cut {
            Some(cut) => Allocation::Cutting { voice, cut },
            None => Allocation::Voice(voice),
        }
    }

    /// The voice to cut for a new one of `priority`.
    fn voice_to_cut(&self, priority: u8) -> Option<Voice> {
        let rank = |state: &SlotState| match *state {
            SlotState::Playing {
                priority,
                volume,
                order,
            } => Some((priority, volume, order)),
            SlotState::Free | SlotState::Releasing => None,
        };
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| rank(&slot.state).map(|rank| (index, slot, rank)))
            .filter(|&(_, _, (voice_priority, _, _))| voice_priority <= priority)
            .min_by(|(_, _, a), (_, _, b)| {
                a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2))
            })
            .map(|(index, slot, _)| Voice {
                slot: index as u16,
                generation: slot.generation,
            })
    }

    /// Frees the slot of `voice`, just allocated, whose command could not be sent.
    pub(crate) fn cancel(&mut self, voice: Voice) {
        if self.is_playing(voice) {
            self.playing -= 1;
            self.slots[voice.slot()].state = SlotState::Free;
        }
    }

    /// Whether `voice` plays, and is counted in the limit.
    pub(crate) fn is_playing(&self, voice: Voice) -> bool {
        self.slot_of(voice)
            .is_some_and(|slot| matches!(slot.state, SlotState::Playing { .. }))
    }

    /// Whether `voice` is still heard: playing, or fading out.
    pub(crate) fn is_alive(&self, voice: Voice) -> bool {
        self.slot_of(voice)
            .is_some_and(|slot| slot.state != SlotState::Free)
    }

    /// The slot of `voice`, if it holds it still; `None` too for a voice of a slot the table lacks, which a
    /// script may name.
    fn slot_of(&self, voice: Voice) -> Option<&Slot> {
        self.slots
            .get(voice.slot())
            .filter(|slot| slot.generation == voice.generation)
    }

    /// `voice` now plays at `volume`, which ranks it when a voice must be cut.
    pub(crate) fn set_volume(&mut self, voice: Voice, new_volume: f32) {
        if self.is_playing(voice)
            && let SlotState::Playing { volume, .. } = &mut self.slots[voice.slot()].state
        {
            *volume = new_volume;
        }
    }

    /// `voice` fades out, no longer counted in the limit, until the audio thread ends it.
    pub(crate) fn release(&mut self, voice: Voice) {
        if self.is_playing(voice) {
            self.playing -= 1;
            self.slots[voice.slot()].state = SlotState::Releasing;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(allocation: Allocation) -> Voice {
        match allocation {
            Allocation::Voice(voice) | Allocation::Cutting { voice, .. } => voice,
            Allocation::Refused => panic!("the voice is refused"),
        }
    }

    #[test]
    fn beyond_the_limit_the_lowest_priority_then_the_quietest_voice_is_cut() {
        let mut table = VoiceTable::new(8, 3);
        let low = voice(table.allocate(1, 1.0));
        let quiet = voice(table.allocate(2, 0.1));
        let loud = voice(table.allocate(2, 0.9));
        assert_eq!(
            table.allocate(2, 1.0),
            Allocation::Cutting {
                voice: Voice {
                    slot: 3,
                    generation: 1
                },
                cut: low
            }
        );
        assert!(matches!(table.allocate(2, 1.0), Allocation::Cutting { cut, .. } if cut == quiet));
        assert!(table.is_playing(loud));
        assert_eq!(table.playing(), 3);
    }

    #[test]
    fn among_equals_the_oldest_voice_is_cut() {
        let mut table = VoiceTable::new(4, 2);
        let oldest = voice(table.allocate(5, 1.0));
        voice(table.allocate(5, 1.0));
        assert!(matches!(table.allocate(5, 1.0), Allocation::Cutting { cut, .. } if cut == oldest));
    }

    #[test]
    fn a_voice_less_important_than_every_playing_one_is_refused() {
        let mut table = VoiceTable::new(4, 1);
        voice(table.allocate(5, 1.0));
        assert_eq!(table.allocate(4, 1.0), Allocation::Refused);
    }

    #[test]
    fn a_finished_voice_frees_its_slot_and_its_handle_names_nothing() {
        let shared = Shared::new(2, 48_000);
        let mut table = VoiceTable::new(2, 2);
        let first = voice(table.allocate(0, 1.0));
        shared.finish(first.slot(), first.generation());
        table.collect_finished(&shared);
        assert!(!table.is_alive(first));
        let second = voice(table.allocate(0, 1.0));
        assert_eq!(second.slot(), first.slot());
        assert!(!table.is_playing(first));
        assert!(table.is_playing(second));
    }

    #[test]
    fn a_voice_is_named_by_its_number_and_other_numbers_name_nothing() {
        let mut table = VoiceTable::new(4, 4);
        let voice = voice(table.allocate(0, 1.0));
        assert_eq!(Voice::from_number(voice.to_number()), Some(voice));
        for number in [-1.0, 0.5, NUMBER_LIMIT, f64::NAN] {
            assert_eq!(Voice::from_number(number), None, "{number}");
        }
        let elsewhere = Voice::from_number(f64::from(u16::MAX)).expect("a voice's number");
        assert!(!table.is_alive(elsewhere));
    }

    #[test]
    fn a_released_voice_is_alive_but_no_longer_counted() {
        let mut table = VoiceTable::new(2, 1);
        let stopped = voice(table.allocate(0, 1.0));
        table.release(stopped);
        assert!(table.is_alive(stopped));
        assert_eq!(table.playing(), 0);
        assert!(matches!(table.allocate(0, 1.0), Allocation::Voice(_)));
    }
}
