# Render procedure

This document describes how the engine draws the world, through the `fresnel_render` crate (see [`overview.md`](../design/overview.md)). It covers starting the renderer on a window, how it follows the size of the window, placing the camera, drawing sprites on the grid or freely, drawing a region of an image, writing sprites and cameras in scenes, drawing each frame and only the sprites in view, drawing lines over the sprites, how the reference resolution is scaled to the screen, how the images are filtered and reloaded, the depth of the pixels of the sprites, their depth maps and the order they are drawn in, lighting the sprites with their normal maps, their ORM maps, the ambient light of the scene and its dynamic lights, how the frame is drawn in HDR and tonemapped to the screen, the post-processing effects around the tonemapping and the volumes that set them, drawing particles among the sprites, choosing the GPU, seeing the frames in Tracy, and how to test the crate.

## 1. Start the renderer

The game starts one renderer on its window (see [`platform.md`](platform.md)), on the main thread, with the settings of its art:

```rust
let projection = IsoProjection::new(Vec2::new(128.0, 64.0), 64.0);
let mut renderer = fresnel_render::Renderer::new(&window, RenderConfig::new(projection))?;
```

| Setting          | Use                                                                                           |
|------------------|-----------------------------------------------------------------------------------------------|
| `projection`     | The isometric projection of the art: the size of a tile and of one unit of height, in pixels  |
| `reference_size` | The screen size the art is made for (see section 6). `DEFAULT_REFERENCE_SIZE`, 1920×1080      |
| `clear_color`    | The colour of the pixels no sprite covers, in sRGB, as in an image. It is not lit: it is shown as it is, up to a brightest channel of 226, and compressed above, as the sprites are (see section 10). Black by default |
| `vsync`          | Whether each frame waits for the refresh of the screen, which avoids tearing. On by default   |
| `sprite_reach`   | How far the image of a sprite may reach from the ground under its position (see section 5). `DEFAULT_SPRITE_REACH`, 1080 reference pixels |
| `light_reach`    | How far a point light or a spot may reach from the ground under its position, in tiles (see section 9). `DEFAULT_LIGHT_REACH`, 16 tiles |
| `volume_reach`   | How far a local post-processing volume may apply from the ground under its position, in tiles (see section 10). `DEFAULT_VOLUME_REACH`, 64 tiles |

The renderer borrows the window: the window outlives it, and the renderer stays on the main thread with it. `Renderer::new` fails when the window has no native handle, as with the offscreen driver of the tests, when no GPU can draw into it, or when the GPU refuses to open a device. It logs the GPU it picked (see [`log.md`](log.md)).

## 2. Follow the size of the window

The renderer reads the size of the window, in pixels, at each frame, and follows it: the game does nothing on the `Resized` events. A window minimised to an empty drawable area draws nothing until it is restored.

## 3. Place the camera

The camera is a component: the game spawns one entity with a `Camera` and moves it, for example to follow the player. Its `position` is the world position shown at the centre of the screen:

```rust
let camera = world.spawn(Camera::new(WorldPos::new(4.0, 4.0, 0.0)));
world.get_mut::<Camera>(camera).unwrap().position = player_position;
```

Without a camera, only the background is drawn. With several, the renderer draws through one of them and logs a warning once.

## 4. Draw sprites

A sprite is a component: an image of `fresnel_assets` (see [`assets.md`](assets.md)), drawn at a world position through the isometric projection.

```rust
let tile = assets.load::<Image>("sprites/tile.png");
let hero = assets.load::<Image>("sprites/hero.png");
let floor = Placement::grid(3, 2, 0);
world.spawn((Position::new(floor.position()), Sprite::new(tile, floor).with_orientation(Orientation::Flat)));
let start = WorldPos::new(3.4, 2.7, 0.0);
world.spawn((Position::new(start), Sprite::new(hero, start).with_anchor(Vec2::new(0.5, 1.0))));
```

In a world that holds a `SpatialIndex`, as the worlds of `fresnel_engine` all do, the renderer finds the sprites through the index, which holds only the entities that have a `Position` (see [`spatial.md`](spatial.md)): a sprite is drawn only when its entity has one, the tiles of the floor included (see section 5).

| Field         | Use                                                                                                                                     |
|---------------|-----------------------------------------------------------------------------------------------------------------------------------------|
| `image`       | The `Handle<Image>` drawn                                                                                                               |
| `depth_map`   | `None`, by default; or `Some(Handle<DepthMap>)`, the depth map of the image, which adds its own depth to each pixel (see section 8)      |
| `normal_map`  | `None`, by default; or `Some(Handle<Image>)`, the normal map of the image, the direction each pixel faces (see section 9)               |
| `orm_map`     | `None`, by default; or `Some(Handle<Image>)`, the ORM map of the image, the material of each pixel (see section 9)                     |
| `region`      | The part of the image drawn: `None`, the whole image, by default; or `Some(Region)`, a rectangle of it, such as a frame of a sprite sheet |
| `placement`   | `Placement::Grid { x, y, z }`, the centre of the tile `(x, y)` at the height `z`, in whole tiles; or `Placement::Free(position)`, anywhere |
| `anchor`      | The point of the image, or of its region, placed on the position, as a fraction of its size: the centre `(0.5, 0.5)` by default, the feet `(0.5, 1.0)` |
| `scale`       | How many reference pixels one pixel of the image covers. `1.0` by default, for images made for the reference resolution                |
| `orientation` | `Orientation::Upright`, standing, such as a character or a wall, by default; or `Orientation::Flat`, lying on the ground, such as a floor (see section 8) |

`Sprite::new` takes a `Placement`, or a `WorldPos` for a free position. `with_depth_map`, `with_normal_map`, `with_orm_map`, `with_region`, `with_anchor`, `with_scale` and `with_orientation` change the depth map, the normal map, the ORM map, the region, the anchor, the scale and the orientation.

The anchor of an upright sprite is the point where it stands on the ground: the feet of a character, the foot of a wall. Its pixels below the anchor are behind the floor under it, so the anchor of a character is the lowest point of its image.

### A region of an image

A sprite draws a rectangle of its image instead of the whole image with `with_region`. `Region::new(x, y, width, height)` gives the top left pixel of the rectangle, from the top left corner of the image, and its size, in pixels:

```rust
let sheet = assets.load::<Image>("sprites/hero_walk.png");
// The third frame of a sheet of frames of 128×192 pixels, on its first row.
world.spawn(Sprite::new(sheet, position).with_region(Region::new(256, 0, 128, 192)));
```

The sprite is then the size of the region, times its scale, and its anchor is a fraction of the region. The frames of an animation are regions of one sprite sheet: `fresnel_anim` sets the region of the sprite to the frame shown (see [`anim.md`](anim.md)).

A region that holds no pixel, or does not lie inside the image, is not drawn, and the error is logged once per image. `Region::fits` says whether a region fits an image of a given size.

The camera and the sprites are the presentation, written once per frame: snapshots leave them out (see [`ecs.md`](ecs.md)). The simulation keeps its own position, the `Position`, which the game loop of `fresnel_engine` copies into the placement of the sprite each frame (see [`engine.md`](engine.md)).

### Sprites and cameras in scenes

A scene and a save hold the sprites under the name `sprite`, the cameras under the name `camera`, the ambient light under the name `ambient_light` (see section 9), and the post-processing volumes under the name `post_process_volume` (see section 10, and [`scene.md`](scene.md)). The image of a sprite is written as the path of its file, relative to the root folder of the assets (see [`assets.md`](assets.md)):

```ron
"sprite": (
    image: "images/hero_idle.png",
    region: Some((x: 0, y: 0, width: 96, height: 128)),
    anchor: (0.5, 0.9375),
),
"sprite": (
    image: "images/wall.png",
    depth_map: Some("images/wall_depth.png"),
    normal_map: Some("images/wall_normal.png"),
    orm_map: Some("images/wall_orm.png"),
    anchor: (0.5, 0.6667),
),
"camera": (position: (8.0, 8.0, 0.0)),
```

- Only the `image` of a sprite is needed: the fields left out take the values `Sprite::new` gives them, and the `placement` is the origin of the world, until the game loop copies the `Position` of the entity into it. A sprite of a scene is therefore placed by the `position` of its entity.
- A `placement` is written `Grid(x: 3, y: 2, z: 0)` or `Free((3.4, 2.7, 0.0))`, an `orientation` `Upright` or `Flat`, and a `depth_map`, a `normal_map` and an `orm_map` as the path of their file, in `Some(...)`.
- A save writes every field.

## 5. Draw each frame

Once per frame, after the events, the update of the assets and the frame schedule, the game draws the world:

```rust
platform.poll_events(&mut events);
assets.update();
frame.run(&mut world, &jobs);
renderer.render(&mut world, &assets, &lines);
```

The game loop of `fresnel_engine` makes these calls itself (see [`engine.md`](engine.md)), with the lines of the debug drawing (see [`debug.md`](debug.md)).

`render` reads the camera, the ambient light and the dynamic lights that reach the screen (see section 9), the sprites in view and the particles (see section 11), uploads to the GPU the images and the maps loaded since the last frame, draws, and shows the frame in the window. A sprite whose image is still loading, or failed to load, is not drawn. When the frame cannot be shown, because the window is hidden or its surface changed or was lost, the frame is skipped, and the next one draws again. An image reloaded meanwhile is still drawn in its new version once the frames are shown again.

### Only the sprites in view

A level holds many more sprites than the screen shows. Each frame, the renderer looks only at the sprites near the screen, and draws only those whose image covers part of it:

1. It asks the `SpatialIndex` of the world for the entities whose position lies under the screen, widened by `sprite_reach` reference pixels on each side, as an area of the ground plane (see [`spatial.md`](spatial.md)).
2. It reads the sprite of each entity found, and draws it if the rectangle of its image covers part of the screen.

The index finds an entity by the point of the ground under its position, while its image can reach far from it: a tall wall, whose foot is below the screen while its top is in view; a sprite high above the ground, drawn higher on the screen. The reach is how far an image may reach from that point, along the width or the height of the screen, counting its size around its anchor and its height. A sprite that reaches further than `sprite_reach` may vanish near the edges of the screen: the renderer logs a warning, once per image, when it draws one. The default reach, 1080 reference pixels, the height of the default reference resolution, draws a sprite as tall as the screen whose foot is out of it.

A shorter reach makes each frame look at fewer sprites: a game whose sprites all reach less far from their ground sets it to the size of its largest one. Without a `SpatialIndex` in the world, as in a tool that draws a world of its own, the renderer looks at every sprite of the world, with or without a `Position`, and still draws only those in view.

The index holds the positions of its last rebuild, at the start of the frame schedule (see [`spatial.md`](spatial.md)): a sprite whose entity is spawned during the frame schedule is drawn from the next frame on.

Measured on the software adapter of Windows, which prepares on the CPU like a GPU does, for a square level of flat tiles of 128×64 pixels on a 1920×1080 screen, which draws about 1,100 of them:

| Tiles     | Before, every sprite | Scan of every sprite | Index  | Index, reach of 256 pixels |
|-----------|----------------------|----------------------|--------|----------------------------|
| 10,000    | 980 µs               | 237 µs               | 366 µs | 145 µs                     |
| 100,000   | 11.4 ms              | 1.83 ms              | 379 µs | 149 µs                     |
| 1,000,000 | 142 ms               | 18.0 ms              | 410 µs | 160 µs                     |

"Before" is the preparation of the frame without the selection, which laid out, sorted and uploaded every sprite of the world. The scan is the selection without an index: it looks at every sprite, and draws only those in view. With the index, the cost follows what the screen shows, not the size of the level. The rebuild of the index is not counted: the engine makes it at the start of each frame anyway, for every system that queries it, and it costs one linear pass over the positions (see [`spatial.md`](spatial.md)). Each entity found costs more than one met by a scan, which reads the sprites in the order of the world: below about 17,000 sprites with the default reach, the scan would be faster.

### Lines over the sprites

The last argument of `render` is a list of `Line`s, drawn over the sprites, such as the shapes of the physics drawn by the debug tools (see [`debug.md`](debug.md)). An empty list, `&[]`, draws none:

```rust
let outline = Line::new(WorldPos::ZERO, WorldPos::new(4.0, 0.0, 0.0), [240, 200, 60, 255]);
renderer.render(&mut world, &assets, &[outline]);
```

A line goes from one world position, `from`, to another, `to`, projected by the isometric projection as the sprites are. Its `color` is in sRGB, as in an image, followed by its opacity, and is blended over what is behind it. The lines have no depth: they are drawn over every sprite, in their order, after the tonemapping (see section 10), so that they keep their own colours, even the brightest. Each one is 2 reference pixels wide, scaled to the screen as the sprites are, and never thinner than one pixel of the screen; it goes half its width past each of its ends, so that two lines that meet at a corner leave no notch in it. A line with an end that is not finite is not drawn, and without a camera no line is. A frame draws at most `MAX_LINES` lines, about a million: the lines after them are not drawn, and a warning is logged once.

## 6. Scale to the screen

The art is made for the reference resolution: on a screen of that size, one pixel of a sprite of scale `1.0` covers one pixel of the screen. On another screen, the reference resolution is scaled by the largest factor that fits it, and the remaining pixels show more of the world instead of black bars:

| Screen    | Factor | World shown, in reference pixels                           |
|-----------|--------|------------------------------------------------------------|
| 1920×1080 | 1      | 1920×1080                                                  |
| 3840×2160 | 2      | 1920×1080                                                  |
| 1280×720  | 0.667  | 1920×1080                                                  |
| 1280×800  | 0.667  | 1920×1200: more of the world vertically, on the Steam Deck |
| 2560×1080 | 1      | 2560×1080: more of the world horizontally                  |

The camera, and the top left corner of each sprite, are rounded to whole pixels of the screen, so that a sprite drawn at a factor of 1 is as sharp as its image.

## 7. Images

The images are filtered: they stay smooth at any factor. They are drawn without mipmaps, so an image is made for the reference resolution, at the size it is drawn, rather than much larger.

- **Edges.** Before an image is uploaded, each fully transparent pixel next to a visible one takes the mean colour of its visible neighbours, and stays transparent. The filtering mixes each pixel with its neighbours: without it, the colour of the transparent pixels, often black or white, would show as a fringe around the sprite.
- **Regions.** The filtering of a region never reads the pixels around it: the shader keeps it half a pixel inside the edges of the region, so that the frames next to it in a sprite sheet do not bleed into it, at any scale. The edges are prepared over the whole image, though: a fully transparent pixel on the edge of a frame can take the colour of the visible pixel of the frame next to it, and show it faintly when it is filtered with the visible pixels of its own frame. Frames whose visible pixels stay one pixel away from the edges of their cell avoid it.
- **Size.** An image wider or higher than the largest texture the GPU accepts, 16384 pixels on most of them, is not drawn, and the error is logged.
- **Hot reload.** When `fresnel_assets` reloads an image (see [`assets.md`](assets.md)), the next `render` uploads it again, and its sprites are drawn in the new version, at its new size. The depth maps, the normal maps and the ORM maps are reloaded the same way.

## 8. Draw order

Each pixel of a sprite has a depth: of two sprites on the same pixel, the one whose pixel has the greater depth is in front, whatever the order of the entities. The depth of a pixel follows the world position of its sprite and its orientation (see [`overview.md`](../design/overview.md)):

| Orientation | Depth of a pixel                                                                         | On the screen                     |
|-------------|------------------------------------------------------------------------------------------|-----------------------------------|
| `Flat`      | The one of the point under it on the horizontal plane of the sprite, at its height       | The lower, the closer             |
| `Upright`   | The one of the point at its height above the anchor, on a plane facing the camera        | The higher, the closer            |

A character standing on a floor is thus in front of the floor above its feet, wherever the centres of the tiles are. A floor raised in front of it, such as a step, still hides its feet. On the row of its anchor, an upright sprite has the depth of the floor under it, and stays in front. A wall running along `x` or `y` is diagonal on the screen, and its depth changes along its length, which the plane facing the camera ignores: without a depth map, the rule is exact only for wall pieces about one tile wide. Such a piece, or a crate, is anchored on the centre of its base, so that it sorts with what stands around it: anchored on its bottom corner, it would hide a character standing in front of its faces. The bottom of its front faces is then below its anchor, behind a flat sprite under it: a game draws nothing flat under it, no floor tile, nor the top of a crate it is stacked on, as the `scene_walk` demo does (see [`engine.md`](engine.md)).

### Depth maps

A sprite can have a depth map, which adds its own depth to each of its pixels, on top of the depth of the table above: a wall several tiles long, diagonal on the screen, then hides a character behind it, and is hidden by a character in front of it, along its whole length. A depth map is rendered from the 3D model with its image (see [`overview.md`](../design/overview.md)), and loaded as a `DepthMap` of `fresnel_assets` (see [`assets.md`](assets.md)):

```rust
let wall = assets.load::<Image>("sprites/wall.png");
let wall_depth = assets.load::<DepthMap>("sprites/wall_depth.png");
world.spawn((Position::new(position), Sprite::new(wall, position).with_depth_map(wall_depth)));
```

| Encoding  | Value                                                                                                                                     |
|-----------|-------------------------------------------------------------------------------------------------------------------------------------------|
| File      | A 16-bit grey PNG file, without alpha, of the size of the image. Any other file fails to load                                             |
| Sample    | The depth added to the pixel of the image at the same place, in tiles: `(sample - 32768) / 2048`                                          |
| Zero      | `32768`, `DEPTH_MAP_ZERO`: adds nothing. A depth map all of it draws its sprite as without one                                            |
| Precision | `1/2048` of a tile, `DEPTH_MAP_SAMPLES_PER_TILE` samples per tile, finer than the ties between sprites (see below)                        |
| Range     | From `-16` tiles, the sample `0`, to just under `+16` tiles, the sample `65535`. A sample above `32768` moves its pixel towards the camera |

The depth of a tile is the one of `IsoProjection::depth`, a distance along the direction of the camera: the depth map of a pixel holds the depth of the point of the model under it, minus the depth the sprite gives the pixel, from its position and its orientation. `depth_map_sample` gives the sample of a depth, rounded to the nearest one and clamped to the range, and `depth_map_tiles` the depth of a sample. The depth the sprite gives the pixel whose centre is `dy` reference pixels below its anchor is `IsoProjection::depth` of its world position plus `dy` times `Orientation::depth_slope`, for a sprite of scale `1.0`. With the projection of section 1, the depth map of a wall running along `x` or `y` adds about 0.87 tile per tile from its anchor: the range holds a wall about 36 tiles long, anchored on the centre of its base.

- **Pixels.** The depth of a pixel is the one of the texel of the depth map under it, without filtering: mixing the depths of two texels across the edge of a shape would give a depth that neither has. The depth does not depend on the `scale` of the sprite, which only changes how many pixels of the screen its image covers.
- **Regions.** A sprite that draws a region of its image takes the samples of the same region of its depth map: each frame of a sprite sheet has its own depths, and the depths of the frames next to it never reach it.
- **Both passes.** The opaque pixels write their depth, map included, into the depth buffer, and the semi-transparent pixels compare theirs with it. The transparency pass still sorts whole sprites, by the depth of their world position.
- **Not drawn.** A sprite is not drawn while its depth map is loading, if it failed to load, or if it is not the size of the image. `fresnel_assets` logs the loads that fail, and the renderer a depth map of another size, once per depth map. A sprite without a depth map is drawn as before.
- **Hot reload.** A depth map reloaded is uploaded again by the next `render`, as an image is (see section 7).
- **Animations.** An animation can have a depth sheet, the depth maps of its frames laid out as its sprite sheet: while it plays, the animator sets the depth map of the sprite to it, so that each frame shown has its own depths. An animation without one leaves the depth map of the game, which must then be the size of its sheet (see [`anim.md`](anim.md)).

The sprites are drawn in two passes:

| Pass         | Pixels drawn                                                                                                       | Order of the sprites                                        | Depth buffer                                       |
|--------------|--------------------------------------------------------------------------------------------------------------------|-------------------------------------------------------------|----------------------------------------------------|
| Opaque       | Those of alpha 255, after the filtering, into the buffers of the lighting (see section 9)                          | Grouped by image and maps                                   | Written: it puts the pixels in front of each other |
| Transparency | Those of an alpha between 0 and 255, such as the filtered edges of the sprites, and the particles (see section 11) | Back to front, by depth, the groups of particles among them | Read only: an opaque pixel in front hides them     |

A pixel of alpha 0 is drawn by neither. A semi-transparent pixel is blended over what is behind it: the opaque pixels, then the semi-transparent pixels of the sprites behind it. The transparency pass sorts whole sprites, by the depth of their world position: two semi-transparent pixels are blended in the order of their sprites, not of their own depths.

The depth buffer measures a distance from the camera. The depth of the world has no bounds: the shader brings it into the range of the buffer by a function that grows slower and slower away from the camera, so that no sprite is ever cut, and depths a hundred-thousandth of a tile apart stay apart around the camera, which the screen shows.

Each frame sorts its sprites from the back to the front: by the depth of their world position, then flat before upright, then by image, then by depth map, then by normal map, then by ORM map, then by entity. Two sprites can have pixels of exactly the same depth, which each pass would order its own way. The ties are broken by moving sprites towards the camera by a small fraction of a pixel (`TIE_DEPTH_TILES` in `batch.rs`, a thousandth of a tile):

- Two sprites of the same depth and orientation, such as two sprites at the same position, are moved once for each sprite of the same depth and orientation before them in the order of the frame. Both passes then put them in that order: of two sprites of equal depth, the one whose image was first loaded later is in front; of two sprites of equal depth and image, the order of their `Entity` handles decides.
- An upright sprite is moved once more, which keeps it in front of the floor on the row of its anchor.

Two flat sprites at the same height but at different positions, such as a mark painted on a floor, lie on the same plane without having the same depth: where their opaque pixels overlap, the order is not decided. A game avoids it by raising the mark slightly above the floor.

A sprite whose world position is not finite covers no part of the screen, and is not drawn (see section 5).

The sprites are drawn in batches: the consecutive sprites, in the order of the pass, that share an image, a depth map, a normal map and an ORM map are drawn by one draw call. The sprites of equal depth and orientation are grouped by image, then by their maps, so that they share batches. The sprites without a depth map share one of a single sample that adds nothing, those without a normal map one of a single texel per orientation, and those without an ORM map one of a single texel of the default values (see section 9).

## 9. Light the sprites

The sprites are materials, lit by the metallic-roughness PBR model, as glTF, Unreal and Unity do (see [`overview.md`](../design/overview.md)): each pixel has the colour of its image, a normal, the direction it faces, and the ambient occlusion, the roughness and the metallic of its material. They are lit by the ambient light of the scene and by its dynamic lights.

### Normal maps and ORM maps

A sprite can have a normal map and an ORM map, rendered from the 3D model with its image (see [`overview.md`](../design/overview.md)), and loaded as `Image`s of `fresnel_assets` (see [`assets.md`](assets.md)):

```rust
let barrel = assets.load::<Image>("sprites/barrel.png");
let normals = assets.load::<Image>("sprites/barrel_normal.png");
let material = assets.load::<Image>("sprites/barrel_orm.png");
world.spawn((
    Position::new(position),
    Sprite::new(barrel, position).with_normal_map(normals).with_orm_map(material),
));
```

| Map    | Red                                               | Green                                       | Blue                                       | Without one                                                  |
|--------|---------------------------------------------------|---------------------------------------------|--------------------------------------------|--------------------------------------------------------------|
| Normal | Towards the right of the screen, from -1 to 1     | Up the screen, from -1 to 1                 | Towards the camera, from -1 to 1           | A flat sprite faces up the world, an upright one the camera  |
| ORM    | Ambient occlusion: `0` unlit, `255` fully lit     | Roughness: `0` a mirror, `255` fully rough  | Metallic: `0` not metallic, `255` a metal  | `DEFAULT_ORM`, `(255, 255, 0)`: rough, not metallic, no occlusion |

- **Files.** Both are 8-bit PNG files of the size of the image of the sprite. Their values are linear, not sRGB: the GPU reads them as they are.
- **Normals.** The normals are in the space of the camera, as the normal maps of 2D games: each component, from -1 to 1, is stored from `0` to `255`, so that `(128, 128, 255)` faces the camera. `normal_map_texel` gives the texel of a direction. The camera looks down on the ground at the angle whose sine is the height of a tile divided by its width: up the world is `(0, 0.87, 0.5)` for tiles twice as wide as high, which a flat sprite without a normal map faces. An upright sprite without one faces the camera, as the plane of its depths (see section 8). The normal read is normalised. `world_to_camera` turns a direction of the world into the space of the camera: a tool that renders the normal map of a model turns the normals of its surface with it.
- **ORM.** The channels are those of glTF. The ambient occlusion darkens the ambient light only, and not the dynamic lights.
- **Filtering.** The maps are filtered as the image is. Their texels of alpha `0` take the mean of their visible neighbours, as the images do (see section 7): a map rendered with a transparent background keeps the values of its shape up to its edges. Their alpha is not used otherwise.
- **Regions.** A sprite that draws a region of its image takes the same region of its maps.
- **Not drawn.** A sprite is not drawn while one of its maps is loading, if it failed to load, or if it is not the size of the image, which is logged once per map.
- **Hot reload.** A map reloaded is uploaded again by the next `render`, as an image is (see section 7).
- **Animations.** The animator changes the image and the region of a sprite, not its maps (see [`anim.md`](anim.md)): an animated sprite keeps the maps of the game, which must be the size of each of its sheets.

The `light_room` demo generates its sprites this way, from simple primitives: their images, their normal maps, their depth maps and their ORM maps (see [`engine.md`](engine.md)).

### The ambient light

The ambient light is the light that comes from everywhere around the scene: the `AmbientLight` resource of the world. It is a hemisphere: a pixel facing up is lit by the `sky`, a pixel facing down by the `ground`, and a pixel in between by a mix of both, by the cosine of its normal with the direction up. An upright sprite facing the camera, seen from 30 degrees, gets three quarters of the sky and a quarter of the ground.

```rust
world.insert_resource(AmbientLight::new([190, 210, 255], [90, 75, 60], 0.6));
```

| Field       | Use                                                                                                    |
|-------------|--------------------------------------------------------------------------------------------------------|
| `sky`       | The colour of the light from above, in sRGB, as in an image. White by default                          |
| `ground`    | The colour of the light from below, in sRGB, as in an image. White by default                          |
| `intensity` | How bright the light is: it multiplies the linear values of both colours. `1.0` by default; `0.0` turns it off |

`AmbientLight::uniform(color, intensity)` gives the same colour from every direction. A world without an ambient light is lit by `AmbientLight::default()`, white and of intensity `1.0`, under which a sprite without maps looks close to its image (see below). Like the sprites, it is part of the presentation, which snapshots leave out. A scene holds it among its resources; the fields left out take their default values:

```ron
resources: {
    "ambient_light": (sky: (190, 210, 255), ground: (90, 75, 60), intensity: 0.6),
},
```

### Dynamic lights

A dynamic light is a component: the game spawns an entity with a `Position` and a `Light`, and moves it or changes it as it likes, such as a torch carried by a character, a lamp that flickers or a spell that lights up its surroundings. The game loop of `fresnel_engine` copies the `Position` of the entity into the `position` of the light each frame, between the last two ticks, as it does for the sprites (see [`engine.md`](engine.md)), and the light shines from that position, moved by its `offset`:

```rust
let torch = Light::point([255, 170, 90], 2.5, 6.0).with_offset(Vec3::new(0.0, 0.0, 1.5));
world.spawn((Player, Position::new(start), Sprite::new(hero, start), torch));
world.spawn((Position::new(lamp), Light::spot([200, 220, 255], 8.0, 10.0, Vec3::NEG_Z, 15.0, 30.0)));
world.spawn(Light::directional([255, 240, 220], 0.8, Vec3::new(1.0, 0.5, -1.0)));
```

| Kind                                                    | Shines                                                                                       |
|---------------------------------------------------------|----------------------------------------------------------------------------------------------|
| `Point { reach }`                                       | In every direction from its position, such as a torch, up to `reach` tiles                   |
| `Spot { reach, direction, inner_angle, outer_angle }`   | In a cone towards `direction`, fully up to `inner_angle` from its axis, fading to nothing at `outer_angle`, in degrees, up to `reach` tiles |
| `Directional { direction }`                             | Towards `direction`, everywhere, such as the sun or the moon: its position does not matter   |

| Field       | Use                                                                                                    |
|-------------|--------------------------------------------------------------------------------------------------------|
| `kind`      | How it shines, and how far. A point light of reach `8.0` by default                                    |
| `color`     | The colour of its light, in sRGB, as in an image. White by default                                     |
| `intensity` | How bright it is: it multiplies the linear values of its colour. `1.0` by default; `0.0`, a negative value or one that is not a number turns it off |
| `offset`    | How far from its position it shines from, in world units, such as the hand of a character. None by default |
| `shadows`   | Whether it casts shadows (see below). `true` by default                                                |
| `position`  | Where its entity is drawn: the engine copies the `Position` of the entity into it. The origin of the world by default |

They are the kinds of light of glTF, Unity, Unreal and Godot. The directions are in world space, need not be of length 1, and default to straight down. A point light and a spot fade with the square of the distance, as real lights do, then smoothly to nothing at their reach, as in Unreal and glTF: a white surface facing a light of intensity `1.0` one tile away looks white, a quarter as bright two tiles away, and no brighter than at a quarter of a tile however close it is. A directional light of intensity `1.0` makes a white surface facing it look white, everywhere. The ambient occlusion of the ORM maps does not darken the dynamic lights.

Like the sprites, the lights are part of the presentation, which snapshots leave out. A scene holds a light under the name `light`; the fields left out take their default values, and its position is the origin until the game loop copies the `Position` of its entity into it:

```ron
3: {
    "position": (4.0, 4.0, 0.0),
    "light": (kind: Point(reach: 6.0), color: (255, 170, 90), intensity: 2.5, offset: (0.0, 0.0, 1.5)),
},
4: {
    "position": (0.0, 0.0, 4.0),
    "light": (kind: Spot(reach: 10.0, direction: (1.0, 0.0, -1.0), inner_angle: 15.0, outer_angle: 30.0)),
},
5: {
    "position": (6.0, 2.0, 0.0),
    "light": (color: (255, 200, 150), intensity: 0.5, shadows: false),
},
```

Each frame, the renderer finds the point lights and the spots that reach the screen as it finds the sprites (see section 5): it asks the `SpatialIndex` for the entities under the screen, widened by `sprite_reach` reference pixels and then by `light_reach` tiles, so that a light whose position is out of the screen still lights its edge. A light is then lit only if the sphere of its reach covers part of the screen. A light that reaches further than `light_reach` from the ground under its position, its reach plus its offset along the ground, may go dark near the edges of the screen: the renderer logs a warning, once. Through the index, a point light or a spot is drawn only when its entity has a `Position`; without an index, every light of the world is looked at. The directional lights shine everywhere: to find them, the renderer goes through every light of the world each frame, a pass over the lights alone, which keeps the directional ones.

The screen is cut into tiles of 32×32 pixels. The renderer puts each point light and each spot into the list of every tile the sphere of its reach covers on the screen, on the CPU, and each pixel goes through the lights of its tile only, and through every directional light, in the lighting pass and in the transparency pass alike: the cost of a pixel follows the lights that reach it, not the number of lights on the screen. Each pixel is lit at its point in the world, found from its place on the screen and its depth, in the depth buffer for the opaque pixels.

### The PBR model

Each pixel sends towards the camera the light of the ambient light it reflects, and the light of each dynamic light:

- **Diffuse.** The colour of its image, times one minus its metallic, lit by the hemisphere in the direction of its normal: the light a Lambertian surface gets from it, exactly.
- **Reflection.** A surface that is not metallic reflects 4% of the light at normal incidence, a metal the colour of its image, more at grazing angles. The light reflected comes from the mirror direction of the camera: from the sky above the horizon and the ground below it, the horizon sharp for a mirror and widened by the roughness, up to the whole hemisphere for a fully rough surface. It is weighed by the analytic approximation of Karis of the split sum, without a texture. A metal, which has no diffuse light, is thus never black under the ambient light. On the smooth opaque pixels, the screen-space reflections replace this light by what is around them on the screen (see below).
- **Occlusion.** The ambient occlusion multiplies both.
- **Dynamic lights.** Each one lights a pixel from one direction, by the BRDF of glTF: the GGX distribution, the height-correlated visibility of Smith and the Fresnel of Schlick for the reflection, and Lambert for the diffuse light, both weighed by the metallic and the roughness, as for the ambient light. A pixel facing away from a light is not lit by it. The roughness is kept above 0.045, as in Filament: a mirror would reflect a light of one point into a single pixel, infinitely bright. The ambient occlusion does not darken them.

The model is written once, in `pbr.wgsl`, for the opaque and the semi-transparent pixels, and the dynamic lights in `lights.wgsl`. Under the default ambient light, a rough sprite reflects 1.6% of white, which the toe of the tonemapping removes again, with a little more (see section 10): the saturated and the bright colours are shown close to their image, the dark greys darker.

| Image             | Shown                 |
|-------------------|-----------------------|
| (220, 0, 0)       | (219, 5, 5)           |
| (240, 200, 60)    | (233, 193, 43)        |
| (255, 255, 255)   | (240, 240, 240)       |
| (200, 200, 200)   | (195, 195, 195)       |
| (128, 128, 128)   | (120, 120, 120)       |
| (50, 50, 50)      | (31, 31, 31)          |
| (0, 0, 0)         | (5, 5, 5)             |

### Opaque and semi-transparent pixels

The opaque pixels are lit deferred, as in Unreal and Unity: the opaque pass writes the colour, the normal and the ORM of each opaque pixel into the buffers of the lighting, with its depth into the depth buffer, and the lighting pass then lights each pixel of the screen once, into the HDR target, over the background where no opaque pixel is. However many sprites overlap on a pixel, it is lit once.

| Buffer | Format                                         | Bytes per pixel |
|--------|------------------------------------------------|-----------------|
| Colour | `Rgba8UnormSrgb`: the colour of the image      | 4               |
| Normal | `Rgb10a2Unorm`: 10 bits per component          | 4               |
| ORM    | `Rgba8Unorm`                                   | 4               |

They take 12 bytes per pixel of the screen: 24 MiB at 1920×1080, 12 MiB on the 1280×800 screen of the Steam Deck. With the depth buffer, which the lighting pass reads to find the point of the world of each pixel, they are what the dynamic lights, their shadows and the screen-space reflections read (see below).

The semi-transparent pixels, which the buffers cannot hold, are lit as they are drawn, by the same model and the same lights, in the same shadows, then blended over what is behind them: a semi-transparent pixel has the colour an opaque one of the same maps would have, weighed by its opacity. The particles are not lit (see section 11).

The pipelines of the sprites bind 5 groups of resources, the view, the ambient light and the lights, the image and its 3 maps: one more than the default limits of wgpu, which the renderer asks for. Every GPU of the targets binds 8 of them, through DirectX 12 and Vulkan.

Measured on an NVIDIA GeForce RTX 4070 Ti, through Vulkan, for the floor of about 1,100 tiles of 128×64 pixels of section 5, in GPU time:

| Screen    | Sprites, before | Opaque pass | Lighting pass | Sprites lit |
|-----------|-----------------|-------------|---------------|-------------|
| 1920×1080 | 114 µs          | 134 µs      | 27 µs         | 161 µs      |
| 1280×800  | 63 µs           | 71 µs       | 13 µs         | 84 µs       |
| 3840×2160 | 445 µs          | 485 µs      | 129 µs        | 614 µs      |

"Before" drew the opaque pixels straight into the HDR target. The opaque pass now writes 12 bytes per pixel instead of 8, and reads two maps more for each one. The lighting pass reads 12 bytes and writes 8 for each pixel of the screen: its cost follows the size of the screen, not what it shows. The preparation of the sprites, on the software adapter, for the levels of section 5:

| Tiles     | Scan, before | Scan    | Index, before | Index  | Index, reach of 256 pixels, before | Index, reach of 256 pixels |
|-----------|--------------|---------|---------------|--------|------------------------------------|----------------------------|
| 10,000    | 274 µs       | 313 µs  | 437 µs        | 455 µs | 172 µs                             | 188 µs                     |
| 100,000   | 2.10 ms      | 2.40 ms | 454 µs        | 522 µs | 173 µs                             | 196 µs                     |
| 1,000,000 | 20.1 ms      | 21.9 ms | 488 µs        | 503 µs | 179 µs                             | 195 µs                     |

The sprites are larger by their two maps, and so are the sprites of the frame sorted into batches, 72 bytes each instead of 64: the preparation costs about 10% more.

### What the dynamic lights cost

There is no limit on the number of lights: the buffers of the lights and of their tiles grow with them. The cost of a pixel follows the number of lights whose sphere covers its tile, and the cost of the preparation the number of tiles each light covers: a light of reach 4 tiles covers about 360 by 310 reference pixels of the screen, one of reach 12 about 1,090 by 940, most of a 1920×1080 screen. Measured on an NVIDIA GeForce RTX 4070 Ti, through Vulkan, for the floor of about 1,100 tiles of section 5, with point lights spread evenly over the screen one unit above the floor, without shadows, the lighting pass in GPU time:

| Lights | 1920×1080, reach 4 | 1920×1080, reach 12 | 3840×2160, reach 4 | 3840×2160, reach 12 |
|--------|--------------------|---------------------|--------------------|---------------------|
| 0      | 28 µs              | 28 µs               | 166 µs             | 162 µs              |
| 16     | 61 µs              | 197 µs              | 191 µs             | 426 µs              |
| 64     | 164 µs             | 708 µs              | 256 µs             | 1.42 ms             |
| 256    | 548 µs             | 2.77 ms             | 722 µs             | 5.47 ms             |
| 1,024  | 2.12 ms            | 11.1 ms             | 2.60 ms            | 21.7 ms             |
| 4,096  | 8.41 ms            | 44.8 ms             | 10.1 ms            | 87.8 ms             |

The preparation of the frame on the CPU, the sprites of the floor included, which cost the first row:

| Lights | 1920×1080, reach 4 | 1920×1080, reach 12 | 3840×2160, reach 4 | 3840×2160, reach 12 |
|--------|--------------------|---------------------|--------------------|---------------------|
| 0      | 386 µs             | 383 µs              | 392 µs             | 375 µs              |
| 16     | 629 µs             | 763 µs              | 650 µs             | 888 µs              |
| 64     | 715 µs             | 1.43 ms             | 734 µs             | 1.59 ms             |
| 256    | 1.10 ms            | 4.07 ms             | 1.32 ms            | 5.00 ms             |
| 1,024  | 2.22 ms            | 8.21 ms             | 2.61 ms            | 21.4 ms             |
| 4,096  | 6.96 ms            | 39.8 ms             | 8.47 ms            | 124 ms              |

The first point light or spot of the world costs the search of the index under the screen, widened by `light_reach`, about 200 µs here, for a floor of a tile per entity: each entity of that area is looked at. A world without one does not ask the index, and its preparation costs what it did before the lights: 411 µs through the index for the level of 10,000 tiles of section 5 and 176 µs with a reach of 256 pixels, against 455 µs and 188 µs before. Without any light, the lighting pass, which now reads the depth buffer too, costs 28 µs at 1920×1080, 14 µs at 1280×800 and 166 µs at 3840×2160, against 27, 13 and 129 µs before.

The shadows make the shader of the lighting pass larger, which costs a little even where no ray is cast: measured again in one session, before and after the shadows, with the same lights without shadows, up to 64 lights cost the same at 1920×1080, but 1,024 lights of reach 4 cost 2.51 ms against 2.12 ms, 4,096 of reach 12 50.8 ms against 47.5 ms, and the pass without any light 190 µs against 168 µs at 3840×2160.

A scene of a few dozen torches of a few tiles in view thus costs a few tenths of a millisecond, on the GPU and on the CPU alike. Hundreds of lights in view, or lights that each cover most of the screen, cost milliseconds: a game keeps the reach of its lights to what they light, and lights a large area with a directional light, which costs one evaluation per pixel and nothing to sort.

### Shadows

The dynamic lights cast shadows, computed in screen space (see [`overview.md`](../design/overview.md)): from each pixel a light reaches, a ray steps towards the light through the depth buffer, and where the ray passes behind a surface of the depth buffer, something closer to the light hides the pixel from it. There is nothing to set up: every light casts shadows by default. A light set not to, by `with_shadows(false)` or by `shadows: false` in a scene, lights what it reaches whatever stands in the way, such as a faint light that only warms a corner, and costs less:

```rust
let warmth = Light::point([255, 200, 150], 0.5, 6.0).with_shadows(false);
```

- **What casts shadows.** The opaque pixels of the sprites, at the depths of the depth buffer, which the depth maps give each pixel (see section 8): a sprite with a depth map casts the shadow of its shape, a sprite without one the shadow of its plane, upright or flat. The semi-transparent pixels and the particles cast none: the depth buffer does not hold them.
- **What receives them.** The opaque pixels, in the lighting pass, and the semi-transparent pixels of the sprites, in the transparency pass, which reads the depth buffer too. The particles, which are not lit, receive none. Only the dynamic lights are shadowed: the ambient light is darkened by the ambient occlusion of the ORM maps instead.
- **Rays.** A ray goes 4 tiles towards the light at most, and stops half a tile before a point light or a spot nearer than that: the lamp that holds a light does not shadow everything around it. It takes 24 steps, closer together near the pixel, where the shadows of what touches it are sharp, its start moved by part of a step from one pixel to the next, so that the steps do not show as bands. It starts 0.05 tile away from the pixel along its normal, and a surface hides it only once it is 0.02 tile behind it, so that a surface lit at a grazing angle does not shadow itself.
- **Thickness.** The depth buffer holds the front of each surface only: a surface is taken to be a tile thick. A ray that passes further behind it goes behind the object, which does not hide the light, and the shadow fades out over the last half tile of that thickness.
- **Softening.** The further along the ray a surface is met, the further behind it the ray must go to be hidden fully: 0.2 tile more per tile along the ray. The shadows are sharp where an object touches what they fall on, and soften as they lie further from it, as a penumbra. They fade out over the last quarter of the length of the ray, instead of stopping at a hard edge. No pass blurs them.
- **No ray.** A pixel casts no ray towards a light it faces away from, outside the cone of a spot, or beyond the reach of a light: it gets no light from it anyway.

Only what is on the screen casts shadows, the limit of screen space: a sprite out of the screen, or hidden behind another, casts none. The shadow of a wall above the top of the screen is missing from the floor below it, and appears as the wall comes into view; a ray that leaves the screen meets nothing. The shadows are 4 tiles long at most from what casts them: a low sun casts shorter shadows than it would, faded at their end. An object thinner than a tile can shadow what lies just behind it as if it were a tile thick, and one thicker lets the light through behind its first tile.

Measured on an NVIDIA GeForce RTX 4070 Ti, through Vulkan, for the floor of about 1,100 tiles of section 5, with pillars standing on it every 3 tiles, lit by the sun or by point lights of reach 4 spread evenly over the screen one unit above the floor, the lighting pass in GPU time:

| Lights            | 1920×1080, without | 1920×1080, with | 1280×800, without | 1280×800, with | 3840×2160, without | 3840×2160, with |
|-------------------|--------------------|-----------------|-------------------|----------------|--------------------|-----------------|
| The sun           | 38 µs              | 199 µs          | 20 µs             | 106 µs         | 206 µs             | 823 µs          |
| 16 point lights   | 59 µs              | 353 µs          | 35 µs             | 209 µs         | 216 µs             | 621 µs          |
| 64 point lights   | 156 µs             | 1.27 ms         | 94 µs             | 756 µs         | 286 µs             | 1.54 ms         |
| 256 point lights  | 551 µs             | 5.25 ms         | 328 µs            | 3.03 ms        | 735 µs             | 5.76 ms         |

Each pixel a light reaches costs the steps of its ray: up to 24 reads of the depth buffer, fewer when the ray stops at a surface that hides the light fully, or leaves the screen. The sun, which reaches every pixel, costs about 0.16 ms at 1920×1080 and 0.09 ms at 1280×800; a point light costs in proportion to the pixels it reaches. A scene lit by the sun and a dozen torches with shadows thus costs about half a millisecond at 1920×1080: a game turns the shadows off for the lights that do not need them, such as the many small lights of a city at night, rather than reducing their number.

### Screen-space reflections

The smooth opaque pixels reflect what is around them on the screen, with screen-space reflections, as in Unreal and Unity (see [`overview.md`](../design/overview.md)): from each pixel, a ray reflected by its normal steps through the depth buffer, and the pixel reflects the lit image where the ray meets a surface. There is nothing to set up: an ORM map of a low roughness makes a polished floor, a metal plate or a wet street reflect the sprites and the lights around it.

- **What is reflected.** The opaque pixels of the frame, lit by the ambient light and the dynamic lights. The reflection replaces the light of the ambient light from the mirror direction, weighed by the PBR model as it is (see above): a metal reflects it tinted by the colour of its image, a polished surface that is not metallic 4% of it, more at grazing angles. The ambient occlusion darkens it, as it darkens the ambient light it replaces.
- **Roughness.** Up to a roughness of 0.4, 102 in the green of the ORM map, a pixel reflects what its ray meets, blurred by its roughness: the reflection is read from the mip levels of the lit image, from a wider one the rougher the pixel and the longer the ray. From 0.4 to 0.6, 153, the reflection fades into the reflection of the ambient light. A rougher pixel casts no ray.
- **Rays.** A ray goes up to 8 tiles, in 32 steps, its start moved by part of a step from one pixel to the next, so that the steps do not show as bands, and the step where it meets a surface is halved 6 times. A surface of the depth buffer is taken to be half a tile thick: a ray that passes further behind it goes on, behind the object.
- **Depth maps.** The rays meet the depths of the depth buffer, which the depth maps give to each pixel (see section 8): a wall with a depth map is reflected along its whole length, where its pixels are.
- **Facing.** A ray reflects only a surface that faces it, by the normal of the pixel it meets: a surface it meets from behind, which the screen does not show, is not reflected, and one it meets within 6 degrees of its plane fades to the ambient light. A smooth sprite without a depth map is a plane, which its normal map turns away from: its rays go behind its own depths at once, and would otherwise reflect the sprite itself.
- **Fallback.** Where the ray leaves the screen, nears the end of its length, or meets nothing, the pixel falls back on the reflection of the ambient light, smoothly, without a visible edge: the reflection fades out over the last tenth of the smaller side of the screen along its edges, and over the last quarter of the length of the ray. A pixel whose mirror direction turns towards the camera fades back to it too, fully from 30 degrees towards the camera: its ray would meet the backs of the surfaces, which the screen does not show.

Only what is on the screen is reflected: a sprite out of the screen, or hidden behind another, is not, and the reflection of a sprite fades out as the sprite leaves the screen. The backs of the sprites are never reflected: a mirror that faces the camera, such as an upright sprite without a normal map, reflects the ambient light alone. The rays read the lit image of the current frame, so that what moves is reflected where it is, without the motion vectors that the image of the frame before would need: the semi-transparent pixels and the particles, drawn after it, are not reflected, nor the reflections themselves. Planar reflections, for water or mirrors, are not part of the design (see [`overview.md`](../design/overview.md)).

A frame whose opaque sprites have no ORM map has no smooth pixel, and its reflections cost nothing: the lighting pass draws straight into the HDR target. Otherwise, the lighting pass draws into the lit image, a texture of the HDR format with its mip levels down to one texel, created the first time a frame needs it: 21 MiB at 1920×1080, 10 MiB on the 1280×800 screen of the Steam Deck. Its mip levels are made, then the reflection pass draws each pixel into the HDR target. Measured on an NVIDIA GeForce RTX 4070 Ti, through Vulkan, for the floor of about 1,100 tiles of section 5, each tile with the same ORM map, and with pillars standing on it every 3 tiles, the mip levels and the reflection pass in GPU time:

| Floor                                  | 1920×1080 | 1280×800 | 3840×2160 |
|----------------------------------------|-----------|----------|-----------|
| No ORM map                             | Nothing   | Nothing  | Nothing   |
| Rough                                  | 45 µs     | 31 µs    | 224 µs    |
| Satin metal, of roughness 0.35         | 279 µs    | 148 µs   | 1.37 ms   |
| Satin metal, with pillars              | 226 µs    | 122 µs   | 965 µs    |
| Polished metal                         | 291 µs    | 157 µs   | 1.38 ms   |
| Polished metal, with pillars           | 227 µs    | 122 µs   | 963 µs    |

A rough pixel costs a few texture reads, and its share of the mip levels. A smooth pixel costs the steps of its ray: one that meets nothing takes all of them, one that meets a pillar stops there. The lighting pass costs what it did. A screen covered with polished metal thus costs about 0.3 ms at 1920×1080, 0.16 ms on the Steam Deck, and 1.4 ms at 3840×2160; a scene where only some surfaces are smooth costs a part of it.

## 10. HDR, tonemapping and post-processing

The lighting pass, the reflections and the transparency pass draw into an HDR target, as large as the screen, then the tonemapping brings it back to the range of the screen, with the post-processing effects around it (see below), and the lines are drawn over the result:

| Step         | Draws into                    | What                                                                                      |
|--------------|-------------------------------|-------------------------------------------------------------------------------------------|
| Opaque       | The buffers of the lighting   | The opaque pixels of the sprites (see sections 8 and 9)                                   |
| Lighting     | The HDR target, or the lit image | The background, then the opaque pixels lit, into the lit image when the frame has smooth pixels (see section 9) |
| Reflections  | The HDR target                | The mip levels of the lit image, then each of its pixels, the smooth ones reflecting what their rays meet, when the frame has smooth pixels (see section 9) |
| Transparency | The HDR target                | The semi-transparent pixels of the sprites, lit, and the particles among them (see section 11) |
| Bloom        | The textures of the bloom     | The light of the brightest pixels, blurred, when the bloom is turned on (see below)       |
| Tonemapping  | The screen                    | Each pixel of the HDR target, brought back to the range of the screen, with the effects turned on |
| Lines        | The screen                    | The lines, in their own colours (see section 5)                                           |

The HDR target holds linear colours in half floats (`Rgba16Float`), which every GPU draws, blends and samples: the values above `1.0` that the lights add up to are kept, until the tonemapping. A sprite goes beyond `1.0` under an ambient light brighter than white, and a particle when its colour does: its colour multiplies its image, and can go above `1.0` (see section 11).

The tonemapping is the [Khronos PBR Neutral](https://github.com/KhronosGroup/ToneMapping/tree/main/PBR_Neutral) tonemapper, made to show the colours of the textures as they are, as Blender, three.js and Filament do:

- **Toe.** It removes `0.04` from every channel of a colour whose darkest channel is at least `0.08`, in linear values, and less from a darker one, down to nothing for black: the 4% of reflection that the PBR lighting adds to every surface that is not metallic (see section 9). A colour that has a channel at `0`, such as a pure red, keeps its other channels.
- **Kept.** A colour whose brightest channel is then at most `0.76`, 226 in sRGB, is shown as it is.
- **Compressed.** A brighter colour is compressed towards `1.0`, which it never reaches, keeping its hue, and fades slightly towards white as it grows brighter. A grey of linear value `2.0` is shown at 250.
- **Beyond the half floats.** A pixel brighter than the largest half float, `65504`, is infinite in the HDR target, as many additive particles or an infinite light make it. The tonemapping brings it back to `65504` after the exposure and the bloom, before the colour grading, so that it is shown as the brightest colour the curve gives, as that value is, instead of black: infinite, the grading and the compression would compute values that are not numbers. At that brightness, the compression has faded every colour to white, a red one included.

How the colours of the images are shown under the default ambient light is given in section 9. The background, which is not lit, has the toe added back to its colour before it is drawn, so that a `clear_color` whose brightest channel is at most 226 is shown as it is. The particles, which are not lit either, go through the toe as the sprites do.

Measured on an NVIDIA GeForce RTX 4070 Ti, through Vulkan, for the floor of about 1,100 tiles of 128×64 pixels of section 5, in GPU time:

| Screen    | Sprites, before | Sprites, in HDR | Tonemapping | Frame, before | Frame, in HDR |
|-----------|-----------------|-----------------|-------------|---------------|---------------|
| 1920×1080 | 114 µs          | 113 µs          | 13 µs       | 114 µs        | 126 µs        |
| 1280×800  | 63 µs           | 61 µs           | 8 µs        | 63 µs         | 70 µs         |
| 3840×2160 | 406 µs          | 441 µs          | 54 µs       | 406 µs        | 496 µs        |

"Before" drew the sprites straight into the 8-bit sRGB target of the screen, before the lighting, which section 9 measures. The tonemapping reads 8 bytes and writes 4 for each pixel of the screen: its cost follows the size of the screen, not what it shows. The HDR target takes 8 bytes per pixel of the screen: 16 MiB at 1920×1080, 8 MiB on the 1280×800 screen of the Steam Deck.

### Post-processing effects

The post-processing effects run on the HDR image, after the lighting and the transparency pass, as in Unity and Unreal: the exposure, the bloom, the colour grading and the vignette. Their settings, a `PostProcess`, come from the post-processing volumes of the world, blended each frame at the camera (see [Post-processing volumes](#post-processing-volumes)); a world without volumes, or whose effects are all left at their defaults, is drawn without post-processing. A global volume sets them everywhere:

```rust
world.spawn(PostProcessVolume::global(PostProcess {
    exposure: Exposure { ev: 0.5 },
    bloom: Bloom { intensity: 0.8, ..Bloom::default() },
    color_grading: ColorGrading { temperature: 0.3, contrast: 0.15, ..ColorGrading::default() },
    vignette: Vignette { intensity: 0.35, ..Vignette::default() },
}));
```

The effects run in this order:

| Order | Effect         | Where                                                                    | What                                                                 |
|-------|----------------|--------------------------------------------------------------------------|----------------------------------------------------------------------|
| 1     | Exposure       | The tonemapping pass, and the first step of the bloom                    | Multiplies the HDR image: each stop doubles it                       |
| 2     | Bloom          | Its own passes, then added by the tonemapping pass                       | Adds the light of the brightest pixels, blurred around them          |
| 3     | Colour grading | The tonemapping pass, in HDR                                             | Changes the colours: white balance, filter, contrast, saturation, gain, lift and gamma |
| 4     | Tonemapping    | The tonemapping pass                                                     | Brings the image back to the range of the screen (see above)         |
| 5     | Vignette       | The tonemapping pass, after the tonemapping                              | Fades the edges of the screen towards its colour                     |

The exposure comes first, so that the bloom and the grading see the image as bright as it is shown: a brighter exposure makes more pixels bloom. The colour grading is made in HDR, before the tonemapping, as Unity and Unreal do, so that the colours it brightens are compressed after it, keeping their hue, instead of being clipped. The vignette comes last, on the colours of the screen, so that it darkens the edges by the same amount whatever their brightness.

**Turned off.** Each effect is turned off by its default settings, which change nothing: an `ev` of `0.0`, a bloom of `intensity` `0.0`, a `ColorGrading` equal to its default, a vignette of `intensity` `0.0`. The bloom turned off draws nothing, and creates no texture until it is first turned on. The three others are skipped by a branch of the tonemapping on their flag, the same for every pixel: with every effect turned off, the frame is drawn exactly as without post-processing, and the tonemapping costs what it cost before them (see the measures below). An effect whose settings go towards their default, as the volumes blend them, fades out, then turns off.

#### Exposure

| Field | Use                                                                                         |
|-------|---------------------------------------------------------------------------------------------|
| `ev`  | The change of brightness, in stops: `1.0` shows the image twice as bright, `-1.0` half as bright. `0.0` by default: off |

The exposure is set by the volumes: it does not adapt to the brightness of the image by itself, as the eye adaptation of Unreal does.

#### Bloom

The bloom spreads the light of the brightest pixels around them, as a camera or an eye sees a bright light: a spark, a lamp, a sprite lit far above white.

| Field        | Use                                                                                                                       |
|--------------|---------------------------------------------------------------------------------------------------------------------------|
| `intensity`  | How much of the light that blooms is added to the image: `1.0` adds all of it. `0.0` by default: off                     |
| `threshold`  | The brightness from which a pixel blooms: its brightest channel, in linear values, after the exposure. `1.0` by default: the pixels brighter than white; `0.0` makes every pixel bloom |
| `soft_knee`  | How gradually the pixels start to bloom below the threshold, from `0.0`, a hard cut, to `1.0`, from black. `0.5` by default |
| `scatter`    | How far the light spreads, from `0.0`, a few pixels, to `1.0`, mostly a large part of the screen. `0.7` by default       |
| `color`      | The colour the light that blooms is multiplied by, in sRGB, as in an image. White by default                              |

It is the method of Call of Duty: Advanced Warfare (Jimenez, 2014), which Unity and Unreal use too:

- **Down.** The first step keeps, of each pixel of the HDR image, the part of its light above the threshold, and a part of what is just below it in the soft knee, keeping its hue, into a texture half the size of the screen. Its samples are weighed by the Karis average, so that a lone very bright pixel, such as a spark, does not flicker as it moves, and kept below the largest half float, so that a pixel made infinite by the exposure, or by many additive particles, blooms as a very bright one instead of spreading infinities over the screen. Each next step filters the texture before it into one half its size, with 13 samples, down to 4 to 8 pixels along its larger side, as in Unity: 8 textures for a 1920×1080 screen, 9 for 3840×2160, so that the light spreads over the same part of the screen whatever its size.
- **Up.** Each texture, from the smallest, is filtered by a 3×3 tent and mixed into the one above it by the `scatter`: the first texture ends up holding the light blurred at every size of the chain, the larger sizes weighing more as the scatter grows.
- **Added.** The tonemapping adds the first texture to the image, times the `intensity` and the `color`. An image of one colour everywhere gets exactly the part of its light above the threshold, which the tests check.

The textures hold half floats, as the HDR target: 5.3 MiB at 1920×1080, 2.6 MiB on the 1280×800 screen of the Steam Deck. They are created the first time the bloom is turned on. When the size of the screen changes, they are freed, and created again for the new size the next time the bloom is on.

#### Colour grading

The colour grading gives the scene its tone: warmer or cooler, more or less contrasted or colourful. Its changes are made in the order of the table, on the linear values of the HDR image:

| Field         | Use                                                                                                                            |
|---------------|--------------------------------------------------------------------------------------------------------------------------------|
| `temperature` | The white balance, from `-1.0`, a cooler, bluer image, to `1.0`, a warmer, more orange one. `0.0` by default                    |
| `tint`        | The white balance, from `-1.0`, a greener image, to `1.0`, a more magenta one. `0.0` by default                                 |
| `filter`      | The colour the image is multiplied by, in sRGB, as in an image. White by default                                               |
| `contrast`    | How far the colours move away from a middle grey, `0.18` in linear values, which stays as it is: from `-1.0`, every colour that grey, to `1.0`, twice the contrast. `0.0` by default |
| `saturation`  | How colourful the image is, from `-1.0`, grey, to `1.0`, twice as colourful, around the luminance of each colour. `0.0` by default |
| `gain`        | What the red, green and blue channels are multiplied by. `[1.0; 3]` by default                                                  |
| `lift`        | What is added to the red, green and blue channels, after the gain: it brightens the dark colours as much as the bright ones. `[0.0; 3]` by default |
| `gamma`       | The power the red, green and blue channels are raised to the inverse of, after the lift: above `1.0`, the dark colours brighten. Kept above `0.01`. `[1.0; 3]` by default |

The settings are numbers, and not a lookup table made in an image editor: they read in a scene file, and they blend from one volume to another as numbers do. The white balance is the one of Unity: the white point moves along the daylight locus by the temperature, and across it by the tint, and the colours are adapted from it to the white of sRGB in the LMS space of CAT02. The contrast scales the logarithm of each channel around the middle grey, as the colour grading of Unity does in its logarithmic space. The gain, the lift and the gamma give `(colour × gain + lift)^(1 / gamma)`, as the slope, the offset and the power of the ASC CDL of colourists do.

#### Vignette

| Field        | Use                                                                                                                  |
|--------------|----------------------------------------------------------------------------------------------------------------------|
| `intensity`  | How far the vignette reaches into the screen, from `0.0`: the corners take its colour entirely from about `0.47`, the middles of the sides from about `0.67`. `0.0` by default: off |
| `smoothness` | How gradually it fades in from the centre, above `0.0`: a larger value darkens more of the screen. `0.2` by default   |
| `color`      | The colour the edges fade towards, in sRGB, as in an image. Black by default                                          |

The vignette follows the shape of the screen, as the one of Unity: each pixel is multiplied by a mix of its colour and white, white at the centre of the screen, its colour where `1 - d²` reaches `0`, `d` being the distance from the centre, as a fraction of the width and of the height of the screen, `0.5` at its edges, times `3 × intensity`. The mix is raised to the power `5 × smoothness`. The lines, drawn after it, are not darkened.

#### What the effects cost

Measured on an NVIDIA GeForce RTX 4070 Ti, through Vulkan, for the floor of about 1,100 tiles of 128×64 pixels of section 5, in GPU time, each effect turned on with settings such as those of the example (see section 14):

| Screen    | Tonemapping, before | No effect | Exposure | Colour grading | Vignette | Bloom, its passes | Every effect, bloom and tonemapping |
|-----------|---------------------|-----------|----------|----------------|----------|-------------------|-------------------------------------|
| 1920×1080 | 13.3 µs             | 14.3 µs   | 13.3 µs  | 16.4 µs        | 13.3 µs  | 54.3 µs           | 73.8 µs                             |
| 1280×800  | 8.2 µs              | 7.2 µs    | 7.2 µs   | 9.2 µs         | 8.2 µs   | 39.9 µs           | 50.1 µs                             |
| 3840×2160 | 46.1 µs             | 47.1 µs   | 47.1 µs  | 60.4 µs        | 50.2 µs  | 151.6 µs          | 219.1 µs                            |

The columns from "No effect" to "Vignette" give the tonemapping pass alone, with that effect only. The timestamps of the GPU count in steps of about 1 µs, and the measures move by one step from run to run: with every effect turned off, the tonemapping costs what it cost before them, and the exposure and the vignette, a few operations per pixel, cost nothing more that the measure sees. The colour grading costs a few powers per pixel. The bloom draws 15 passes at 1920×1080, 1 for the threshold, 7 down and 7 up, on textures of a quarter of the pixels of the screen and less: on the small screen of the Steam Deck, its cost is held up by the passes on the smallest textures, which cost little more than their start.

### Post-processing volumes

The settings of the effects come from post-processing volumes, as in Unity and Unreal (see [`overview.md`](../design/overview.md)): a scene sets the look of its places, a cave darker than the forest outside it, a warmer light around a fire, and the frame changes smoothly as the camera goes from one to the next. A volume is an entity with a `PostProcessVolume`:

| Field            | Use                                                                                                        |
|------------------|------------------------------------------------------------------------------------------------------------|
| `shape`          | Where it applies (see below). `Global` by default                                                          |
| `priority`       | The order of the volumes: a volume of a higher priority applies over those of a lower one. `0.0` by default |
| `blend_distance` | How far beyond the edge of its shape its weight fades to nothing, in tiles. `0.0` by default: it stops at its edge |
| `weight`         | How much it applies, from `0.0`, not at all, to `1.0`, fully. `1.0` by default                             |
| `exposure`, `bloom`, `color_grading`, `vignette` | The settings of each effect it overrides: each one is `Some` when it does. None by default |

| Shape                          | Where it applies                                                                         |
|--------------------------------|------------------------------------------------------------------------------------------|
| `Global`                       | Everywhere, whatever the position of the camera. Its entity needs no position           |
| `Rectangle { half_size }`      | A rectangle along the axes of the world, `half_size` tiles from its centre along `x` and along `y`, such as a room or a cave |
| `Circle { radius }`            | A circle of `radius` tiles around its centre, such as the light around a fire           |

A local shape, a rectangle or a circle, lies on the ground plane, centred on the `Position` of the entity: its height does not matter. A local volume without a position applies nowhere.

**Blending.** Each frame, the renderer finds the point of the ground at the centre of the camera: the point of height `0` drawn where the camera is, which is further back than the camera when it is raised. It starts from the default settings, every effect turned off, and goes through the volumes that contain this point, from the lowest priority to the highest; volumes of the same priority go in the order of their entities. Each one moves the settings it overrides towards its own, by its weight: its `weight` inside its shape, fading in a straight line to `0` at `blend_distance` tiles beyond its edge. The settings it leaves to `None` keep those of the volumes below it. A volume of weight `1.0` sets its settings exactly; one of weight `0.5` sets them half way between those below it and its own. The colours, in sRGB, blend channel by channel, to the nearest byte.

A scene usually has one global volume, of the lowest priority, which sets its look everywhere, and local volumes above it that change part of it where they apply:

```rust
world.spawn(PostProcessVolume::global(post));
world.spawn((
    Position::new(WorldPos::new(20.0, 8.0, 0.0)),
    PostProcessVolume {
        shape: VolumeShape::Rectangle { half_size: Vec2::new(6.0, 4.0) },
        priority: 1.0,
        blend_distance: 3.0,
        exposure: ExposureOverrides { ev: Some(-1.0) },
        ..PostProcessVolume::default()
    },
));
```

The game can change the `weight` of a volume to fade it in and out, such as a red flash when the player is hit: a global volume of a high priority whose weight goes from `1.0` to `0.0`.

**Finding the volumes.** The global volumes are found by a pass over every volume. In a world that holds a `SpatialIndex`, the local volumes are those of the entities it finds up to `volume_reach` tiles from the point at the centre of the camera (see section 1): a volume whose shape and blend distance reach further from its position, to the corners of a rectangle, may not apply where it should, and the renderer logs it, once. In a world without an index, every volume is looked at. Without a camera, only the global volumes apply.

**In scenes.** A scene and a save hold the volumes under the name `post_process_volume`. The fields left out take their default values, and the settings left out are not overridden; each setting overridden is written in `Some(...)`, as the other optional fields of the scenes:

```ron
"post_process_volume": (
    exposure: (ev: Some(0.5)),
    bloom: (intensity: Some(0.8)),
),
"post_process_volume": (
    shape: Circle(radius: 5.0),
    priority: 1.0,
    blend_distance: 2.0,
    exposure: (ev: Some(-1.0)),
    color_grading: (temperature: Some(-0.4), saturation: Some(-0.2)),
),
```

A setting not known to its effect fails the scene. Like the ambient light, the volumes are part of the presentation, which snapshots leave out. Until the editor places them, from phase 6, they are written in the scene files.

## 11. Draw particles

Particles are the many small images of an effect, such as smoke, dust, sparks or fire, drawn among the sprites without being entities of their own. The emitters of `fresnel_particles` simulate them, and write them each frame into the `Particles` resource of the world, group by group; a tool can fill it too. In a world without a `Particles` resource, the frame is drawn as before.

```rust
let spark = assets.load::<Image>("effects/spark.png");
let mut particles = Particles::new();
let group = ParticleGroup { image: spark, region: None, blend: Blend::Additive, position: torch };
for particle in particles.push_group(group, 2) {
    *particle = Particle { position: torch, size: 24.0, rotation: 0.0, color: [4.0, 2.0, 0.5, 1.0] };
}
world.insert_resource(particles);
```

A group holds what its particles share:

| Field      | Use                                                                                                                                    |
|------------|----------------------------------------------------------------------------------------------------------------------------------------|
| `image`    | The `Handle<Image>` each particle of the group draws                                                                                   |
| `region`   | The part of the image drawn: `None`, the whole image; or `Some(Region)`, a rectangle of it, such as a frame of a sheet (see section 4) |
| `blend`    | How its pixels are blended over what is behind them: `Blend::Alpha`, by default, or `Blend::Additive` (see below)                      |
| `position` | The world position that sorts the group among the sprites, such as the position of its emitter (see below)                             |

And each particle:

| Field      | Use                                                                                                                                                    |
|------------|--------------------------------------------------------------------------------------------------------------------------------------------------------|
| `position` | The world position of its centre                                                                                                                       |
| `size`     | The larger side of its image, or of its region, on the screen, in reference pixels; the other side follows the aspect of the image. `0.0` is not drawn |
| `rotation` | How far its image is turned clockwise on the screen around its centre, in radians                                                                      |
| `color`    | The colour its image is multiplied by, in linear values, followed by the opacity its image is multiplied by                                            |

`Particles::push_group` adds a group and returns its particles to write, and `Particles::clear` forgets every group, keeping the memory for the next frame.

A particle is an image facing the camera, centred on the projection of its position, as the sprites are. Its corners are not rounded to whole pixels of the screen, unlike the sprites (see section 6): a particle moves continuously, and would jitter from pixel to pixel.

The particles are unlit: the image, in linear colours, is multiplied by `color`, and its opacity by the last value of `color`, kept between `0.0` and `1.0`. A white image takes the colour exactly, before the tonemapping. The colour can go above `1.0`, to make a spark brighter than its image: the HDR target keeps it until the tonemapping (see section 10). They give their own light, whatever the light around them, the ambient light included.

| Blend      | A pixel drawn                                                                                                                     | For                 |
|------------|-----------------------------------------------------------------------------------------------------------------------------------|---------------------|
| `Alpha`    | Blended by its opacity, as the semi-transparent pixels of the sprites: it hides what is behind it as much as it is opaque         | Smoke, dust         |
| `Additive` | Its colour, weighed by its opacity, is added to what is behind it: the more particles overlap, the brighter, whatever their order | Sparks, fire, magic |

Every pixel of a particle has the depth of its position, on a plane facing the camera, brought into the range of the depth buffer as the depths of the sprites are (see section 8). The particles are drawn in the transparency pass only, every pixel whose opacity is above 0: an opaque pixel of a sprite in front of a particle hides it, and the particles never write the depth buffer.

Each group is drawn as a whole, at its place in the back-to-front order of the transparency pass, by the depth of its `position`, as Unity and Unreal sort their particle systems by their pivot:

- A group is drawn after the sprites whose position is behind its position, or at the same depth, and before those in front of it: a group whose position is the one of a sprite, such as the smoke of a chimney, is drawn over the semi-transparent pixels of the sprite. Groups of the same depth are drawn in the order they were pushed.
- The particles of a group are drawn in the order they are given, and are not sorted again: the emitters of `fresnel_particles` list the particles of an `Alpha` group from the back to the front, by `IsoProjection::depth`. The order of `Additive` particles does not change the sum.
- Two groups that cross each other, or a group and a sprite that cross each other, are not sorted pixel by pixel: the one drawn last is blended over the other one, everywhere they overlap.

A group whose image is still loading, or failed to load, is not drawn, nor is one whose region does not fit its image, which is logged once per image, as for the sprites (see section 4). A particle whose size is not a finite number greater than zero, such as `0.0`, or whose position is not finite, is not drawn. Without a camera, no particle is.

Only the particles that may cover part of the screen are drawn: a particle is kept if the square around its centre that holds its image at any rotation covers part of the screen. A particle out of the screen costs one projection and a comparison, and is not uploaded. The particles kept are uploaded into one instance buffer, 56 bytes each, group by group, from the back to the front: the consecutive groups that share an image and a blending, with no sprite drawn between them, are drawn by one draw call. The buffers are reused from frame to frame: a frame allocates only when it draws more particles than any frame before. A frame draws at most `MAX_PARTICLES` particles in view, about two million, 112 MiB of instances: those after them, from the back to the front, are not drawn, and a warning is logged once.

Measured on the software adapter of Windows, for particles of 16 reference pixels in 8 groups, half of them `Alpha` and half `Additive`, spread over a 1920×1080 screen, or all out of it:

| Particles | In view | Out of view |
|-----------|---------|-------------|
| 10,000    | 132 µs  | 39 µs       |
| 100,000   | 1.09 ms | 269 µs      |
| 1,000,000 | 10.5 ms | 3.21 ms     |

The preparation follows the number of particles: it projects each one, and uploads those in view. Out of view, only the projection and the comparison are left; a million particles no longer fit in the caches of the CPU, and cost more than ten times a hundred thousand. The preparation of the sprites is unchanged by the particles: 279 µs by a scan and 407 µs through the index for the level of 10,000 tiles of section 5, against 281 µs and 433 µs before, within the noise of the measure. Measured on an NVIDIA GeForce RTX 4070 Ti, through Vulkan, over the floor of about 1,100 tiles of section 5, at 1920×1080, in GPU time:

| Particles | Sprites and particles, before the lighting | Sprites lit and particles |
|-----------|--------------------------------------------|---------------------------|
| None      | 114 µs                                     | 161 µs                    |
| 10,000    | 134 µs                                     | 202 µs                    |
| 100,000   | 402 µs                                     | 471 µs                    |

The cost on the GPU follows the pixels the particles cover: each particle of 16 reference pixels covers 256 pixels of a 1920×1080 screen, blended over what is behind it, so that 100,000 of them cover the screen about 12 times. The image of the measure is white at half opacity, so every pixel of each particle is blended: the fully transparent pixels of a real image of a particle are not.

## 12. Choose the GPU

The renderer picks the most powerful GPU that can draw into the window: on Windows through DirectX 12 or Vulkan, on Linux through Vulkan. The environment variables of wgpu choose another one:

| Variable             | Use                                                                         |
|----------------------|-----------------------------------------------------------------------------|
| `WGPU_BACKEND`       | `dx12` or `vulkan`: the API used                                            |
| `WGPU_ADAPTER_NAME`  | A part of the name of the GPU to use                                        |
| `WGPU_POWER_PREF`    | `low` for the integrated GPU of a laptop                                    |
| `WGPU_DX12_COMPILER` | `dxc` to compile the shaders with a `dxcompiler.dll` shipped with the game  |

On DirectX 12, the shaders are compiled by FXC, which every Windows ships. wgpu would otherwise use the first `dxcompiler.dll` it finds, which may be an old one installed by another program, such as the Vulkan SDK, and lose the device.

## 13. See the frames in Tracy

When profiling is enabled (see [`profile.md`](profile.md)), each call to `render` shows up as a `render` zone, holding a `blend volumes` zone, which blends the post-processing volumes at the camera, a `prepare sprites` zone, which selects the sprites in view, a `prepare lights` zone inside it, which gathers the lights that reach the screen and sorts them into the tiles, and, on the frames whose world holds particles, a `prepare particles` zone inside it, which lays out the particles in view, an `upload texture` zone for each image or depth map uploaded, an `encode sprites` zone, which records the opaque pass, the lighting pass and the transparency pass, the particles included, and, on the frames that draw lines, a `prepare lines` and an `encode lines` zone.

## 14. Test the crate

```
cargo test -p fresnel_render
```

What needs no GPU is tested on its own: the scaling of the reference resolution, the view of the camera, the rectangle of the screen it shows, the area of the ground under it and the reach of a sprite, the placements, the size, the anchor and the texture coordinates of the regions, and the regions that do not fit their image, the sprites and the cameras written to and read from the formats of the ECS, and the defaults of a sprite read with its image only, the depth of the pixels of the flat and of the upright sprites, the encoding of the depth maps, the same in the shader, the encoding of the normal maps, the direction up of the world and the default normals of each orientation, the ambient light written in linear colours, through both formats of the ECS and read with the defaults of the fields left out, the dynamic lights: the default light, which casts shadows, the point they shine from, their kinds through both formats of the ECS and read with the defaults of the fields left out, left out of the snapshots, the space of the camera, turned from the world and keeping its distances, the point of the world given back by a pixel and its depth, the rectangle of the screen that holds the sphere of a light, the tiles a rectangle covers inside the screen, the list of the lights of each tile, the lights that reach the screen found through the index, a light out of the screen included, and by a scan, those without a position left out of the index, the directional lights first, the lights laid out in the space of the camera with the cone of a spot and whether they cast shadows, the lights that do not shine left out, a spot of equal angles given a sharp edge, a frame without a camera without lights, and their layout the size the shaders read, the toe of the tonemapping given back to the background, the same offset in the shader, the post-processing: every effect turned off by its defaults, each one turning on its own flag, shared with the shaders, the stops of the exposure, the white balance, neutral when left at its default, warmer, cooler, greener and more magenta as it should, the uniform of the settings the size the shaders read, and the number of textures of the bloom for each size of the screen, the screen-space reflections: the pixels and the depth a direction of the space of the camera moves a point by, the number of mip levels of the lit image, down to one texel, for each size of the screen, and the uniform of the reflections the size the shader reads, the post-processing volumes: the distance of a point from the edge of each shape, the weight fading over the blend distance, kept between `0.0` and `1.0`, a world without volumes without post-processing, a global volume setting its settings everywhere, even without a camera, a local volume applying around its position and fading out, and nowhere without a position, the point of the ground at the centre of a raised camera, the volumes applying by priority, those of the same priority in the order of their entities, a volume moving the settings below it by its weight and keeping those it does not override, settings blended back to their defaults turning their effect off, the local volumes found through the index as by a scan, for many positions of the camera, and the volumes through both formats of the ECS, read with the defaults of the fields left out, and failing on a setting not known, the ties between sprites, their order and their batches in each pass, by image, by depth map, by normal map and by ORM map, the edges of the images, the projection, the colour and the ends not finite of the lines, the particles: their centre, the size and the aspect of their region, their depth, those of no size or not finite, those out of the screen at any rotation, the order of the groups and of their particles, the groups among the sprites of the transparency pass, in front of those of their depth, and their batches, and the shaders, which `naga` validates, the tonemapping, the bloom, the lighting, the reflections and the particles included, the sprites and the particles bringing their depths into the depth buffer by the same function, the sprites and the lighting pass sharing one PBR model, and the sprites, the lighting pass and the reflections sharing one way to step rays through the depth buffer.

The other tests draw into a texture and read its pixels back, on the software adapter of the system, which draws without a GPU: WARP on Windows, lavapipe on Linux. They check the position of the sprites through the camera, on the grid and freely, the region of a sprite sheet drawn, the frame next to it that never bleeds into it at a scale that is not a whole number, and a region out of its image, not drawn, the scaling to a larger screen, the order of the sprites, a character standing on a floor whose tile is closer than its feet and behind a raised floor, the semi-transparent pixels blended over the sprites behind them and hidden by those in front, the depth maps: generated in the tests, they move the opaque and the semi-transparent pixels, a depth map that adds nothing draws as without one, a region takes the depths of its own frame at a scale that is not a whole number, a wall four tiles long with its depth map hides the characters behind it and is hidden by those in front of it along its whole length, which it does not without one, a depth map that is not the size of its image, or failed to load, draws nothing, and a reloaded depth map is drawn in its new version, the filtering, the reload of an image, and the sprites in view: only the sprites of the entities of the index are drawn, a tall wall whose foot is below the screen is still drawn, unless the reach is shorter than the wall, and the index keeps the same sprites as a scan of every sprite, for many positions of the camera and sizes of the screen, the lines: drawn over the sprites, their width and their ends, blended when semi-transparent, wider on a larger screen, not drawn without a camera, and drawn in their own colours over the sprites tonemapped, the lighting, compared with the PBR model written again in the tests, with maps generated in them: every colour of the images drawn under the default ambient light as the model and the tonemapping say, a world without an ambient light lit by the default one, an ambient light turned off leaving the sprites black over the background, the flat and the upright sprites facing their default directions, a normal map turning its pixels towards the sky or the ground, maps of the default values drawing as without maps, metals reflecting the ambient light, polished ones more sharply, the ambient occlusion darkening it, the semi-transparent pixels lit as the opaque ones then blended, a map that is not the size of its image drawing nothing, and reloaded maps drawn in their new version, the dynamic lights, a floor compared pixel by pixel with the model: a point light lighting the floor around it, brighter nearer, and dark beyond its reach, a spot lighting the floor inside its cone only, a directional light lighting everything alike wherever its position, lights adding up, the offset moving the point a light shines from, the ambient occlusion not darkening them, the semi-transparent pixels lit by them as the opaque ones, an upright sprite lit from in front and not from behind, and a light out of the screen lighting it through the index as through a scan, the shadows, with a floor and a wall standing on it: the floor behind the wall in the shadow of the sun and of a lamp, and the rest of the floor lit exactly as without shadows, a light set not to cast shadows lighting the floor behind the wall, a wall brought towards the camera by its depth map letting the rays pass behind it, a wall out of the screen casting no shadow on the floor still on it, and a semi-transparent pane of glass in the shadow of the wall, the screen-space reflections, with a white floor and a red wall standing on it: a polished floor reflecting the wall under its foot, and the ambient light alone beside it, exactly, where its rays leave the screen, a rough floor and a polished floor with nothing to reflect drawn exactly as the model of the ambient light says, a frame without an ORM map creating no lit image and drawing no reflection, a satin floor blurring the reflection of the wall into the floor beside it, the reflection fading out gradually, through values in between and without a jump from one pixel to the next, as the wall rises to the top of the screen, a wall pushed back by its depth map leaving the reflection of the floor to the ambient light, and a gold plate whose normal map turns it away from its own depths reflecting the ambient light and not itself, and the tonemapping: the colours of the images compressed as the formula of the Khronos specification says, keeping their hue, and HDR values written straight into the HDR target, up to the largest half float, compressed without being clipped, in the order of their brightness, and the infinite ones, or beyond the largest half float, shown as the largest half float, the brightest colour, instead of black, and the particles: drawn at their place with their tint, the size and the aspect of their region, brighter than their image in the HDR target, hidden by an opaque sprite in front of them and not by one behind, additive groups adding up whatever their order, the particles of an alpha group blended in their order, a group sorted among the semi-transparent sprites by its position, not by the positions of its particles, and in front of a sprite of its depth, turned clockwise, nothing drawn for a particle of no size, an image not loaded, a region out of its image, or without a camera, the particles out of the screen left out, and a frame without particles, or whose particles are all out of the screen, drawn as before, and the post-processing, compared with the formulas of the effects written again in the tests: the effects left at their defaults drawing every pixel as without post-processing, the bloom creating no texture while it is off, the exposure scaling the image by its stops, the bloom of an image of one colour adding exactly its light above the threshold, below the knee, in it and above it, after the exposure and tinted by its colour, the light of a sprite lit far above white spreading around it and fading with the distance, on both sides, the light of a sprite lit beyond any half float kept from spreading values that are not numbers over the screen, an infinite pixel drawn through every effect as the largest half float is, the bloom turned on again after the screen changed size while it was off reading the image of the frame and not an old one, the colour grading following its formula for each of its settings and all of them together, keeping the middle grey under any contrast, turning grey without saturation and warmer with the temperature, a gamma of zero kept above it, the vignette following its formula, darker from the centre to the corners, towards its colour, and a local volume around the camera drawing the frame as the same settings set everywhere, and as without it once moved away. They run in parallel on one device, opened by the first of them and shared by all: the Vulkan loader of Linux crashes when several instances are used from parallel threads. On Linux, lavapipe is part of the Vulkan drivers of Mesa; on Ubuntu and Debian:

```
sudo apt-get install mesa-vulkan-drivers
```

The CI installs it too (see [`ci.yml`](../../../.github/workflows/ci.yml)).

Six measures are tests that are ignored unless asked for, since the benchmarks of `cargo bench` cannot reach the passes and the device of the tests. Each one runs on its own:

```
cargo test -p fresnel_render --release -- --ignored --nocapture prepare_sprites_of_a_large_level
cargo test -p fresnel_render --release -- --ignored --nocapture prepare_many_particles
cargo test -p fresnel_render --release -- --ignored --nocapture draw_a_frame_on_the_gpu
cargo test -p fresnel_render --release -- --ignored --nocapture draw_many_lights
cargo test -p fresnel_render --release -- --ignored --nocapture draw_reflections
cargo test -p fresnel_render --release -- --ignored --nocapture draw_shadows
```

The first measures the preparation of levels of 10,000, 100,000 and 1,000,000 tiles, through the index and by a scan, with [`criterion`](https://crates.io/crates/criterion), on the software adapter. The second measures the preparation of 10,000, 100,000 and 1,000,000 particles, in view and out of view, the same way. The third measures the time the GPU spends on each pass, the opaque pass, the lighting, the reflections, the transparency pass, the bloom and the tonemapping, from timestamps written between the passes, on the most powerful GPU of the machine, for the screens of section 10, without post-processing, with each effect alone and with all of them, then with 10,000 and 100,000 particles over the sprites (see section 11): the software adapter draws far slower than a GPU, and would say nothing of its cost. The fourth measures the preparation of the frame on the CPU and the lighting pass on the GPU with 0 to 4,096 point lights without shadows spread over the screen, of two reaches, at 1920×1080 and 3840×2160 (see section 9). The fifth measures the lighting and the reflections on the GPU, for a floor without an ORM map, rough, of a satin metal and of a polished metal, without and with pillars standing on it, for the screens of section 10 (see section 9). The sixth measures the lighting on the GPU, for the floor with pillars standing on it, lit by the sun or by 16 to 256 point lights of reach 4, without and with shadows, for the screens of section 10 (see section 9). The last four need a GPU that writes timestamps inside a command encoder, as those of NVIDIA, AMD and Intel do through Vulkan and DirectX 12. A change to the preparation of the sprites or of the particles, or to the passes of the frame, shows its numbers before and after, as [`rust.md`](../../../.github/conventions/rust.md) requires.

What only a real window and a real GPU show is checked by hand with the example, which draws a flat floor of tiles, an upright character walking around it and a glowing orb above it, at night, lit by a torch the character carries, the orb and a spot, with every post-processing effect, through a camera gliding from side to side over a local volume, and the outline of the floor over them:

```
cargo run -p fresnel_render --example sprites
```

The floor never hides the character, and the yellow outline of the floor is drawn over the tiles and over the character, and grows thicker with the window, as the sprites grow larger. Resizing the window keeps the art fitted and shows more of the floor. The example writes its images, and its log file, to the `fresnel_render_example` folder of the temporary folder of the system, and prints it: editing an image there redraws its sprites in the new version. The orb, an additive particle brighter than white, blooms. The torch lights the floor around the character as it walks, the light of the orb flickers, and the spot draws an ellipse of cold light on the floor. The keys `1`, `2`, `3` and `4` turn the exposure, the bloom, the colour grading and the vignette of the global volume on and off, all on at the start; the outline keeps its colour whatever they do. As the camera glides to the right, a local volume makes the frame darker, colder and greyer, fading in and out smoothly as the camera comes and goes. The key `5` turns the dynamic lights off and on. `Escape` or the close button quits.
