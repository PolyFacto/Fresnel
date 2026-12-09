"""Builds Fresnel's test model: a simple animated character, made of primitives, to try the sprite pipeline.

Run by `fresnel_tools test-model <out.blend>` (docs/asset-pipeline.md), which starts Blender as:

    blender --background --factory-startup --python test_model.py -- <out.blend>

The character follows the conventions of the render script: it stands on the origin, faces -Y (Blender's front
view), has one armature, and each action is one animation (`idle`, `walk`). Its parts are rigid, parented to the
armature's bones. Its eyes are emissive, its belt metallic, and its nose points forward, so every layer and every
direction can be checked by eye.
"""

import math
import sys

import bpy
from mathutils import Matrix, Vector

# Frames per second of the animations.
FRAMES_PER_SECOND = 24

# Body proportions, in meters. The character is about 1.8 m high, its feet on the ground (z = 0).
HIP_HEIGHT_M = 0.85
SHOULDER_HEIGHT_M = 1.4
NECK_HEIGHT_M = 1.45
HEAD_CENTER_HEIGHT_M = 1.62
HEAD_RADIUS_M = 0.16
LEG_SPACING_M = 0.12
LEG_RADIUS_M = 0.08
ARM_SPACING_M = 0.29
ARM_RADIUS_M = 0.06
ARM_LENGTH_M = 0.6
TORSO_WIDTH_M = 0.42
TORSO_DEPTH_M = 0.24
BELT_HEIGHT_M = 0.9
BELT_MINOR_RADIUS_M = 0.035
NOSE_RADIUS_M = 0.04
NOSE_LENGTH_M = 0.1
EYE_RADIUS_M = 0.03
EYE_SPACING_M = 0.06
# How far above the head's center the eyes sit, in meters.
EYE_RAISE_M = 0.04

# Materials: base color (linear RGB), roughness, metallic, emission color, emission strength.
TUNIC = ((0.05, 0.12, 0.45), 0.7, 0.0, None, 0.0)
SKIN = ((0.8, 0.55, 0.4), 0.5, 0.0, None, 0.0)
TROUSERS = ((0.08, 0.08, 0.08), 0.8, 0.0, None, 0.0)
GOLD = ((1.0, 0.77, 0.34), 0.3, 1.0, None, 0.0)
GLOW = ((0.0, 0.0, 0.0), 0.5, 0.0, (0.2, 1.0, 0.9), 1.0)

# Idle: the chest breathes, the arms sway a little. Angles in degrees.
IDLE_FRAMES = 24
IDLE_SPINE_LEAN_DEG = 3.0
IDLE_ARM_SWAY_DEG = 4.0

# Walk: one full stride (both legs) per cycle. Angles in degrees, bob in meters.
WALK_FRAMES = 16
WALK_LEG_SWING_DEG = 28.0
WALK_ARM_SWING_DEG = 22.0
WALK_HIP_BOB_M = 0.03

# Keyframes per animation cycle: the start of each quarter.
QUARTERS = 4


def main():
    output = sys.argv[sys.argv.index("--") + 1]
    clear_scene()
    scene = bpy.context.scene
    scene.render.fps = FRAMES_PER_SECOND
    scene.render.fps_base = 1.0
    rig = build_rig()
    build_body(rig)
    animate(rig)
    bpy.ops.wm.save_as_mainfile(filepath=output)
    print(f"fresnel:info:test model written to `{output}`")


def clear_scene():
    for collection in (bpy.data.objects, bpy.data.meshes, bpy.data.materials, bpy.data.actions):
        for item in list(collection):
            collection.remove(item)


def build_rig():
    """The armature: hips at the root, legs below them, spine, head and arms above."""
    armature = bpy.data.armatures.new("rig")
    rig = bpy.data.objects.new("rig", armature)
    bpy.context.scene.collection.objects.link(rig)
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode="EDIT")
    hips = add_bone(armature, "hips", (0, 0, HIP_HEIGHT_M), (0, 0, BELT_HEIGHT_M + BELT_MINOR_RADIUS_M), None)
    spine = add_bone(armature, "spine", hips.tail, (0, 0, NECK_HEIGHT_M), hips)
    add_bone(armature, "head", spine.tail, (0, 0, HEAD_CENTER_HEIGHT_M + HEAD_RADIUS_M), spine)
    for side, sign in (("L", 1), ("R", -1)):
        add_bone(armature, f"leg.{side}", (sign * LEG_SPACING_M, 0, HIP_HEIGHT_M), (sign * LEG_SPACING_M, 0, 0), hips)
        shoulder = (sign * ARM_SPACING_M, 0, SHOULDER_HEIGHT_M)
        hand = (sign * ARM_SPACING_M, 0, SHOULDER_HEIGHT_M - ARM_LENGTH_M)
        add_bone(armature, f"arm.{side}", shoulder, hand, spine)
    bpy.ops.object.mode_set(mode="OBJECT")
    for bone in rig.pose.bones:
        bone.rotation_mode = "XYZ"
    return rig


def add_bone(armature, name, head, tail, parent):
    bone = armature.edit_bones.new(name)
    bone.head = head
    bone.tail = tail
    bone.parent = parent
    return bone


def build_body(rig):
    tunic = make_material("tunic", *TUNIC)
    skin = make_material("skin", *SKIN)
    trousers = make_material("trousers", *TROUSERS)
    gold = make_material("gold", *GOLD)
    glow = make_material("glow", *GLOW)

    torso_height = NECK_HEIGHT_M - HIP_HEIGHT_M
    # An elliptic cylinder: Blender's cylinder is 1 m in radius and 2 m high before scaling.
    bpy.ops.mesh.primitive_cylinder_add(location=(0, 0, HIP_HEIGHT_M + torso_height / 2))
    torso = bpy.context.object
    torso.scale = (TORSO_WIDTH_M / 2, TORSO_DEPTH_M / 2, torso_height / 2)
    attach(torso, "torso", tunic, rig, "spine")

    bpy.ops.mesh.primitive_torus_add(
        location=(0, 0, BELT_HEIGHT_M), major_radius=TORSO_WIDTH_M / 2, minor_radius=BELT_MINOR_RADIUS_M
    )
    belt = bpy.context.object
    # Around the torso: as flat as it is.
    belt.scale = (1, TORSO_DEPTH_M / TORSO_WIDTH_M, 1)
    attach(belt, "belt", gold, rig, "hips")

    head_center = Vector((0, 0, HEAD_CENTER_HEIGHT_M))
    bpy.ops.mesh.primitive_uv_sphere_add(location=head_center, radius=HEAD_RADIUS_M)
    attach(bpy.context.object, "head", skin, rig, "head")

    # A cone lying along -Y: the way the character faces.
    bpy.ops.mesh.primitive_cone_add(
        location=head_center + Vector((0, -HEAD_RADIUS_M, 0)),
        radius1=NOSE_RADIUS_M,
        depth=NOSE_LENGTH_M,
        rotation=(math.radians(90), 0, 0),
    )
    attach(bpy.context.object, "nose", skin, rig, "head")

    for side, sign in (("L", 1), ("R", -1)):
        # On the front of the head's surface.
        eye_depth = math.sqrt(HEAD_RADIUS_M**2 - EYE_SPACING_M**2 - EYE_RAISE_M**2)
        eye = head_center + Vector((sign * EYE_SPACING_M, -eye_depth, EYE_RAISE_M))
        bpy.ops.mesh.primitive_uv_sphere_add(location=eye, radius=EYE_RADIUS_M)
        attach(bpy.context.object, f"eye.{side}", glow, rig, "head")

        bpy.ops.mesh.primitive_cylinder_add(
            location=(sign * LEG_SPACING_M, 0, HIP_HEIGHT_M / 2), radius=LEG_RADIUS_M, depth=HIP_HEIGHT_M
        )
        attach(bpy.context.object, f"leg.{side}", trousers, rig, f"leg.{side}")

        bpy.ops.mesh.primitive_cylinder_add(
            location=(sign * ARM_SPACING_M, 0, SHOULDER_HEIGHT_M - ARM_LENGTH_M / 2),
            radius=ARM_RADIUS_M,
            depth=ARM_LENGTH_M,
        )
        attach(bpy.context.object, f"arm.{side}", skin, rig, f"arm.{side}")


def make_material(name, base_color, roughness, metallic, emission_color, emission_strength):
    material = bpy.data.materials.new(name)
    material.use_nodes = True
    principled = material.node_tree.nodes["Principled BSDF"]
    principled.inputs["Base Color"].default_value = (*base_color, 1)
    principled.inputs["Roughness"].default_value = roughness
    principled.inputs["Metallic"].default_value = metallic
    if emission_color is not None:
        principled.inputs["Emission Color"].default_value = (*emission_color, 1)
        principled.inputs["Emission Strength"].default_value = emission_strength
    return material


def attach(part, name, material, rig, bone_name):
    """Names the part, gives it its material and smooth shading, and parents it to a bone where it stands."""
    part.name = name
    part.data.name = name
    part.data.materials.append(material)
    bpy.ops.object.shade_smooth()
    bone = rig.data.bones[bone_name]
    world = part.matrix_world.copy()
    part.parent = rig
    part.parent_type = "BONE"
    part.parent_bone = bone_name
    # A bone child hangs from the bone's tail: cancel that offset so the part stays where it was built.
    bone_tail = rig.matrix_world @ bone.matrix_local @ Matrix.Translation((0, bone.length, 0))
    part.matrix_parent_inverse = bone_tail.inverted()
    part.matrix_world = world


def animate(rig):
    rig.animation_data_create()
    bones = rig.pose.bones
    key_cycle(rig, "idle", IDLE_FRAMES, {
        (bones["spine"], "rotation_euler", 0): (0, IDLE_SPINE_LEAN_DEG, 0, IDLE_SPINE_LEAN_DEG),
        (bones["arm.L"], "rotation_euler", 1): (0, IDLE_ARM_SWAY_DEG, 0, IDLE_ARM_SWAY_DEG),
        (bones["arm.R"], "rotation_euler", 1): (0, -IDLE_ARM_SWAY_DEG, 0, -IDLE_ARM_SWAY_DEG),
    })
    key_cycle(rig, "walk", WALK_FRAMES, {
        (bones["leg.L"], "rotation_euler", 0): (WALK_LEG_SWING_DEG, 0, -WALK_LEG_SWING_DEG, 0),
        (bones["leg.R"], "rotation_euler", 0): (-WALK_LEG_SWING_DEG, 0, WALK_LEG_SWING_DEG, 0),
        (bones["arm.L"], "rotation_euler", 0): (-WALK_ARM_SWING_DEG, 0, WALK_ARM_SWING_DEG, 0),
        (bones["arm.R"], "rotation_euler", 0): (WALK_ARM_SWING_DEG, 0, -WALK_ARM_SWING_DEG, 0),
        (bones["hips"], "location", 1): (0, WALK_HIP_BOB_M, 0, WALK_HIP_BOB_M),
    })
    rig.animation_data.action = None


def key_cycle(rig, name, frames, channels):
    """One looping action: each channel takes its four values at the start of each quarter of the cycle, and its
    first value again at the end. Rotations are in degrees. A bone's `location` is along its own axes: its Y runs
    along the bone."""
    action = bpy.data.actions.new(name)
    action.use_fake_user = True
    rig.animation_data.action = action
    for pose_bone in rig.pose.bones:
        pose_bone.rotation_euler = (0, 0, 0)
        pose_bone.location = (0, 0, 0)
    first_frame = 1
    for quarter in range(QUARTERS + 1):
        frame = first_frame + quarter * frames // QUARTERS
        for (pose_bone, path, axis), values in channels.items():
            value = values[quarter % QUARTERS]
            vector = getattr(pose_bone, path)
            vector[axis] = math.radians(value) if path == "rotation_euler" else value
            pose_bone.keyframe_insert(path, index=axis, frame=frame)
    # The last key repeats the first: the cycle plays its first `frames` frames, then loops.
    action.use_frame_range = True
    action.frame_start = first_frame
    action.frame_end = first_frame + frames - 1
    action.use_cyclic = True


main()
