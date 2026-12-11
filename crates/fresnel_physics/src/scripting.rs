//! The physics as scripts see it (ADR 0060): balls and trigger zones, and what happens to them.

use fresnel_ecs::World;
use fresnel_script::{
    ComponentDescription, EventType, ScriptComponent, ScriptEvent, ScriptEvents, ScriptValue,
    Simulation,
};

use crate::{Ball, BallEvent, BallEvents, Crossing, StaticWorld, TriggerEvents};

/// Name of the events' field holding their ball.
const BALL: &str = "ball";
/// Name of the trigger events' field holding their zone.
const TRIGGER: &str = "trigger";

const SHOT: EventType = EventType {
    name: "ball_shot",
    description: "A ball was shot: it starts moving in this tick.",
    fields: &[(BALL, "Entity")],
    is_targeted: true,
};
const CONTACT: EventType = EventType {
    name: "ball_contact",
    description: "A ball bounced off a surface of the static world, named by its material.",
    fields: &[
        (BALL, "Entity"),
        ("surface", "string"),
        ("impact_speed_m_per_s", "number"),
    ],
    is_targeted: true,
};
const REST: EventType = EventType {
    name: "ball_rest",
    description: "A ball came to rest.",
    fields: &[(BALL, "Entity")],
    is_targeted: true,
};
const ENTERED: EventType = EventType {
    name: "trigger_entered",
    description: "A ball's center entered a trigger zone, the event's target.",
    fields: &[(TRIGGER, "Entity"), (BALL, "Entity")],
    is_targeted: true,
};
const LEFT: EventType = EventType {
    name: "trigger_left",
    description: "A ball's center left a trigger zone, the event's target, or the ball was despawned in it.",
    fields: &[(TRIGGER, "Entity"), (BALL, "Entity")],
    is_targeted: true,
};

/// The events the physics reports to the simulation's scripts.
pub(crate) const EVENTS: [EventType; 5] = [SHOT, CONTACT, REST, ENTERED, LEFT];

/// `Ball[ball].velocity` and `.angular_velocity` (vectors) and `.is_at_rest` are read only; `Ball.shoot(ball, v)`,
/// `Ball.set_velocity(ball, v)` and `Ball.add_acceleration(ball, a)` move it. `world.spawn({ Position = p, Ball = {} })` places a new ball.
impl ScriptComponent for Ball {
    const NAME: &'static str = "Ball";

    fn describe(description: &mut ComponentDescription<Self>) {
        description
            .read_only("velocity", Ball::velocity)
            .read_only("angular_velocity", Ball::angular_velocity)
            .read_only("is_at_rest", Ball::is_at_rest)
            .read_only_in_world("ground", |ball, world| {
                let static_world = world.resource::<StaticWorld>()?;
                ball.ground()
                    .map(|surface| static_world.surface_name(surface).to_owned())
            })
            .method("shoot", Ball::shoot)
            .method("set_velocity", Ball::set_velocity)
            .method("add_acceleration", Ball::add_acceleration)
            .constructed_by(Ball::new);
    }
}

/// Reports the tick's ball and trigger events to the simulation's scripts, each targeting its ball or its zone.
pub(crate) fn report_events(world: &World, events: &mut ScriptEvents<Simulation>) {
    if let Some(balls) = world.resource::<BallEvents>() {
        for &(ball, event) in balls.current() {
            let reported = match event {
                BallEvent::Shot => ScriptEvent::new(SHOT.name),
                BallEvent::Contact {
                    surface,
                    impact_speed_m_per_s,
                } => {
                    let surface = world
                        .resource::<StaticWorld>()
                        .map_or_else(String::new, |static_world| {
                            static_world.surface_name(surface).to_owned()
                        });
                    ScriptEvent::new(CONTACT.name)
                        .with("surface", ScriptValue::String(surface))
                        .with(
                            "impact_speed_m_per_s",
                            ScriptValue::Number(f64::from(impact_speed_m_per_s)),
                        )
                }
                BallEvent::Rest => ScriptEvent::new(REST.name),
            };
            events.send(reported.target(ball).with(BALL, ScriptValue::Entity(ball)));
        }
    }
    if let Some(triggers) = world.resource::<TriggerEvents>() {
        for event in triggers.current() {
            let name = match event.crossing {
                Crossing::Entered => ENTERED.name,
                Crossing::Left => LEFT.name,
            };
            events.send(
                ScriptEvent::new(name)
                    .target(event.trigger)
                    .with(TRIGGER, ScriptValue::Entity(event.trigger))
                    .with(BALL, ScriptValue::Entity(event.ball)),
            );
        }
    }
}
