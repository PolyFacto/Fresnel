//! The folders the content browser showed, to go back and forward through as a web browser does: opening a folder
//! after going back drops what lay forward.

use fresnel_assets::VirtualPath;

/// Which way through the folders visited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Back,
    Forward,
}

impl Step {
    pub(super) const ALL: [Self; 2] = [Self::Back, Self::Forward];

    /// The glyph of its button, from egui's emoji font: its default font has no arrows.
    pub(super) fn glyph(self) -> &'static str {
        match self {
            Self::Back => "⬅",
            Self::Forward => "➡",
        }
    }

    /// What its button does, with the keys and the mouse's button doing it too.
    pub(super) fn hint(self) -> &'static str {
        match self {
            Self::Back => "Back (Alt+Left, the mouse's back button)",
            Self::Forward => "Forward (Alt+Right, the mouse's forward button)",
        }
    }
}

/// The folders visited before the one shown, and those after it once gone back.
#[derive(Debug, Default)]
pub(super) struct Visits {
    /// The folders Back returns to, the latest last.
    back: Vec<VirtualPath>,
    /// The folders Forward goes to, the nearest last.
    forward: Vec<VirtualPath>,
}

impl Visits {
    /// Records leaving `left` for another folder: Back returns to it, nothing lies forward.
    pub(super) fn leave(&mut self, left: VirtualPath) {
        self.back.push(left);
        self.forward.clear();
    }

    /// The folder a `step` from `shown` leads to, if any; `shown` is then a step the other way.
    pub(super) fn step(&mut self, step: Step, shown: &VirtualPath) -> Option<VirtualPath> {
        let (from, to) = match step {
            Step::Back => (&mut self.back, &mut self.forward),
            Step::Forward => (&mut self.forward, &mut self.back),
        };
        let target = from.pop()?;
        to.push(shown.clone());
        Some(target)
    }

    /// Whether a `step` leads anywhere.
    pub(super) fn can_step(&self, step: Step) -> bool {
        match step {
            Step::Back => !self.back.is_empty(),
            Step::Forward => !self.forward.is_empty(),
        }
    }

    /// Forgets the folders `exists` rejects, and the visits that would lead nowhere new from `shown`: twice the
    /// same folder in a row, or the folder shown next to it.
    pub(super) fn tidy(&mut self, exists: impl Fn(&VirtualPath) -> bool, shown: &VirtualPath) {
        for folders in [&mut self.back, &mut self.forward] {
            folders.retain(|folder| exists(folder));
            folders.dedup();
            if folders.last() == Some(shown) {
                folders.pop();
            }
        }
    }

    /// Replaces each folder by what `follow` makes of it.
    pub(super) fn follow(&mut self, follow: impl Fn(&VirtualPath) -> VirtualPath) {
        for folders in [&mut self.back, &mut self.forward] {
            for folder in folders.iter_mut() {
                *folder = follow(folder);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(text: &str) -> VirtualPath {
        VirtualPath::new(text).expect("a valid test path")
    }

    #[test]
    fn back_and_forward_walk_the_folders_visited() {
        let mut visits = Visits::default();
        assert!(!visits.can_step(Step::Back));
        visits.leave(path("a"));
        visits.leave(path("b"));
        assert_eq!(visits.step(Step::Back, &path("c")), Some(path("b")));
        assert_eq!(visits.step(Step::Back, &path("b")), Some(path("a")));
        assert_eq!(visits.step(Step::Back, &path("a")), None);
        assert_eq!(visits.step(Step::Forward, &path("a")), Some(path("b")));
        assert_eq!(visits.step(Step::Forward, &path("b")), Some(path("c")));
        assert!(!visits.can_step(Step::Forward));
    }

    #[test]
    fn opening_a_folder_after_going_back_drops_what_lay_forward() {
        let mut visits = Visits::default();
        visits.leave(path("a"));
        visits.step(Step::Back, &path("b"));
        assert!(visits.can_step(Step::Forward));
        visits.leave(path("a"));
        assert!(!visits.can_step(Step::Forward));
        assert_eq!(visits.step(Step::Back, &path("c")), Some(path("a")));
    }

    #[test]
    fn folders_gone_are_skipped() {
        let mut visits = Visits::default();
        for folder in ["a", "gone", "a", "b", "gone"] {
            visits.leave(path(folder));
        }
        visits.tidy(|folder| *folder != path("gone"), &path("b"));
        assert_eq!(visits.step(Step::Back, &path("b")), Some(path("a")));
        assert!(
            !visits.can_step(Step::Back),
            "a twice in a row is one visit"
        );
    }

    #[test]
    fn visits_follow_moves() {
        let mut visits = Visits::default();
        visits.leave(path("sprites/cup"));
        visits.follow(|folder| {
            folder
                .moved(&path("sprites"), &path("art"))
                .unwrap_or_else(|| folder.clone())
        });
        assert_eq!(
            visits.step(Step::Back, &VirtualPath::ROOT),
            Some(path("art/cup"))
        );
    }
}
