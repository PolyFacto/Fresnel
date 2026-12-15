//! What the editor calls an entity: its main component, named after the asset it shows or runs when it has one
//! (the lantern's sprite: `post`), its tags, and every scene component it holds, which the entity list filters on.

use fresnel_app::Position;
use fresnel_assets::{Assets, PackedSprite, SceneRegistry, VirtualPath};
use fresnel_ecs::{Entity, World};
use fresnel_physics::Trigger;
use fresnel_render::{
    AmbientLight, AnimatedSprite, AreaLight, Decal, DirectionalLight, PointLight, SpotLight,
    Sprite, Texture,
};
use fresnel_script::{PresentationScript, Script, Tags};
use fresnel_volumes::{Volume, VolumeShape};

/// Scene components that say where an entity stands or how it is found, not what it is: never its main one.
const SECONDARY_COMPONENTS: [&str; 3] = ["Position", "Turn", "Tags"];

/// An entity of the open scene, as the entity list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EntitySummary {
    /// Its number in the scene's file.
    pub(crate) number: u32,
    /// What it is: its main component, or the asset that component shows or runs.
    pub(crate) name: String,
    pub(crate) tags: Vec<String>,
    /// The names of the scene components it holds.
    pub(crate) components: Vec<&'static str>,
}

impl EntitySummary {
    /// The entity numbered `number`, `entity` of `world`, whose scene components `registry` knows.
    pub(crate) fn of(
        world: &World,
        registry: Option<&SceneRegistry>,
        (number, entity): (u32, Entity),
    ) -> Self {
        let components: Vec<&'static str> = registry
            .map(|registry| registry.names_of(world, entity).collect())
            .unwrap_or_default();
        Self {
            number,
            name: main_name(world, entity, &components),
            tags: world
                .get::<Tags>(entity)
                .map(|tags| tags.0.clone())
                .unwrap_or_default(),
            components,
        }
    }

    /// Whether `filter`, lowercase, appears in its number, its name, a tag or a component's name, whatever their
    /// case. An empty filter matches every entity.
    pub(crate) fn matches(&self, filter: &str) -> bool {
        let contains = |text: &str| text.to_lowercase().contains(filter);
        filter.is_empty()
            || self.number.to_string().contains(filter)
            || contains(&self.name)
            || self.tags.iter().any(|tag| contains(tag))
            || self.components.iter().any(|name| contains(name))
    }
}

/// What `entity` of `world`, holding the scene components `components`, is: the sprite or decal it shows, the light it
/// gives, the zone it watches, the volume it shapes (`Box volume`, `Global volume`) or the script it runs, in that
/// order; or the first other scene component it holds; or a point when it only stands somewhere.
fn main_name(world: &World, entity: Entity, components: &[&'static str]) -> String {
    let asset_name = |path: Option<&VirtualPath>, kind: &str| {
        path.map_or_else(|| kind.to_owned(), |path| asset_name(path).to_owned())
    };
    let packed = world
        .get::<AnimatedSprite>(entity)
        .map(|sprite| (sprite.sprite, "Sprite"))
        .or_else(|| {
            world
                .get::<Decal>(entity)
                .map(|decal| (decal.sprite, "Decal"))
        });
    if let Some((sprite, kind)) = packed {
        let sprites = world.resource::<Assets<PackedSprite>>();
        return asset_name(sprites.and_then(|sprites| sprites.path(sprite)), kind);
    }
    if let Some(sprite) = world.get::<Sprite>(entity) {
        let textures = world.resource::<Assets<Texture>>();
        return asset_name(
            textures.and_then(|textures| textures.path(sprite.texture)),
            "Sprite",
        );
    }
    let kinds = [
        (world.get::<PointLight>(entity).is_some(), "Point light"),
        (world.get::<SpotLight>(entity).is_some(), "Spot light"),
        (world.get::<AreaLight>(entity).is_some(), "Area light"),
        (
            world.get::<DirectionalLight>(entity).is_some(),
            "Directional light",
        ),
        // The scene's: a volume carrying one is a volume.
        (
            world.get::<AmbientLight>(entity).is_some() && world.get::<Volume>(entity).is_none(),
            "Ambient light",
        ),
        (world.get::<Trigger>(entity).is_some(), "Trigger"),
    ];
    if let Some((_, kind)) = kinds.iter().find(|(is_held, _)| *is_held) {
        return (*kind).to_owned();
    }
    if let Some(volume) = world.get::<Volume>(entity) {
        return match volume.shape {
            VolumeShape::Everywhere => "Global volume".to_owned(),
            shape => format!("{} volume", shape.name()),
        };
    }
    let script = world
        .get::<Script>(entity)
        .map(|script| &script.0)
        .or_else(|| {
            world
                .get::<PresentationScript>(entity)
                .map(|script| &script.0)
        });
    if let Some(script) = script {
        return asset_name(Some(script), "Script");
    }
    components
        .iter()
        .find(|name| !SECONDARY_COMPONENTS.contains(name))
        .map_or_else(
            || {
                let is_placed = world.get::<Position>(entity).is_some();
                (if is_placed { "Point" } else { "Empty" }).to_owned()
            },
            |name| (*name).to_owned(),
        )
}

/// The name of the asset at `path`: its file's, without extensions (`grass` for `textures/grass.png`), or its
/// directory's for a packed sprite, whose description every sprite names alike (`post` for
/// `sprites/post/sprite.ron`).
fn asset_name(path: &VirtualPath) -> &str {
    let file = path.file_name();
    if file == PackedSprite::DESCRIPTION_FILE {
        let directory = path
            .as_str()
            .strip_suffix(file)
            .and_then(|directory| directory.strip_suffix('/'))
            .unwrap_or_default();
        if let Some(name) = directory.rsplit('/').next().filter(|name| !name.is_empty()) {
            return name;
        }
    }
    file.split('.').next().unwrap_or(file)
}

#[cfg(test)]
mod tests {
    use fresnel_core::math::{Vec2, Vec3};
    use fresnel_render::Color;

    use super::*;

    const LIGHT: PointLight = PointLight::new(Color::WHITE, 100.0, 2.0);

    fn path(text: &str) -> VirtualPath {
        VirtualPath::new(text).expect("a valid test path")
    }

    fn summary(world: &World, entity: Entity) -> EntitySummary {
        let mut registry = SceneRegistry::new();
        registry.register::<Position>().register::<Tags>();
        EntitySummary::of(world, Some(&registry), (6, entity))
    }

    #[test]
    fn assets_are_named_after_their_file_or_their_sprite_s_directory() {
        assert_eq!(asset_name(&path("sprites/post/sprite.ron")), "post");
        assert_eq!(asset_name(&path("textures/grass.png")), "grass");
        assert_eq!(asset_name(&path("scripts/torch.luau")), "torch");
        assert_eq!(asset_name(&path("sprite.ron")), "sprite");
    }

    #[test]
    fn an_entity_is_named_after_what_it_shows_or_gives_first() {
        let mut world = World::new();
        let texture = fresnel_assets::Handle::from_index(0);
        let torch = world.spawn((Position::new(Vec3::ZERO), Trigger::new(Vec3::ONE), LIGHT));
        let sprite = world.spawn((Sprite::new(texture, Vec2::ONE), LIGHT));
        let scorch = world.spawn((
            Position::new(Vec3::ZERO),
            Decal::new(fresnel_assets::Handle::from_index(0)),
        ));
        assert_eq!(summary(&world, torch).name, "Point light");
        assert_eq!(summary(&world, sprite).name, "Sprite", "no texture known");
        assert_eq!(summary(&world, scorch).name, "Decal", "no sprite known");
        let look = world.spawn((Volume::new(VolumeShape::Everywhere),));
        let pit = world.spawn((
            Position::new(Vec3::ZERO),
            Volume::new(VolumeShape::Sphere { radius_m: 2.0 }),
        ));
        assert_eq!(summary(&world, look).name, "Global volume");
        assert_eq!(summary(&world, pit).name, "Sphere volume");
    }

    #[test]
    fn an_entity_only_placed_is_a_point_and_one_holding_nothing_is_empty() {
        let mut world = World::new();
        let tee = world.spawn((Position::new(Vec3::ZERO), Tags(vec!["tee".to_owned()])));
        let empty = world.spawn(());
        let tee = summary(&world, tee);
        assert_eq!(
            (
                tee.name.as_str(),
                tee.tags.as_slice(),
                tee.components.as_slice()
            ),
            ("Point", &["tee".to_owned()][..], &["Position", "Tags"][..])
        );
        assert_eq!(summary(&world, empty).name, "Empty");
    }

    #[test]
    fn the_filter_finds_numbers_names_tags_and_components_whatever_their_case() {
        let mut world = World::new();
        let tee = world.spawn((Position::new(Vec3::ZERO), Tags(vec!["Tee".to_owned()])));
        let tee = summary(&world, tee);
        for filter in ["", "6", "point", "tee", "posit"] {
            assert!(tee.matches(filter), "{filter}");
        }
        assert!(!tee.matches("lantern"));
    }
}
