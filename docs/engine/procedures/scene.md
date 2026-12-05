# Scene procedure

This document describes how the engine loads the world from files, through the `fresnel_scene` crate (see [`overview.md`](../design/overview.md)). It covers writing a scene file, including reusable groups of entities, spawning and despawning scenes, spawning them again when their files change, saving the world as a scene, how to see the spawns in Tracy, and how to test the crate.

## 1. Write a scene

A level is a scene: a set of entities built by composition of components, and the resources they need. A scene file has the `.scene` extension, and holds the state of a world in the text format of the ECS (see [`ecs.md`](ecs.md)):

```ron
(
    resources: {
        "ambient": (0.5),
    },
    entities: {
        0: {
            "health": (10),
            "position": (2.0, 3.0, 0.0),
            "sprite": (image: "images/hero.png", anchor: (0.5, 1.0)),
        },
        1: {
            "target": (Some(0)),
        },
    },
)
```

- Each component and resource is named by the name its `SERIALISE` constant gives it, and holds the value its `Deserialize` reads.
- An entity is named by a number, which only matters inside the file: a reference to another entity, such as `target` above, gives its number, or `None`.
- `resources` can be left out, and so can `entities`.
- A `position` is written as `(x, y, z)`, in tiles (see [`spatial.md`](spatial.md)).
- A handle of an asset, such as the image of a `sprite` above, is written as the path of the asset, relative to the root folder of the assets, as an `include` is (see [`assets.md`](assets.md)). Spawning the scene loads it. How the sprites and the cameras are written is described in [`render.md`](render.md), and the animators in [`anim.md`](anim.md).

The types the files are checked against are those registered when the scenes are made (see section 3): a type the registry does not know makes the scene fail when it spawns.

## 2. Include groups of entities

A reusable group of entities, such as a tree or a house, is a scene file of its own. An entity of another scene includes it with the `include` component, which gives the path of the group, relative to the root folder of the assets:

```ron
(
    entities: {
        0: {
            "include": "groups/tree.scene",
            "position": (10.0, 0.0, 0.0),
        },
        1: {
            "include": "groups/tree.scene",
            "position": (0.0, 5.0, 0.0),
        },
    },
)
```

- The group is spawned once for each entity that includes it, and the `position` of each of its entities is offset by the position of that entity: the group file places its entities around its own origin.
- An entity that includes a group without a `position` places it where the scene that holds the entity is placed.
- The entity that includes the group stays, with its `Include` and its other components, and is despawned with the scene.
- A group can include other groups. A group that includes itself, directly or not, makes the scene fail.
- A reference between entities names an entity of the same file: the entities of each copy of a group refer to each other.

## 3. Spawn and despawn scenes

A game made with `fresnel_engine` registers the types of its scenes on its `App`, and spawns its scenes through the `Scenes` the engine keeps and updates (see [`engine.md`](engine.md)). A tool that uses `fresnel_scene` without the engine registers the loader once, and makes one `Scenes` with every component and resource type its scenes hold. `Scenes` adds `Include` and `Position` to them itself: the names `include` and `position` are therefore taken.

```rust
assets.register_loader(SceneLoader);
let mut types = TypeRegistry::new();
types.register_component::<Health>().register_resource::<Ambient>();
let mut scenes = Scenes::new(types);

let forest = scenes.spawn(assets.load::<Scene>("levels/forest.scene"));
```

`spawn` returns a `SceneId` right away. Once per frame, after `assets.update()`, `scenes.update(&mut world, &mut assets)` spawns the scenes whose file and groups are all loaded: the engine calls it before the ticks and the frame schedule of each frame.

| Method                       | Use                                                                          |
|------------------------------|------------------------------------------------------------------------------|
| `scenes.state(id)`           | `SceneState::Loading`, `Spawned` or `Failed`, or `None` once despawned       |
| `scenes.entities(id)`        | Every entity the scene spawned, its own first, then those of its groups      |
| `scenes.error(id)`           | Why the scene failed, naming the file at fault                               |
| `scenes.despawn(world, id)`  | Despawns the scene with every entity it spawned that is still alive          |

- Spawning a scene reads its file into the world: its entities are added to those of the world, and its resources replace those of the same type. Despawning it leaves the resources.
- The same scene can be spawned several times: each spawn has its own entities.
- A scene fails when its file or the file of a group fails to load, when a group includes itself, or when a file holds a type that is not registered or a value of the wrong type. Every file of a scene is read apart from the world before any of it is spawned: a scene that fails leaves the world as it was, its entities and its resources, and the error is logged.
- A scene despawned while it is loading never spawns. Once despawned, its `SceneId` stays harmless, even after a new scene reuses its index.

## 4. Spawn a scene again when its files change

With the `hot_reload` feature of `fresnel_scene`, or that of `fresnel_engine`, which turns on the hot reload of the assets (see [`assets.md`](assets.md)), a scene whose file, or the file of a group it includes, changes is despawned, then spawned again from the new version, by the next `update`:

- its entities get new handles, and lose the changes made to them since they were spawned;
- a scene that failed is tried again when one of its files changes: fixing the file, or adding a missing group, spawns it.

Without the feature, a scene changes only when it is spawned again.

## 5. Save the world as a scene

`scenes.save(&world, &assets)` writes the world as a scene, in the same text format: every resource, and every entity, with its components, whose type is serialised. The entities spawned by code are saved too. Each handle is written as the path of its asset, in the `Assets` that made it, which `save` therefore takes. In a game made with `fresnel_engine`, both are resources of the world:

```rust
fn save_level(world: &World) -> Result<String, SerialiseError> {
    let scenes = world.resource::<Scenes>().expect("the engine keeps the scenes in the world");
    let assets = world.resource::<Assets>().expect("the engine keeps the assets in the world");
    scenes.save(world, assets)
}
```

The entities spawned by a group are left out: the entity that includes the group is saved with its `include`, and spawns the group again from its file when the scene is loaded. The changes made to the entities of a group are therefore not saved, and a reference to one of them, from a component or a resource, is saved as `None`. The text can be written to a `.scene` file, and loaded back as any other.

## 6. See the spawns in Tracy

When profiling is enabled (see [`profile.md`](profile.md)), each call to `update` shows up as a `scenes update` zone.

## 7. Test the crate

```
cargo test -p fresnel_scene
cargo test -p fresnel_scene --features hot_reload
```

The tests write their scene files into a temporary folder. They cover spawning a scene and its resources, groups included several times and inside other groups, the handles of assets a scene holds, the scenes that fail, despawning, and saving then loading back. With the `hot_reload` feature, the tests of the hot reload write the files again and wait for the watcher to report the changes.
