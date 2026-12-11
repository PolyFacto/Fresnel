//! The game's mixer, as data: its buses and how many voices play at once (ADR 0062).

use std::fmt;

use fresnel_assets::{Asset, OutOfRange, RonProblem, ValueRange, check_ranges, decode_ron};
use serde::{Deserialize, Deserializer};

use crate::bus_layout::{BusLayout, MAX_BUSES};

/// The most voices a game's mixer may play at once.
pub const MAX_VOICE_LIMIT: u32 = 128;
/// How many voices play at once until the game's settings are loaded.
const DEFAULT_VOICE_LIMIT: u32 = 32;
/// The only bus until the game's settings are loaded.
const DEFAULT_BUS: &str = "Master";

/// The mixer of a game, read from a RON file of its content, `audio/mixer.ron` by convention:
///
/// ```ron
/// Mixer(
///     voice_limit: 48,
///     buses: [
///         (name: "Master"),
///         (name: "Music", parent: "Master", volume: 0.8),
///         (name: "SFX", parent: "Master"),
///         (name: "Ambience", parent: "Master", volume: 0.6),
///         (name: "UI", parent: "Master"),
///     ],
/// )
/// ```
///
/// The buses form a tree: each sound plays on a bus, each bus but one flows into its `parent`, and the one
/// without a parent goes to the speakers. A bus's `volume` is the game's balance (1 when left out); the player's
/// own volume, from the options menu, multiplies it ([`Audio::set_bus_volume`](crate::Audio::set_bus_volume)).
///
/// When more sounds play than `voice_limit`, the least important ones are cut: see
/// [`PlaySettings::priority`](crate::PlaySettings::priority).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "Mixer", deny_unknown_fields)]
pub struct MixerSettings {
    /// How many voices play at once, from 1 to [`MAX_VOICE_LIMIT`].
    pub voice_limit: u32,
    /// The buses, at most 32, in any order.
    pub buses: Vec<BusSettings>,
}

/// One bus of a game's mixer.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BusSettings {
    /// The bus's name, which the game plays sounds on.
    pub name: String,
    /// The bus it flows into, written as its name; `None`, left out, for the bus that goes to the speakers.
    #[serde(default, deserialize_with = "bus_name")]
    pub parent: Option<String>,
    /// Its volume, as an amplitude: 1 leaves its sounds as they are, 0.5 lowers them by 6 dB.
    #[serde(default = "full_volume")]
    pub volume: f32,
}

fn full_volume() -> f32 {
    1.0
}

/// A parent written as its name alone: `parent: "Master"`, not `parent: Some("Master")`.
fn bus_name<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

impl Default for MixerSettings {
    /// One bus, `Master`, and 32 voices: the mixer until the game's settings are loaded.
    fn default() -> Self {
        Self {
            voice_limit: DEFAULT_VOICE_LIMIT,
            buses: vec![BusSettings {
                name: DEFAULT_BUS.to_owned(),
                parent: None,
                volume: full_volume(),
            }],
        }
    }
}

impl MixerSettings {
    /// The index of each bus's parent, by bus, the root's being its own; checks the tree on the way.
    fn parents(&self) -> Result<Vec<usize>, MixerProblem> {
        if self.buses.is_empty() {
            return Err(MixerProblem::NoBus);
        }
        if self.buses.len() > MAX_BUSES {
            return Err(MixerProblem::TooManyBuses(self.buses.len()));
        }
        for (index, bus) in self.buses.iter().enumerate() {
            if self.buses[..index]
                .iter()
                .any(|other| other.name == bus.name)
            {
                return Err(MixerProblem::DuplicateBus(bus.name.clone()));
            }
        }
        let index_of = |name: &str| self.buses.iter().position(|bus| bus.name == name);
        let mut root: Option<usize> = None;
        let mut parents = Vec::with_capacity(self.buses.len());
        for (index, bus) in self.buses.iter().enumerate() {
            match &bus.parent {
                None => {
                    if let Some(first) = root {
                        return Err(MixerProblem::SeveralRoots(
                            self.buses[first].name.clone(),
                            bus.name.clone(),
                        ));
                    }
                    root = Some(index);
                    parents.push(index);
                }
                Some(parent) => {
                    parents.push(index_of(parent).ok_or_else(|| MixerProblem::UnknownParent {
                        bus: bus.name.clone(),
                        parent: parent.clone(),
                    })?)
                }
            }
        }
        let root = root.ok_or(MixerProblem::NoRoot)?;
        for (index, bus) in self.buses.iter().enumerate() {
            // Each bus reaches the root within as many steps as there are buses, or it is in a loop.
            let mut current = index;
            for _ in 0..self.buses.len() {
                current = parents[current];
            }
            if current != root {
                return Err(MixerProblem::Loop(bus.name.clone()));
            }
        }
        Ok(parents)
    }

    /// Checks the settings: ranges, then the tree of the buses, which it gives for the mixer, the bus at each
    /// index being the bus at that index in [`buses`](Self::buses).
    pub(crate) fn layout(&self) -> Result<BusLayout, MixerProblem> {
        if !(1..=MAX_VOICE_LIMIT).contains(&self.voice_limit) {
            return Err(MixerProblem::VoiceLimit(self.voice_limit));
        }
        for bus in &self.buses {
            check_ranges(&[("volume", bus.volume, ValueRange::NotNegative)])
                .map_err(|problem| MixerProblem::OutOfRange(bus.name.clone(), problem))?;
        }
        Ok(BusLayout::from_parents(&self.parents()?))
    }

    /// The index of the bus named `name`.
    pub(crate) fn bus_index(&self, name: &str) -> Option<usize> {
        self.buses.iter().position(|bus| bus.name == name)
    }
}

/// The settings are read from their RON text, then checked: ranges, then the tree of the buses.
impl Asset for MixerSettings {
    type Error = MixerProblem;

    fn decode(bytes: &[u8]) -> Result<Self, MixerProblem> {
        let settings: Self = decode_ron(bytes).map_err(MixerProblem::Syntax)?;
        settings.layout()?;
        Ok(settings)
    }
}

/// Why the mixer's settings are not valid.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MixerProblem {
    /// The text is not RON, or misses a field, or names one the settings do not have.
    Syntax(RonProblem),
    /// The voice limit is 0 or more than [`MAX_VOICE_LIMIT`].
    VoiceLimit(u32),
    /// A value of the named bus lies out of its range.
    OutOfRange(String, OutOfRange),
    /// There is no bus.
    NoBus,
    /// There are more buses than 32.
    TooManyBuses(usize),
    /// Two buses have this name.
    DuplicateBus(String),
    /// Every bus has a parent: none goes to the speakers.
    NoRoot,
    /// These two buses have no parent: only one may go to the speakers.
    SeveralRoots(String, String),
    /// A bus's parent is not a bus.
    UnknownParent {
        /// The bus.
        bus: String,
        /// Its parent, which no bus is named.
        parent: String,
    },
    /// The bus's parents lead back to it, never to the speakers.
    Loop(String),
}

impl fmt::Display for MixerProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(problem) => write!(f, "{problem}"),
            Self::VoiceLimit(limit) => write!(
                f,
                "`voice_limit` is {limit}: it must be from 1 to {MAX_VOICE_LIMIT}"
            ),
            Self::OutOfRange(bus, problem) => write!(f, "bus `{bus}`: {problem}"),
            Self::NoBus => write!(f, "there is no bus"),
            Self::TooManyBuses(count) => {
                write!(f, "{count} buses: there may be {MAX_BUSES} at most")
            }
            Self::DuplicateBus(name) => write!(f, "two buses are named `{name}`"),
            Self::NoRoot => write!(f, "every bus has a parent: one must have none"),
            Self::SeveralRoots(first, second) => write!(
                f,
                "buses `{first}` and `{second}` have no parent: only one may have none"
            ),
            Self::UnknownParent { bus, parent } => {
                write!(f, "bus `{bus}` flows into `{parent}`, which is not a bus")
            }
            Self::Loop(bus) => write!(f, "the parents of bus `{bus}` lead back to it"),
        }
    }
}

impl std::error::Error for MixerProblem {}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(buses: &str) -> Result<MixerSettings, MixerProblem> {
        MixerSettings::decode(format!("Mixer(voice_limit: 16, buses: [{buses}])").as_bytes())
    }

    #[test]
    fn a_tree_of_buses_reads_with_default_volumes() {
        let settings = decode(r#"(name: "Master"), (name: "SFX", parent: "Master", volume: 0.5)"#)
            .expect("the settings are valid");
        assert_eq!(settings.buses[0].volume, 1.0);
        assert_eq!(settings.buses[1].volume, 0.5);
        assert_eq!(settings.bus_index("SFX"), Some(1));
    }

    #[test]
    fn the_tree_must_have_exactly_one_root() {
        assert_eq!(
            decode(r#"(name: "A", parent: "B"), (name: "B", parent: "A")"#),
            Err(MixerProblem::NoRoot)
        );
        assert_eq!(
            decode(r#"(name: "A"), (name: "B")"#),
            Err(MixerProblem::SeveralRoots("A".to_owned(), "B".to_owned()))
        );
    }

    #[test]
    fn a_loop_beside_the_root_is_refused() {
        assert_eq!(
            decode(r#"(name: "Master"), (name: "A", parent: "B"), (name: "B", parent: "A")"#),
            Err(MixerProblem::Loop("A".to_owned()))
        );
    }

    #[test]
    fn buses_are_named_once_and_flow_into_buses() {
        assert_eq!(
            decode(r#"(name: "Master"), (name: "Master", parent: "Master")"#),
            Err(MixerProblem::DuplicateBus("Master".to_owned()))
        );
        assert!(matches!(
            decode(r#"(name: "Master"), (name: "SFX", parent: "Sfx")"#),
            Err(MixerProblem::UnknownParent { .. })
        ));
    }

    #[test]
    fn the_voice_limit_and_volumes_lie_in_their_ranges() {
        let text = |limit: u32, volume: f32| {
            format!(r#"Mixer(voice_limit: {limit}, buses: [(name: "Master", volume: {volume})])"#)
        };
        assert_eq!(
            MixerSettings::decode(text(0, 1.0).as_bytes()),
            Err(MixerProblem::VoiceLimit(0))
        );
        assert!(matches!(
            MixerSettings::decode(text(8, -1.0).as_bytes()),
            Err(MixerProblem::OutOfRange(..))
        ));
    }

    #[test]
    fn the_default_mixer_is_one_master_bus() {
        let settings = MixerSettings::default();
        assert_eq!(settings.bus_index(DEFAULT_BUS), Some(0));
        let layout = settings.layout().expect("the default settings are valid");
        assert_eq!(layout.root(), 0);
    }
}
