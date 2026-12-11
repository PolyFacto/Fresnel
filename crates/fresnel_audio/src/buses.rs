//! The game's side of the buses: their names, the game's balance and the player's volumes, which make each bus's
//! gain in the mixer.

use crate::bus_layout::{BusLayout, MAX_BUSES};
use crate::command::LayoutChange;
use crate::mixer_settings::{MixerProblem, MixerSettings};

/// What the player chose for a bus, in the options menu: kept by the bus's name when the settings reload.
#[derive(Clone, Debug)]
struct PlayerBus {
    name: String,
    volume: f32,
    is_muted: bool,
}

/// The buses of the mixer, as the game sees them.
pub(crate) struct Buses {
    settings: MixerSettings,
    layout: BusLayout,
    /// Only the buses whose volume or mute the player changed.
    player: Vec<PlayerBus>,
}

impl Buses {
    /// The buses of the default settings: `Master` alone.
    pub(crate) fn new() -> Self {
        Self {
            settings: MixerSettings::default(),
            layout: BusLayout::default(),
            player: Vec::new(),
        }
    }

    /// The settings in use.
    pub(crate) fn settings(&self) -> &MixerSettings {
        &self.settings
    }

    /// The index of the bus named `name`.
    pub(crate) fn index(&self, name: &str) -> Option<usize> {
        self.settings.bus_index(name)
    }

    /// The bus that goes to the speakers.
    pub(crate) fn root(&self) -> usize {
        self.layout.root()
    }

    /// The name of the bus that goes to the speakers.
    pub(crate) fn root_name(&self) -> &str {
        &self.settings.buses[self.root()].name
    }

    /// Replaces the settings with `settings`, for a reload: the change of the mixer's tree, each bus at its gain,
    /// the voices of a bus that is gone moved to the root.
    pub(crate) fn apply(&mut self, settings: &MixerSettings) -> Result<LayoutChange, MixerProblem> {
        let layout = settings.layout()?;
        let mut moves = [0; MAX_BUSES];
        for (old, bus) in self.settings.buses.iter().enumerate() {
            let new = settings.bus_index(&bus.name).unwrap_or(layout.root());
            moves[old] = new as u8;
        }
        self.settings = settings.clone();
        self.layout = layout;
        let mut gains = [0.0; MAX_BUSES];
        for (bus, gain) in gains.iter_mut().enumerate().take(layout.count()) {
            *gain = self.gain(bus);
        }
        Ok(LayoutChange {
            layout,
            gains,
            moves,
        })
    }

    /// The gain of the bus at `index`: the game's balance, times the player's volume, unless muted.
    pub(crate) fn gain(&self, index: usize) -> f32 {
        let bus = &self.settings.buses[index];
        match self.player(&bus.name) {
            Some(player) if player.is_muted => 0.0,
            Some(player) => bus.volume * player.volume,
            None => bus.volume,
        }
    }

    /// The player's volume of the bus named `name`, or `None` if there is no such bus.
    pub(crate) fn player_volume(&self, name: &str) -> Option<f32> {
        self.index(name)?;
        Some(self.player(name).map_or(1.0, |player| player.volume))
    }

    /// Whether the player muted the bus named `name`, or `None` if there is no such bus.
    pub(crate) fn is_muted(&self, name: &str) -> Option<bool> {
        self.index(name)?;
        Some(self.player(name).is_some_and(|player| player.is_muted))
    }

    /// Changes the player's choice for the bus named `name`: its index and its new gain, or `None` if there is
    /// no such bus.
    pub(crate) fn change_player(
        &mut self,
        name: &str,
        change: impl FnOnce(&mut f32, &mut bool),
    ) -> Option<(usize, f32)> {
        let index = self.index(name)?;
        let position = match self.player.iter().position(|player| player.name == name) {
            Some(position) => position,
            None => {
                self.player.push(PlayerBus {
                    name: name.to_owned(),
                    volume: 1.0,
                    is_muted: false,
                });
                self.player.len() - 1
            }
        };
        let player = &mut self.player[position];
        change(&mut player.volume, &mut player.is_muted);
        Some((index, self.gain(index)))
    }

    fn player(&self, name: &str) -> Option<&PlayerBus> {
        self.player.iter().find(|player| player.name == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixer_settings::BusSettings;

    fn settings(buses: &[(&str, Option<&str>, f32)]) -> MixerSettings {
        MixerSettings {
            voice_limit: 8,
            buses: buses
                .iter()
                .map(|&(name, parent, volume)| BusSettings {
                    name: name.to_owned(),
                    parent: parent.map(str::to_owned),
                    volume,
                })
                .collect(),
        }
    }

    #[test]
    fn a_bus_gain_is_the_game_balance_times_the_player_volume_unless_muted() {
        let mut buses = Buses::new();
        buses
            .apply(&settings(&[
                ("Master", None, 1.0),
                ("Music", Some("Master"), 0.5),
            ]))
            .expect("the settings are valid");
        assert_eq!(
            buses.change_player("Music", |volume, _| *volume = 0.5),
            Some((1, 0.25))
        );
        assert_eq!(
            buses.change_player("Music", |_, muted| *muted = true),
            Some((1, 0.0))
        );
        assert_eq!(buses.player_volume("Music"), Some(0.5));
        assert_eq!(
            buses.change_player("Voice", |volume, _| *volume = 0.5),
            None
        );
    }

    #[test]
    fn a_reload_keeps_the_player_volumes_and_moves_voices_by_bus_name() {
        let mut buses = Buses::new();
        buses
            .apply(&settings(&[
                ("Master", None, 1.0),
                ("Music", Some("Master"), 1.0),
                ("UI", Some("Master"), 1.0),
            ]))
            .expect("the settings are valid");
        buses.change_player("Music", |volume, _| *volume = 0.5);
        let change = buses
            .apply(&settings(&[
                ("Music", Some("Master"), 0.8),
                ("Master", None, 1.0),
            ]))
            .expect("the settings are valid");
        // Master moved from 0 to 1, Music from 1 to 0, UI is gone: its voices go to the root.
        assert_eq!(&change.moves[..3], [1, 0, 1]);
        assert_eq!(change.gains[0], 0.8 * 0.5);
    }
}
