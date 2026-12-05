# Changelog

All the versions of Fresnel, newest first. Their format is defined in [`version.md`](.github/conventions/version.md), and each entry is written by a release pull request, following [`release.md`](.github/procedures/release.md).

## 0.3.0 - 2026-12-05

### Breaking changes

- scene: hold handles, sprites, animators and cameras in scenes (#80)
- engine: add the scenes to the app and the phase 3 demo (#79)
- debug: add debug drawing (#78)
- physics: add heights, gravity and jumps (#77)
- render: draw only the sprites in view (#75)
- scene: add scenes loaded from files, with groups (#72)

### Features

- physics: add collisions on the ground plane (#76)
- audio: add audio playback and mixing (#74)
- anim: add sprite animation, with regions of images (#73)
- spatial: add the spatial index and move the position into it (#70)

### Documentation

- engine: add PBR materials and post-processing volumes (#69)

## 0.2.0 - 2026-12-05

### Features

- engine: add the game loop, public API and phase 2 demo (#55)
- render: add the depth buffer and the transparency pass (#47)
- render: add the wgpu renderer, camera and sprites (#46)
- assets: add the hot reload of assets (#45)
- assets: add the fresnel_assets crate with PNG images (#44)
- input: add actions bound to keys, mouse and gamepads (#43)
- platform: add the SDL3 window and devices (#42)
- math: add serde support for the math types (#33)
- ecs: add binary and text serialisation of the world (#31)
- ecs: add snapshots of the world state (#29)
- ecs: add schedules that run systems in parallel (#26)
- ecs: add the fresnel_ecs crate with its storage (#25)
- jobs: add the fresnel_jobs crate (#24)
- math: add the fresnel_math crate (#23)
- log: add the fresnel_log crate (#22)
- profile: add the fresnel_profile crate (#21)

### Improvements

- render: compute the depth of each pixel from the orientation (#56)

### Fixes

- render: share one device between the GPU tests (#54)
- render: give each sprite its rank as its depth (#52)
- jobs: keep a job's captures unprotected once it is done (#28)

### Documentation

- render: decide the depth of each pixel of a sprite (#51)
- engine: add the engine overview and roadmap (#11)
- add the Rust code convention (#9)
- add a convention on parallelising work with subagents (#5)
- separate improvements from new features (#3)

### Build

- set up the cargo workspace and cross-platform ci (#10)

## 0.1.0 - 2026-12-04

### Build

- set up the project from PolyFacto/ProjectTemplate 0.2.0
