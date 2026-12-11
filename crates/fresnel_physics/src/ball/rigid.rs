//! A rigid ball's velocities, and what a surface does to them at a contact: friction turning a skid into a roll,
//! rolling resistance slowing a roll, a bounce.
//!
//! The ball is a solid sphere: its moment of inertia is 2/5 of its mass times its radius squared. Impulses are
//! per unit of mass, changes of velocity in meters per second: the ball's mass never matters.

use fresnel_core::math::Vec3;

/// Moment of inertia of a solid sphere, as a share of its mass times its radius squared.
const INERTIA_SHARE: f32 = 2.0 / 5.0;
/// Share of the slip of its contact point that an impulse along the surface must cancel, against the slip, to
/// make a ball roll: 2/7. The impulse slows the ball by itself and turns it by 5/2 of itself over its radius,
/// which slows the contact point by 7/2 of the impulse in all.
const ROLL_SHARE: f32 = INERTIA_SHARE / (1.0 + INERTIA_SHARE);
/// Share of a force at its center that a rolling ball takes in speed: 5/7, the rest turning it.
const ROLLING_SHARE: f32 = 1.0 - ROLL_SHARE;

/// The ball's velocity and angular velocity.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Velocities {
    /// The velocity of its center, in meters per second.
    pub(crate) linear: Vec3,
    /// How it turns about its center, in radians per second, about the vector's axis (right-handed).
    pub(crate) angular: Vec3,
}

impl Velocities {
    /// Rubs the ball against a surface of unit normal `normal`, which it touches at its radius `radius_m`: an
    /// impulse along the surface, against the slip of the contact point, of at most `max_impulse` meters per
    /// second, slows the slip, which turns into a roll. Returns whether the ball rolls: the impulse cancelled the
    /// slip, or there was none.
    pub(crate) fn rub(&mut self, normal: Vec3, radius_m: f32, max_impulse: f32) -> bool {
        let arm = normal * -radius_m;
        let point = self.linear + self.angular.cross(arm);
        let slip = point - normal * point.dot(normal);
        let slip_speed = slip.length();
        if slip_speed == 0.0 {
            return true;
        }
        let needed = ROLL_SHARE * slip_speed;
        let rolls = needed <= max_impulse;
        let impulse = if rolls {
            slip * -ROLL_SHARE
        } else {
            slip * (-max_impulse / slip_speed)
        };
        self.linear += impulse;
        self.angular += arm.cross(impulse) / (INERTIA_SHARE * radius_m * radius_m);
        rolls
    }

    /// Slows a ball rolling on a surface of unit normal `normal`, at its radius `radius_m`, down to a stop, by
    /// `impulse` meters per second at most, against its motion along the surface: rolling resistance, a force at
    /// its center. A rolling ball takes 5/7 of it in speed, as it takes 5/7 of gravity down a slope: the rest
    /// goes to its turning, which slows with it, so that it keeps rolling.
    pub(crate) fn resist(&mut self, normal: Vec3, radius_m: f32, impulse: f32) {
        let along = self.linear - normal * self.linear.dot(normal);
        let speed = along.length();
        if speed == 0.0 {
            return;
        }
        let change = along * (-(ROLLING_SHARE * impulse).min(speed) / speed);
        self.linear += change;
        // Rolling, the contact point is still: the turning about the axis along the surface is the velocity
        // along it, turned by a quarter about the normal, over the radius.
        self.angular += normal.cross(change) / radius_m;
    }

    /// Bounces the ball off a surface of unit normal `normal`, which it moves into at `speed` meters per second,
    /// keeping `restitution` of that speed, away from it. Returns the impulse, in meters per second along the
    /// normal.
    pub(crate) fn bounce(&mut self, normal: Vec3, speed: f32, restitution: f32) -> f32 {
        let impulse = speed * (1.0 + restitution);
        self.linear += normal * impulse;
        impulse
    }

    /// Takes away the ball's velocity into a surface of unit normal `normal`: it moves along it.
    pub(crate) fn stop_into(&mut self, normal: Vec3) {
        let into = self.linear.dot(normal);
        if into < 0.0 {
            self.linear -= normal * into;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RADIUS_M: f32 = 0.02;
    const PRECISION: f32 = 1e-6;

    /// A ball moving at `linear`, without spin.
    fn moving(linear: Vec3) -> Velocities {
        Velocities {
            linear,
            angular: Vec3::ZERO,
        }
    }

    /// The velocity of the contact point of a ball on a surface of normal `normal`.
    fn contact_point(velocities: &Velocities, normal: Vec3) -> Vec3 {
        velocities.linear + velocities.angular.cross(normal * -RADIUS_M)
    }

    #[test]
    fn enough_friction_makes_a_skidding_ball_roll_at_five_sevenths_of_its_speed() {
        let mut ball = moving(Vec3::new(3.5, 0.0, 0.0));
        assert!(ball.rub(Vec3::Z, RADIUS_M, f32::MAX));
        assert!((ball.linear.x - 2.5).abs() < PRECISION, "{}", ball.linear);
        assert!(contact_point(&ball, Vec3::Z).length() < PRECISION);
    }

    #[test]
    fn little_friction_only_slows_the_skid() {
        let mut ball = moving(Vec3::new(3.5, 0.0, 0.0));
        assert!(!ball.rub(Vec3::Z, RADIUS_M, 0.1));
        assert!((ball.linear.x - 3.4).abs() < PRECISION);
        // The contact point slowed by 7/2 of the impulse.
        assert!((contact_point(&ball, Vec3::Z).x - (3.5 - 0.35)).abs() < PRECISION);
    }

    #[test]
    fn rolling_resistance_keeps_the_ball_rolling_until_it_stops() {
        let mut ball = moving(Vec3::new(0.0, 1.0, 0.0));
        assert!(ball.rub(Vec3::Z, RADIUS_M, f32::MAX));
        ball.resist(Vec3::Z, RADIUS_M, 0.7);
        assert!((ball.linear.y - (5.0 / 7.0 - 0.5)).abs() < PRECISION);
        assert!(contact_point(&ball, Vec3::Z).length() < PRECISION);
        ball.resist(Vec3::Z, RADIUS_M, 1.0);
        assert_eq!(ball.linear, Vec3::ZERO);
        // Turning at its rim no faster than the precision.
        assert!((ball.angular * RADIUS_M).length() < PRECISION);
    }

    #[test]
    fn a_bounce_keeps_the_restitution_of_the_speed_into_the_surface() {
        let mut ball = moving(Vec3::new(1.0, -2.0, 0.0));
        let impulse = ball.bounce(Vec3::Y, 2.0, 0.5);
        assert_eq!(impulse, 3.0);
        assert_eq!(ball.linear, Vec3::new(1.0, 1.0, 0.0));
        ball.linear = Vec3::new(1.0, -2.0, 0.0);
        ball.stop_into(Vec3::Y);
        assert_eq!(ball.linear, Vec3::new(1.0, 0.0, 0.0));
    }
}
