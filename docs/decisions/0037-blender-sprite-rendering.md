# 0037 — Blender sprite rendering: Cycles without edge blending, model conventions, PNG layers and a RON description as the contract

- **Status**: Accepted; edges inside the model smoothed by rendering twice as large
  ([ADR 0049](0049-supersampled-sprite-renders.md)), silhouettes still sharp
- **Date**: 2026-12-09

## Context
Sprites are 3D models pre-rendered with all their material layers ([ADR 0004](0004-pre-rendered-2-5d-sprites.md)),
at the game's camera angle and scale, read from its project settings ([ADR 0036](0036-project-settings.md)). The
founder models in Blender; the packer ([issue #59](https://github.com/PolyFacto/Fresnel/issues/59)) and the engine
read what the render produces. Other people, modders first ([ADR 0013](0013-modding-support.md)), may use other
tools. Blender's Python cannot read RON, and has no render pass for base color, roughness or metallic
([issue #58](https://github.com/PolyFacto/Fresnel/issues/58)).

## Decision
- **A `fresnel_tools render` command starts Blender in the background** (`--background --factory-startup`, no
  add-on or preference of the user's) on a Python script embedded in the tool. The tool reads the project settings
  and passes them as arguments; it then checks that every promised frame exists. A `test-model` command builds the
  test model the same way.
- **The contract is the output, not Blender**: PNG files per layer, direction and frame, and a RON description
  (`sprite.ron`), documented in `docs/asset-pipeline.md`. Any tool producing them works with the packer; the Blender
  script is the reference implementation.
- **Layers**: albedo (sRGB, coverage in alpha, 8 bits), normal (world space, 16 bits), depth (along the view, from
  the anchor's, 16 bits over a range given by the description), ORM (ambient occlusion, roughness, metallic: glTF's
  order, 8 bits), emission (sRGB, 8 bits, clamped to 1).
- **Cycles on the CPU**: it runs on any machine, GPU or not, and gives exact passes. Base color, roughness and
  metallic come from AOVs fed by each material's Principled BSDF.
- **No edge blending**: a Gaussian pixel filter of 0.01 pixel puts every sample at the pixel's center, so a pixel is
  wholly the model or wholly empty, with the normal, depth and material of one surface. Coverage is then
  thresholded at one half, and surface passes divided by it on the few pixels the model only partly covers.
  Edges are smoothed by the engine, after lighting.
- **Model conventions**: the model stands on the origin (its anchor), faces -Y (Blender's front view), has at most
  one armature, and each action of the file is one of its animations, over the action's frame range (its manual
  range if set). Animation names hold lowercase letters, digits, `_` and `-`. A model without armature or action
  is one static frame. Direction `d` of `N` faces the compass heading `d × 360° / N`, 0 facing +Y, like the camera's
  yaw; normals are in world space for that heading.
- **One square frame size per model**, twice the model's farthest reach from its anchor over every animation frame
  plus a pixel of margin, with the anchor at its center: every direction fits. The packer trims the empty borders.
- **Blender 4.5 LTS only**: other versions are refused with a message, rather than trusted to give the same images.

## Consequences
- One command renders a model into every layer, direction and frame, at the project's angle; changing the angle
  means running it again.
- Sharp silhouettes in the layers: the lighting never meets an edge pixel half made of empty space (a bright or
  dark fringe). Smooth edges depend on the engine's anti-aliasing (M4).
- Rendering is slow-ish on the CPU (about a minute for the test model, 8 directions, 40 frames), and AO needs 64
  samples per pixel.
- Emission above 1 is clamped: a sprite glowing brighter needs an intensity applied by the engine.
- The founder's models follow simple rules, checked by the script where it can (armatures, animation names).
- Supporting Blender 5 means testing the script on it (its compositor's Python API changed) and widening the
  accepted versions.
- Frames are rendered square around the anchor, with much empty space: the packer must trim it.

## Rejected alternatives
- **EEVEE**: faster, but needs a GPU, even in the background, and its passes are less exact.
- **Anti-aliased edges in every layer**: an edge pixel's normal and depth would be averages with empty space,
  meaningless for lighting.
- **Rendering larger and scaling down in the packer**: smooth albedo edges, at four times the render time and a more
  complex packer; possible later if sharp edges look wrong once the engine smooths them.
- **Cycles' diffuse color pass as albedo**: it is black on metal, since Cycles splits base color between diffuse and
  glossy.
- **The camera turning around the model**: normals would then be in the model's space, not the world's.
- **The script reading `project.ron` itself**: a second parser of the settings, in Python, to keep in step with the
  engine's.
- **JSON for the description**: `serde_json` is not on the allowlist, and RON is already the engine's text format.
