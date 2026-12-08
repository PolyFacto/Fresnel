# 0007 — In-house archetype ECS

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
Target games handle thousands of entities per frame. The studio wants to own this core part of the engine.

## Decision
**In-house** ECS with **archetype storage**: each component combination has its own table, each component is a
**contiguous column** in it. Generational entity IDs. Systems declare their access so they can be parallelized
automatically on the in-house job system.

## Consequences
- Very fast iteration (linear memory reads, CPU cache friendly).
- Adding or removing a component moves the entity to another table: cost to watch for frequent changes.
- A test and benchmark suite is mandatory from the first version.

## Rejected alternatives
- **`bevy_ecs`, `hecs`**: against the dependency policy (ADR 0003).
- **Sparse-set storage**: faster add/remove, slower multi-component iteration.
  May complement archetypes for specific components if the need arises.
