# 0030 — Smooth camera motion: no whole-pixel snapping

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
[ADR 0026](0026-sprite-renderer.md) made the camera move by whole pixels: the world's origin always showed on a
corner of a pixel, so that what stands still in the world kept the same pixels as the camera moved.

Testing the sprite demo, the founder saw the camera's slow drift step
([issue #49](https://github.com/PolyFacto/Fresnel/issues/49)). The demo's camera drifts at about 0.3 m/s; at 720p
that is 5 to 11 pixels per second on screen: the whole image jumped by one pixel about every 100 ms, while the
display refreshes 60 to 360 times a second. The sprites, which keep sub-pixel positions, slid smoothly over it,
which made the steps stand out. The slower the camera and the lower the resolution, the worse it gets: slow pans
are common in the games Fresnel targets.

The sprite demo switched between both behaviors (F1) at 30 FPS, 144 FPS and with VSync: smooth motion looked
right, with no visible difference on the pillars.

## Decision
- **The camera keeps sub-pixel positions**: the target shows exactly at the viewport's center, between pixels if
  need be. `Camera::view` no longer snaps; nothing replaces it.
- The trade-off is accepted: what stands still in the world is resampled at a different sub-pixel phase each
  frame. With linear filtering and pre-rendered 3D art, this is a slight, steady softening, not a shimmer.

## Consequences
- Camera motion is smooth at any speed, frame rate and resolution.
- A sprite the camera follows stays still on the screen: the jitter of up to a pixel between a following camera
  (whole pixels) and its sprite (fractions), a listed limit of the renderer, is gone.
- Thin, high-contrast details of still sprites may soften slightly while the camera moves. Mipmaps (M3) and the
  G-buffer's lighting (M4) change how textures are sampled: the demos are the check at each step.
- Pixel-art games are not served: they need still pixels. They would get the view snapped to whole pixels and the
  final image shifted by the remaining fraction (an extra target one pixel larger, resampled at composition),
  when a game asks for it.

## Rejected alternatives
- **Keeping whole-pixel snapping**: slow pans step visibly, which the founder reported.
- **Snapping, then shifting the final image by the remaining fraction**: smooth, and still sprites keep fixed
  relative pixels, at the cost of an extra target and a resampling of the whole image every frame. Only pixel art
  needs that.
- **Snapping only when the camera stands still or moves fast**: hides the steps at some speeds, not all, and
  adds a visible switch between the two.
- **A switch on the camera between both behaviors**: no game needs whole pixels without the image shift above;
  the switch would be unused code.
