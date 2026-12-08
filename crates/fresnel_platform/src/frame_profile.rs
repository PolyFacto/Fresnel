//! The profile of the last frame, as a resource of the presentation.

use fresnel_core::profile::FrameProfile;
use fresnel_ecs::Resource;

/// What the profiler measured during the previous frame (zones of every thread, counters), a resource the
/// windowed runner refills after each frame, with the `profiling` feature: the presentation of a frame reads the
/// previous one's.
///
/// ```no_run
/// use fresnel_ecs::Res;
/// use fresnel_platform::LastFrameProfile;
///
/// fn report(profile: Res<LastFrameProfile>) {
///     let sprites = profile.profile().counter("render.sprites").unwrap_or(0);
///     // .. show it ..
/// }
/// ```
#[derive(Debug, Default)]
pub struct LastFrameProfile(FrameProfile);

impl Resource for LastFrameProfile {}

impl LastFrameProfile {
    /// The previous frame's measurements.
    #[must_use]
    pub fn profile(&self) -> &FrameProfile {
        &self.0
    }

    /// The profile to refill with the frame that just ended.
    pub(crate) fn profile_mut(&mut self) -> &mut FrameProfile {
        &mut self.0
    }
}
