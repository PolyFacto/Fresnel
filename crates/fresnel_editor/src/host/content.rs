//! The content browser's changes to the content, as the host makes them: through the file system
//! (`crate::content_ops`), then followed by what the editor holds of the content. The open scene keeps being edited
//! where it went, its history and its entities naming the new paths, without being closed (ADR 0074).

use fresnel_assets::{
    SceneRegistry, SceneSpawner, SceneValue, VirtualFileSystem, VirtualPath, set_component,
};
use fresnel_core::warn;
use fresnel_ecs::World;

use super::EditorHost;
use crate::content_ops::{self, ContentOp, ContentReport};
use crate::references::rewrite_value;

impl EditorHost {
    /// Makes `op` in the content of `world`, then shows and logs what it did. The open document, or a folder
    /// holding it, is never deleted: another one must be opened first.
    pub(super) fn change_content(&mut self, world: &mut World, op: &ContentOp) {
        self.stop_placing(world);
        let open = self.document.scene().map(|(_, path)| path.clone());
        let report = match (op, &open, self.document.kind()) {
            (ContentOp::Delete(paths), Some(open), Some(kind))
                if paths.iter().any(|path| open.is_within(path)) =>
            {
                let kind = kind.label();
                ContentReport::failed(format!(
                    "`{open}` is the {kind} open: open another scene or prefab before deleting it"
                ))
            }
            _ => match world.resource_mut::<VirtualFileSystem>() {
                Some(files) => content_ops::apply(files, op),
                None => ContentReport::failed("the game gave the editor no content".to_owned()),
            },
        };
        if !report.moves.is_empty() {
            self.document.follow_moves(&report.moves);
            self.history.follow_moves(&report.moves);
            self.browser.follow_moves(&report.moves);
            self.moves_to_follow.extend(report.moves.iter().cloned());
        }
        self.thumbnails.forget();
        report.log();
        self.browser.show_report(report);
    }

    /// Asks the developer to confirm deleting `paths` of the content of `world`, saying what still names them.
    pub(super) fn ask_delete(&mut self, world: &World, paths: Vec<VirtualPath>) {
        let references = world
            .resource::<VirtualFileSystem>()
            .map(|files| content_ops::references_to(files, &paths))
            .unwrap_or_default();
        self.browser.ask_delete(paths, references);
    }

    /// Gives the open scene's entities of `world` the paths the moves made since the last frame gave the content:
    /// each component whose saved form names a moved path is given it again, naming the new one. Done a frame after
    /// the moves, once the assets followed them: the handles the components hold are then found under the new
    /// paths.
    pub(super) fn follow_moves_in_world(&mut self, world: &mut World) {
        if self.moves_to_follow.is_empty() {
            return;
        }
        let moves = std::mem::take(&mut self.moves_to_follow);
        let Some((scene, _)) = self.document.scene() else {
            return;
        };
        let (Some(registry), Some(spawner)) = (
            world.resource::<SceneRegistry>(),
            world.resource::<SceneSpawner>(),
        ) else {
            return;
        };
        let mut changed: Vec<(fresnel_ecs::Entity, &'static str, SceneValue)> = Vec::new();
        for (_, entity) in spawner.numbered(scene) {
            for name in registry.names_of(world, entity) {
                if let Some(Ok(mut value)) = registry.value(world, entity, name)
                    && rewrite_value(&mut value, &moves)
                {
                    changed.push((entity, name, value));
                }
            }
        }
        for (entity, name, value) in changed {
            if let Err(problem) = set_component(world, entity, name, &value) {
                warn!("cannot give `{name}` its moved paths: {problem}");
            }
        }
    }
}
