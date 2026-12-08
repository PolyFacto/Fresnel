# Volume system

A **generic volume system**: one mechanism, reused by several features.

## Shapes

- Box, cylinder, sphere
- **Extruded polygon**: a shape drawn point by point on the ground, plus a height. The most natural shape in isometric
  (fitting a room, a crypt, a clearing).

## Blending

- Each volume has a **blend margin** (progressive transition) and a **priority**.
- A shapeless "global" volume provides defaults.
- **Reference point**: the player position, or the camera's ground focus point (configurable per game).

## Uses

| Use | Example parameters |
|---|---|
| Post-processing | Exposure, bloom, color grading, vignette, grain |
| Volumetric fog | Density, color, height |
| Audio | Reverb, filtering (muffled sounds), see [audio.md](audio.md) |
| Gameplay triggers | Enter/exit events: boss area, trap, dialogue, save point (exposed to Luau) |

## Editor

Volumes are drawn and edited directly in the isometric view (see [editor.md](../editor.md)):
face handles, polygon point editing, blend margin display.
