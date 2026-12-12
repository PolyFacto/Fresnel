//! The inspector: the components of the selected entities, those they all hold, each field edited with a widget
//! suited to its value (`inspector/fields.rs`); components added and removed. Every change comes back as an
//! [`Action::Edit`]: the components before and after, made in the world once the frame is laid out, and recorded
//! in the history.

mod fields;

use egui::{CollapsingHeader, Id, Ui};
use fresnel_assets::{
    Assets, BlankForm, PackedSprite, SceneComponent, SceneRegistry, SceneValue, VirtualFileSystem,
};
use fresnel_ecs::Entity;
use fresnel_render::AnimatedSprite;

use super::{Action, PanelState};
use crate::history::{ComponentChange, Edit, EditTarget};
use crate::selection::Selection;
use fields::{FieldEdit, Fields};

/// Where egui keeps the last problem met adding a component, shown until a component is added.
const PROBLEM_ID: &str = "editor.inspector.problem";

/// The selected entities, by number, with the world's entity of each.
struct Selected {
    numbers: Vec<u32>,
    entities: Vec<Entity>,
}

/// Shows the inspector of the selected entities of `selection` in `ui`; adds the edits asked for to `actions`.
pub(super) fn show(
    ui: &mut Ui,
    state: &PanelState<'_>,
    selection: &Selection,
    actions: &mut Vec<Action>,
) {
    ui.heading("Inspector");
    let (numbers, entities): (Vec<u32>, Vec<Entity>) = selection
        .numbers()
        .filter_map(|number| Some((number, state.entities.entity(number)?)))
        .unzip();
    let selected = Selected { numbers, entities };
    match selected.numbers.as_slice() {
        [] => {
            ui.weak("Nothing selected");
            return;
        }
        [number] => ui.label(format!("Entity {number}")),
        numbers => ui.label(format!(
            "{} entities: the components they all hold",
            numbers.len()
        )),
    };
    let Some(registry) = state.world.resource::<SceneRegistry>() else {
        ui.weak("The game registered no scene component");
        return;
    };
    for component in registry.names() {
        let values: Option<Vec<_>> = selected
            .entities
            .iter()
            .map(|&entity| registry.value(state.world, entity, component))
            .collect();
        // A component some selected entity lacks is not shown.
        if let Some(values) = values {
            let values: Result<Vec<SceneValue>, _> = values.into_iter().collect();
            CollapsingHeader::new(component)
                .id_salt(("editor.inspector.component", component))
                .default_open(true)
                .show(ui, |ui| match values {
                    Ok(values) => {
                        component_section(
                            ui,
                            state,
                            (registry, component),
                            &values,
                            &selected,
                            actions,
                        );
                    }
                    Err(problem) => {
                        ui.colored_label(ui.visuals().error_fg_color, problem.to_string());
                    }
                });
        }
    }
    ui.separator();
    add_menu(ui, state, registry, &selected, actions);
}

/// The fields of `component`, whose value for each selected entity is `values`, and the button removing it.
fn component_section(
    ui: &mut Ui,
    state: &PanelState<'_>,
    (registry, component): (&SceneRegistry, &'static str),
    values: &[SceneValue],
    selected: &Selected,
    actions: &mut Vec<Action>,
) {
    let fields = Fields {
        component,
        values,
        hints: state.hints,
        registry,
        files: state.world.resource::<VirtualFileSystem>(),
    };
    let mut edits = Vec::new();
    fields.show(ui, &mut edits);
    for edit in edits {
        actions.push(Action::Edit(field_edit(component, values, selected, edit)));
    }
    if component == AnimatedSprite::NAME {
        pack_settings_button(ui, state, selected, actions);
    }
    if ui.small_button("Remove component").clicked() {
        let changes = selected
            .numbers
            .iter()
            .zip(values)
            .map(|(&number, value)| ComponentChange {
                number,
                component,
                before: Some(value.clone()),
                after: None,
            })
            .collect();
        actions.push(Action::Edit(Edit::components(changes, None)));
    }
}

/// The button opening the pack settings of the sprite the selected entities all draw: disabled, saying why, when
/// they draw several, or when the sprite does not name the model it was rendered from, or the editor cannot find
/// it.
fn pack_settings_button(
    ui: &mut Ui,
    state: &PanelState<'_>,
    selected: &Selected,
    actions: &mut Vec<Action>,
) {
    let mut sprites = selected
        .entities
        .iter()
        .filter_map(|&entity| state.world.get::<AnimatedSprite>(entity))
        .map(|drawn| drawn.sprite);
    let first = sprites.next();
    let sprite = first.filter(|&first| sprites.all(|sprite| sprite == first));
    let packed =
        sprite.and_then(|sprite| state.world.resource::<Assets<PackedSprite>>()?.get(sprite));
    let refusal = match (sprite, packed) {
        _ if !state.has_project_file => Some(
            "The game's editor binary names no project settings file, which models are found from.",
        ),
        (None, _) => Some("The selected entities draw different sprites."),
        (Some(_), None) => Some("The sprite is not loaded."),
        (Some(_), Some(packed)) if packed.model.is_none() => {
            Some("The sprite does not name its model: render it and pack it again.")
        }
        (Some(_), Some(_)) => None,
    };
    let response = ui
        .add_enabled(refusal.is_none(), egui::Button::new("Pack settings…").small())
        .on_hover_text(
            "How the sprite's model is rendered and packed: its directions, mipmaps, layers kept uncompressed.",
        );
    if let Some(refusal) = refusal {
        response.on_disabled_hover_text(refusal);
    } else if response.clicked()
        && let Some(sprite) = sprite
    {
        actions.push(Action::OpenPackSettings(sprite));
    }
}

/// The edit making `edit` to `component` of each selected entity, whose values are `values`: only the value it
/// changes, each entity's other values kept.
fn field_edit(
    component: &'static str,
    values: &[SceneValue],
    selected: &Selected,
    edit: FieldEdit,
) -> Edit {
    let changes = selected
        .numbers
        .iter()
        .zip(values)
        .filter_map(|(&number, before)| {
            let mut after = before.clone();
            edit.op.apply(&mut after, &edit.path);
            (after != *before).then(|| ComponentChange {
                number,
                component,
                before: Some(before.clone()),
                after: Some(after),
            })
        })
        .collect();
    let target = edit.is_gesture.then(|| EditTarget {
        numbers: selected.numbers.clone(),
        component,
        path: edit.path,
    });
    Edit::components(changes, target)
}

/// The menu adding a component the selected entities do not all hold, starting blank, to those lacking it; and the
/// problem met adding one last, if any.
fn add_menu(
    ui: &mut Ui,
    state: &PanelState<'_>,
    registry: &SceneRegistry,
    selected: &Selected,
    actions: &mut Vec<Action>,
) {
    let problem_id = Id::unique(PROBLEM_ID);
    let lacking = |component: &str| -> Vec<u32> {
        selected
            .numbers
            .iter()
            .zip(&selected.entities)
            .filter(|&(_, &entity)| registry.value(state.world, entity, component).is_none())
            .map(|(&number, _)| number)
            .collect()
    };
    ui.menu_button("Add component", |ui| {
        for component in registry.names() {
            let numbers = lacking(component);
            if numbers.is_empty() || !ui.button(component).clicked() {
                continue;
            }
            match registry.blank(component, BlankForm::Empty) {
                Some(Ok(blank)) => {
                    let changes = numbers
                        .into_iter()
                        .map(|number| ComponentChange {
                            number,
                            component,
                            before: None,
                            after: Some(blank.clone()),
                        })
                        .collect();
                    actions.push(Action::Edit(Edit::components(changes, None)));
                    ui.data_mut(|data| data.remove::<String>(problem_id));
                }
                Some(Err(problem)) => {
                    let problem = format!("Cannot add `{component}`: {problem}");
                    ui.data_mut(|data| data.insert_temp(problem_id, problem));
                }
                None => {}
            }
        }
    });
    if let Some(problem) = ui.data_mut(|data| data.get_temp::<String>(problem_id)) {
        ui.colored_label(ui.visuals().error_fg_color, problem);
    }
}

#[cfg(test)]
mod tests {
    use fresnel_assets::{Number, Shape, ValueStep};

    use super::fields::ValueOp;
    use super::*;

    fn point(x: f32, z: f32) -> SceneValue {
        let number = |value| SceneValue::Number(Number::F32(value));
        SceneValue::Struct {
            name: "Vec3",
            shape: Shape::Tuple(vec![number(x), number(0.0), number(z)]),
        }
    }

    fn selected(numbers: Vec<u32>) -> Selected {
        Selected {
            numbers,
            entities: Vec::new(),
        }
    }

    #[test]
    fn a_shared_field_changes_alone_in_each_entity() {
        let values = [point(1.0, 0.0), point(5.0, 0.0), point(9.0, 0.3)];
        let raise = FieldEdit {
            path: vec![ValueStep::Element(2)],
            op: ValueOp::Set(SceneValue::Number(Number::F32(0.3))),
            is_gesture: true,
        };
        let edit = field_edit("Position", &values, &selected(vec![2, 4, 7]), raise);
        assert_eq!(
            edit.changes,
            [
                ComponentChange {
                    number: 2,
                    component: "Position",
                    before: Some(point(1.0, 0.0)),
                    after: Some(point(1.0, 0.3)),
                },
                ComponentChange {
                    number: 4,
                    component: "Position",
                    before: Some(point(5.0, 0.0)),
                    after: Some(point(5.0, 0.3)),
                },
            ],
            "entity 7 is already there"
        );
        assert_eq!(
            edit.target,
            Some(EditTarget {
                numbers: vec![2, 4, 7],
                component: "Position",
                path: vec![ValueStep::Element(2)],
            })
        );
    }

    #[test]
    fn a_change_outside_a_gesture_is_a_step_of_its_own() {
        let values = [point(1.0, 0.0)];
        let edit = FieldEdit {
            path: vec![ValueStep::Element(0)],
            op: ValueOp::Set(SceneValue::Number(Number::F32(2.0))),
            is_gesture: false,
        };
        assert_eq!(
            field_edit("Position", &values, &selected(vec![3]), edit).target,
            None
        );
    }
}
