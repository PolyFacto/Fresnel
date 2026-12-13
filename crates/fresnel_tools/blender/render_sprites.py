"""Renders a Blender model into Fresnel's enriched sprites: every layer, direction and animation frame.

Run by `fresnel_tools render` (docs/asset-pipeline.md), which reads the game's project settings and starts Blender
as:

    blender --background --factory-startup <model.blend> --python render_sprites.py -- --output <dir>
        --collision-source <file> --shadow-source <file> --camera-elevation-rad <a> --camera-yaw-rad <a>
        --directions <n> --pixels-per-meter <p> --supersampling <s> --shadow <object|collision|screen_space>
        [--model <path from the game's root>] [--decal]

Frames are rendered `s` times larger than the sprite is packed, each rendered pixel one surface: the packer
averages each square of `s` × `s` rendered pixels into one (ADR 0049).

The model follows the conventions of ADR 0037: it stands on the origin (its anchor), faces -Y (Blender's front
view), has at most one armature, and each action of the file is one of its animations, played on that armature.

The output, documented in docs/asset-pipeline.md, is the contract with the packer, whatever tool made it:
`<output>/sprite.ron` describes the sprite, and `<output>/<animation>/<layer>/<direction>_<frame>.png` holds each
layer of each frame. The model's file is never saved: everything changed here only lives in this Blender session.

The model's collided objects are exported into the collision source file (ADR 0056): what is rendered collides,
except the objects of the `Decor` collection; the objects of the `Collision` collection collide and are not
rendered; collections inside them count as part of them. Each collided object gives its triangles as Blender
evaluates them (modifiers and transforms applied), in the model's space, with the material of each slot. The tool
checks and fixes them, and writes the collision file; nothing is exported if nothing collides.

A static model (no animation) casts its shadows as its pack settings say (`--shadow`, ADR 0073): through the mesh
of what it renders and collides, `Decor` casting in screen space (`object`, ADR 0061); through its collision, for
all of it (`collision`); or all in screen space (`screen_space`). The objects casting through a mesh have their
triangles exported into the shadow source file, and the pixels showing what that mesh stands for have no thickness
in the back depth layer, so that they cast no shadow in screen space as well; the tool writes the shadow mesh. Every
object of an animated model casts its shadows in screen space.

A decal's texture (`--decal`, ADR 0081) is a static model, a plane lying at z = 0 around the origin, rendered from
straight above (the tool gives that camera) from one direction: its albedo's alpha is its coverage times its
material's Alpha, graded, while the surface itself renders opaque; nothing of it collides nor casts a shadow.
"""

import json

import argparse
import math
import os
import re
import sys
import time

import bpy
from mathutils import Vector

# The Blender release the script is tested on. Others are refused rather than trusted to give the same images.
SUPPORTED_BLENDER = (4, 5)

# Samples per packed pixel: enough for the ambient occlusion layer to be smooth. Every other layer is exact at one.
# Each rendered pixel takes its share: a packed pixel averages several.
SAMPLES = 64
# Width of the pixel filter, a Gaussian, in rendered pixels: Cycles' smallest. Every sample of a pixel lands near
# its center, so each rendered pixel is wholly the model or wholly empty, and its normal, depth and material are
# those of one surface. The packer averages them, surface by surface (ADR 0049); the engine smooths silhouettes
# after lighting (ADR 0037). Cycles' box filter ignores this width: its samples spread over the whole pixel.
PIXEL_FILTER_WIDTH_PX = 0.01
# Coverage above which a pixel belongs to the model. Only pixels whose center lies within a hundredth of a pixel
# from an edge have another coverage.
COVERAGE_THRESHOLD = 0.5
# How far the ambient occlusion layer looks for occluders, in meters: the scale of a character's creases.
AO_DISTANCE_M = 0.5
# Empty packed pixels around the model's farthest reach, on each side of the image.
PADDING_PX = 1
# Room between the camera and the model's farthest reach, in meters, so that nothing is clipped.
CLIP_MARGIN_M = 1.0

# The scene rendering the back of the model, from the opposite side: its depth pass gives the back depth layer. One
# sample is exact: every sample of a rendered pixel lands at its center, on one surface.
BACK_SCENE = "fresnel_back"
BACK_SAMPLES = 1

# Name of the single animation of a model without one: one frame, at the file's current frame. The engine knows it
# as `PackedSprite::STATIC_ANIMATION` (fresnel_assets).
STATIC_ANIMATION = "static"
# What animation names may hold: they become directory names and the names games use.
ANIMATION_NAME = re.compile(r"[a-z0-9_-]+")
# Name of the description file, in the output directory.
DESCRIPTION_FILE = "sprite.ron"
# Directory the frames are rendered into before being moved to their place, in the output directory.
STAGING_DIRECTORY = ".staging"

# Object types that render geometry.
GEOMETRY_TYPES = {"MESH", "CURVE", "SURFACE", "META", "FONT", "CURVES", "POINTCLOUD", "VOLUME"}
# Object types whose geometry collides: those Blender turns into faces. Hair, point clouds and volumes never do.
COLLIDED_TYPES = {"MESH", "CURVE", "SURFACE", "META", "FONT"}
# The collections marking the exceptions to "what is rendered collides" (ADR 0056), named exactly.
DECOR_COLLECTION = "Decor"
COLLISION_COLLECTION = "Collision"
# The custom property marking the objects whose shadows a mesh casts (ADR 0061), and the render pass (an AOV)
# telling the pixels showing them: 1 there, 0 elsewhere.
SHADOW_MESH_PROPERTY = "fresnel_shadow_mesh"
SHADOW_MESH_AOV = "shadow_mesh"
# The pass's value above which a pixel shows such an object: each rendered pixel is one surface, its mark 0 or 1.
SHADOW_MESH_THRESHOLD = 0.5
# What may cast a static model's shadows, as `ShadowCasting` (fresnel_assets) names them.
SHADOW_BY_OBJECT = "object"
SHADOW_BY_COLLISION = "collision"
SHADOW_IN_SCREEN_SPACE = "screen_space"
# Object types that stay in place while the model turns: they are not part of it.
SCENE_TYPES = {"CAMERA", "LIGHT", "LIGHT_PROBE", "SPEAKER"}

# The material channels read from each Principled BSDF: render pass, AOV type, BSDF input, value without one.
MATERIAL_CHANNELS = (
    ("base_color", "COLOR", "Base Color", (0.8, 0.8, 0.8, 1.0)),
    ("roughness", "VALUE", "Roughness", 0.5),
    ("metallic", "VALUE", "Metallic", 0.0),
)
# A decal's opacity, read from its Principled BSDF's Alpha into a pass of its own, the surface then rendered opaque:
# Cycles' own transparency would let the other passes through to the empty background.
OPACITY_CHANNEL = ("opacity", "VALUE", "Alpha", 1.0)


class RenderError(Exception):
    """A problem with the model or the arguments, reported without a traceback."""


def main():
    started = time.monotonic()
    try:
        check_blender_version()
        args = parse_arguments()
        render(args)
    except RenderError as error:
        report("error", str(error))
        sys.exit(1)
    report("info", f"rendered in {time.monotonic() - started:.0f} s")


def report(level, message):
    """A line `fresnel_tools` forwards to its log, at this level. Blender's own lines only show at debug level."""
    print(f"fresnel:{level}:{message}", flush=True)


def check_blender_version():
    if tuple(bpy.app.version[:2]) != SUPPORTED_BLENDER:
        supported = ".".join(map(str, SUPPORTED_BLENDER))
        raise RenderError(
            f"Blender {bpy.app.version_string} is not supported: the render script is tested on Blender "
            f"{supported} LTS only"
        )


def parse_arguments():
    parser = argparse.ArgumentParser(prog="render_sprites.py")
    parser.add_argument("--output", required=True)
    parser.add_argument("--collision-source", required=True)
    parser.add_argument("--shadow-source", required=True)
    parser.add_argument("--camera-elevation-rad", type=float, required=True)
    parser.add_argument("--camera-yaw-rad", type=float, required=True)
    parser.add_argument("--directions", type=int, required=True)
    parser.add_argument("--pixels-per-meter", type=float, required=True)
    parser.add_argument("--supersampling", type=int, required=True)
    parser.add_argument(
        "--shadow", choices=(SHADOW_BY_OBJECT, SHADOW_BY_COLLISION, SHADOW_IN_SCREEN_SPACE), required=True
    )
    # The model's path from the game's root, which the description carries for the editor; left out when unknown.
    parser.add_argument("--model")
    # The model is a decal's texture (ADR 0081).
    parser.add_argument("--decal", action="store_true")
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :])
    # Blender reads relative paths from the model's directory, Python from the working directory: make them agree.
    args.output = os.path.abspath(args.output)
    args.collision_source = os.path.abspath(args.collision_source)
    args.shadow_source = os.path.abspath(args.shadow_source)
    return args


def render(args):
    if not bpy.data.filepath:
        raise RenderError("no model is open: Blender must be given the model's file")
    scene = bpy.context.scene
    model = model_objects(scene)
    rig = find_rig(model)
    animations = list_animations(rig, scene)
    if args.decal:
        if not is_static(animations):
            raise RenderError("a decal's texture has no animation: remove the file's actions, or its armature")
    else:
        # Before the materials are fixed for rendering: a face without material must be reported, not given one.
        collided = export_collision(model, args.collision_source)
        if is_static(animations):
            export_shadow(model, collided, args)
        elif args.shadow == SHADOW_BY_COLLISION:
            report(
                "warn",
                "an animated model casts its shadows in screen space: its collision would not follow its poses",
            )
    channels = (*MATERIAL_CHANNELS, OPACITY_CHANNEL) if args.decal else MATERIAL_CHANNELS
    fix_materials(model, scene.view_layers[0], channels)
    reach_m = farthest_reach(scene, rig, animations)
    # Packed pixels: the rendered frames are `supersampling` times larger.
    size_px = 2 * (math.ceil(reach_m * args.pixels_per_meter) + PADDING_PX)
    setup_render(scene, size_px, args.supersampling)
    camera_distance_m = reach_m + CLIP_MARGIN_M
    place_camera(scene, args, size_px, camera_distance_m, reach_m)
    turntable = make_turntable(scene, model)
    back = setup_back_scene(scene, [turntable, *model])
    place_back_camera(back, args, size_px, camera_distance_m, reach_m)
    staging = os.path.join(args.output, STAGING_DIRECTORY)
    build_compositor(scene, back, staging, (camera_distance_m, reach_m), args.decal)
    for animation in animations:
        render_animation((scene, back), rig, turntable, animation, args, staging)
    os.rmdir(staging)
    write_description(args, size_px, reach_m, animations, scene)


def model_objects(scene):
    """The objects that make the model: everything in the scene but cameras, lights and the like."""
    return [obj for obj in scene.objects if obj.type not in SCENE_TYPES]


def export_collision(model, path):
    """Writes the collided objects of `model` into the file at `path`, in RON, and hides the objects of the
    `Collision` collection from the render. Writes nothing if nothing collides. Returns the collided objects, sorted
    by name."""
    decor = collection_members(DECOR_COLLECTION)
    collision = collection_members(COLLISION_COLLECTION)
    both = sorted(decor & collision)
    if both:
        names = ", ".join(f"`{name}`" for name in both)
        raise RenderError(
            f"{names}: in both `{DECOR_COLLECTION}` (rendered, not collided) and `{COLLISION_COLLECTION}` "
            "(collided, not rendered): put each object in one of them at most"
        )
    collided = sorted(
        (
            obj
            for obj in model
            if obj.type in COLLIDED_TYPES
            and obj.name not in decor
            and (obj.name in collision or not obj.hide_render)
        ),
        key=lambda obj: obj.name,
    )
    for obj in model:
        if obj.name in collision:
            obj.hide_render = True
    if not collided:
        return []
    depsgraph = bpy.context.evaluated_depsgraph_get()
    lines = [
        "// The collided objects of the model, exported by Fresnel's Blender render script.",
        "CollisionSource(",
        "    objects: [",
    ]
    for obj in collided:
        lines += collided_object(obj.evaluated_get(depsgraph))
    lines += ["    ],", ")", ""]
    write_lines(path, lines)
    return collided


def is_static(animations):
    """Whether the model has no animation: its one frame is its shape whatever the time, which a mesh can cast."""
    return [animation.name for animation in animations] == [STATIC_ANIMATION]


def export_shadow(model, collided, args):
    """Writes the triangles of the objects of the static `model` whose shadows a mesh casts, as `args.shadow` says,
    into the shadow source file, and marks the objects that mesh stands for, for the render pass telling the pixels
    that must cast nothing in screen space. `collided` are the model's collided objects, the `Collision`
    collection's already hidden from the render. Writes nothing if no mesh casts."""
    if args.shadow == SHADOW_IN_SCREEN_SPACE:
        return
    rendered = [obj for obj in collided if not obj.hide_render]
    if args.shadow == SHADOW_BY_OBJECT:
        casting, stood_for = rendered, rendered
    else:
        if not collided:
            raise RenderError(
                f"the pack settings ask for the collision to cast the shadows, but nothing collides: put a stand-in "
                f"in the `{COLLISION_COLLECTION}` collection, or cast them otherwise"
            )
        casting = collided
        stood_for = [obj for obj in model if obj.type in GEOMETRY_TYPES and not obj.hide_render]
    for obj in stood_for:
        obj[SHADOW_MESH_PROPERTY] = 1.0
    write_shadow_source(casting, args.shadow_source)


def write_shadow_source(objects, path):
    """Writes the triangles of `objects` into the file at `path`, in RON. Writes nothing if there are none."""
    if not objects:
        return
    depsgraph = bpy.context.evaluated_depsgraph_get()
    lines = [
        "// The objects of the model whose shadows a mesh casts, exported by Fresnel's Blender render script.",
        "ShadowSource(",
        "    objects: [",
    ]
    for obj in objects:
        evaluated = obj.evaluated_get(depsgraph)
        positions, triangles = evaluated_triangles(evaluated)
        corners = ", ".join(ron_tuple(triangle[:3], as_float=False) for triangle in triangles)
        lines += [
            "        (",
            f"            name: {ron_text(evaluated.name)},",
            f"            positions: [{positions}],",
            f"            triangles: [{corners}],",
            "        ),",
        ]
    lines += ["    ],", ")", ""]
    write_lines(path, lines)


def write_lines(path, lines):
    """Writes `lines` into the file at `path`, each ended by a line feed."""
    with open(path, "w", encoding="utf-8", newline="\n") as file:
        file.write("\n".join(lines))


def collection_members(name):
    """The names of the objects of the collection `name` and of the collections inside it: none if the file has
    no such collection."""
    found = bpy.data.collections.get(name)
    return {obj.name for obj in found.all_objects} if found else set()


def collided_object(evaluated):
    """The lines of the collision source describing the object `evaluated`, as Blender evaluates it: its
    triangles, in the model's space, and its materials by slot."""
    positions, triangles = evaluated_triangles(evaluated)
    triangles = ", ".join(ron_tuple(triangle, as_float=False) for triangle in triangles)
    materials = ", ".join(
        f"Some({ron_text(slot.material.name)})" if slot.material else "None" for slot in evaluated.material_slots
    )
    return [
        "        (",
        f"            name: {ron_text(evaluated.name)},",
        f"            materials: [{materials}],",
        f"            positions: [{positions}],",
        f"            triangles: [{triangles}],",
        "        ),",
    ]


def evaluated_triangles(evaluated):
    """The object `evaluated` as Blender evaluates it (modifiers and transforms applied): its vertices in the
    model's space, as RON tuples joined into one text, and its triangles, each three vertices then the slot of its
    material."""
    mesh = evaluated.to_mesh()
    mesh.calc_loop_triangles()
    matrix = evaluated.matrix_world
    positions = ", ".join(ron_tuple(matrix @ vertex.co) for vertex in mesh.vertices)
    triangles = [(*triangle.vertices, triangle.material_index) for triangle in mesh.loop_triangles]
    evaluated.to_mesh_clear()
    return positions, triangles


def ron_tuple(values, as_float=True):
    """`values` as a RON tuple: floats written exactly (the shortest text reading back as the same number)."""
    return "(" + ", ".join(repr(float(value)) if as_float else str(value) for value in values) + ")"


def ron_text(text):
    """`text` as a RON string."""
    return json.dumps(text, ensure_ascii=False)


def find_rig(model):
    rigs = [obj for obj in model if obj.type == "ARMATURE"]
    if len(rigs) > 1:
        names = ", ".join(f"`{rig.name}`" for rig in rigs)
        raise RenderError(f"the model has {len(rigs)} armatures ({names}): one at most is supported")
    return rigs[0] if rigs else None


class Animation:
    """One animation to render: its name, the action playing it (none for a static model), its first frame and
    its number of frames."""

    def __init__(self, name, action, first_frame, frames):
        self.name = name
        self.action = action
        self.first_frame = first_frame
        self.frames = frames


def list_animations(rig, scene):
    """Each action of the file is an animation of the armature, over the action's frame range. A model without an
    armature or without actions is one static frame."""
    actions = sorted(bpy.data.actions, key=lambda action: action.name) if rig else []
    if not actions:
        return [Animation(STATIC_ANIMATION, None, scene.frame_current, 1)]
    animations = []
    for action in actions:
        if not ANIMATION_NAME.fullmatch(action.name):
            raise RenderError(
                f"action `{action.name}`: animation names may only hold lowercase letters, digits, `_` and `-`"
            )
        start, end = action.frame_range
        first_frame = round(start)
        animations.append(Animation(action.name, action, first_frame, round(end) - first_frame + 1))
    return animations


def play(rig, animation):
    """Puts the armature in this animation, ready to be posed frame by frame. Bones the action does not move stay
    at rest, not where the previous animation left them."""
    if animation.action is None:
        return
    for bone in rig.pose.bones:
        bone.matrix_basis.identity()
    rig.animation_data_create()
    rig.animation_data.action = animation.action
    if rig.animation_data.action_slot is None and animation.action.slots:
        rig.animation_data.action_slot = animation.action.slots[0]


def fix_materials(model, view_layer, channels):
    """Makes every surface write `channels` (its base color, roughness and metallic, and a decal's opacity) to
    render passes (AOVs), from its Principled BSDF. Cycles has no pass for them: its diffuse color pass, for one,
    is black on metal."""
    for name, aov_type, _, _ in channels:
        aov = view_layer.aovs.add()
        aov.name = name
        aov.type = aov_type
    aov = view_layer.aovs.add()
    aov.name = SHADOW_MESH_AOV
    aov.type = "VALUE"
    fallback = None
    materials = set()
    for obj in model:
        if obj.type not in GEOMETRY_TYPES:
            continue
        if not obj.material_slots:
            obj.data.materials.append(None)
        for slot in obj.material_slots:
            if slot.material is None:
                # Its channels take the default values, as Blender renders a surface without material.
                fallback = fallback or bpy.data.materials.new("fresnel_fallback")
                slot.material = fallback
            materials.add(slot.material)
    for material in materials:
        write_material_channels(material, channels)
        write_shadow_mesh_mark(material)


def write_material_channels(material, channels):
    """Makes `material` write `channels` to their render passes. A channel read from the BSDF's Alpha leaves the
    surface opaque: its pass holds the opacity instead."""
    material.use_nodes = True
    tree = material.node_tree
    principled = surface_bsdf(material)
    if principled is None:
        report("warn", f"material `{material.name}` has no Principled BSDF: its layers take default values")
    for name, aov_type, socket, default in channels:
        output = tree.nodes.new("ShaderNodeOutputAOV")
        output.aov_name = name
        target = output.inputs["Color" if aov_type == "COLOR" else "Value"]
        source = principled.inputs[socket] if principled else None
        if source is not None and source.is_linked:
            tree.links.new(source.links[0].from_socket, target)
        else:
            target.default_value = source.default_value if source is not None else default
    opacity_socket = OPACITY_CHANNEL[2]
    if principled is not None and any(socket == opacity_socket for _, _, socket, _ in channels):
        alpha = principled.inputs[opacity_socket]
        for link in list(alpha.links):
            tree.links.remove(link)
        alpha.default_value = 1.0


def write_shadow_mesh_mark(material):
    """Makes `material` write, into the render pass telling the pixels whose shadows a mesh casts, its object's
    mark: 1 on the objects `export_shadow` marked, 0 on the others, which lack the property."""
    tree = material.node_tree
    mark = tree.nodes.new("ShaderNodeAttribute")
    mark.attribute_type = "OBJECT"
    mark.attribute_name = SHADOW_MESH_PROPERTY
    output = tree.nodes.new("ShaderNodeOutputAOV")
    output.aov_name = SHADOW_MESH_AOV
    tree.links.new(mark.outputs["Fac"], output.inputs["Value"])


def surface_bsdf(material):
    """The Principled BSDF plugged into the material's output, if that is what its surface is."""
    output = material.node_tree.get_output_node("CYCLES")
    if output is None or not output.inputs["Surface"].is_linked:
        return None
    node = output.inputs["Surface"].links[0].from_node
    return node if node.type == "BSDF_PRINCIPLED" else None


def farthest_reach(scene, rig, animations):
    """How far the rendered geometry reaches from the anchor, in meters, over every frame of every animation.
    Whatever the direction, it fits in an image twice as wide centered on the anchor, and its depth lies within
    that distance of the anchor's. Objects hidden in the viewport are counted: they render all the same."""
    reach = 0.0
    for animation in animations:
        play(rig, animation)
        for frame in range(animation.first_frame, animation.first_frame + animation.frames):
            scene.frame_set(frame)
            for evaluated in bpy.context.evaluated_depsgraph_get().objects:
                if evaluated.type not in GEOMETRY_TYPES or evaluated.original.hide_render:
                    continue
                for corner in evaluated.bound_box:
                    reach = max(reach, (evaluated.matrix_world @ Vector(corner)).length)
    if reach == 0.0:
        raise RenderError("the model has no geometry to render")
    return reach


def setup_render(scene, size_px, supersampling):
    """Cycles' settings for frames of `size_px` packed pixels, rendered `supersampling` times larger."""
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = max(1, SAMPLES // supersampling**2)
    scene.cycles.use_adaptive_sampling = False
    scene.cycles.use_denoising = False
    scene.cycles.pixel_filter_type = "GAUSSIAN"
    scene.cycles.filter_width = PIXEL_FILTER_WIDTH_PX
    # The layers are passes of the first hit: light bouncing around adds nothing to them.
    scene.cycles.max_bounces = 0
    scene.render.film_transparent = True
    scene.render.use_persistent_data = True
    scene.render.resolution_x = size_px * supersampling
    scene.render.resolution_y = size_px * supersampling
    scene.render.resolution_percentage = 100
    # No metadata in the images (date, render time, the model's full path): a model rendered again gives the same
    # files, and they reveal nothing of the machine they were rendered on.
    for setting in dir(scene.render):
        if setting.startswith("use_stamp"):
            setattr(scene.render, setting, False)
    # Color layers are written in sRGB as they are, without any look or tone mapping.
    scene.view_settings.view_transform = "Standard"
    scene.view_settings.look = "None"
    scene.view_settings.exposure = 0.0
    scene.view_settings.gamma = 1.0
    scene.display_settings.display_device = "sRGB"
    # No dithering of the 8-bit layers: Blender's adds a level of noise to a pixel in ten, which the engine shows,
    # most of all in the emission layer, where a black surface would sparkle in the dark. The engine dithers its own
    # output (ADR 0045).
    scene.render.dither_intensity = 0.0
    if scene.world is None:
        scene.world = bpy.data.worlds.new("fresnel_world")
    scene.world.light_settings.distance = AO_DISTANCE_M
    view_layer = scene.view_layers[0]
    view_layer.use_pass_z = True
    view_layer.use_pass_normal = True
    view_layer.use_pass_emit = True
    view_layer.use_pass_ambient_occlusion = True


def setup_back_scene(scene, objects):
    """A scene showing `objects` (the model and its turntable, shared with `scene`: posed and turned with it), whose
    depth pass gives the back of the model. Rendered with `scene`, since `scene`'s compositor reads it."""
    back = bpy.data.scenes.new(BACK_SCENE)
    for obj in objects:
        back.collection.objects.link(obj)
    back.render.engine = "CYCLES"
    back.cycles.device = "CPU"
    back.cycles.samples = BACK_SAMPLES
    back.cycles.use_adaptive_sampling = False
    back.cycles.use_denoising = False
    back.cycles.pixel_filter_type = "GAUSSIAN"
    back.cycles.filter_width = PIXEL_FILTER_WIDTH_PX
    back.cycles.max_bounces = 0
    back.render.film_transparent = True
    back.render.resolution_x = scene.render.resolution_x
    back.render.resolution_y = scene.render.resolution_y
    back.render.resolution_percentage = 100
    view_layer = back.view_layers[0]
    view_layer.use_pass_z = True
    # Every surface opaque, whatever its material: only where it stands matters.
    view_layer.material_override = bpy.data.materials.new("fresnel_back_surface")
    return back


def place_camera(scene, args, size_px, distance_m, reach_m):
    """An orthographic camera at the project's angle, looking at the anchor from `distance_m` away, framing
    `size_px` packed pixels at the project's pixels per meter, however many pixels render them. Its axes are the
    engine's (fresnel_render's `CameraAngle`): yaw is a compass heading, 0 facing +Y and π/2 facing +X."""
    add_camera(scene, args.camera_elevation_rad, args.camera_yaw_rad, args, size_px, distance_m, reach_m)


def place_back_camera(back, args, size_px, distance_m, reach_m):
    """The camera of the back scene: as the main one, on the other side of the anchor, facing it. It sees the same
    up as the main camera, and the right turned to the left: its image is the main one's mirrored left to right.
    The first surface it sees at a pixel is the farthest one along the main camera's view there."""
    add_camera(back, -args.camera_elevation_rad, args.camera_yaw_rad + math.pi, args, size_px, distance_m, reach_m)


def add_camera(scene, elevation, yaw, args, size_px, distance_m, reach_m):
    """The camera of `scene`, looking at the anchor from `distance_m` away, `elevation` above the horizon, towards
    the compass heading `yaw`, framing `size_px` packed pixels."""
    camera = bpy.data.objects.new(f"{scene.name}_camera", bpy.data.cameras.new(f"{scene.name}_camera"))
    scene.collection.objects.link(camera)
    camera.data.type = "ORTHO"
    camera.data.ortho_scale = size_px / args.pixels_per_meter
    camera.data.clip_start = CLIP_MARGIN_M / 2
    camera.data.clip_end = distance_m + reach_m + CLIP_MARGIN_M
    forward = Vector((math.sin(yaw) * math.cos(elevation), math.cos(yaw) * math.cos(elevation), -math.sin(elevation)))
    camera.location = -distance_m * forward
    # A camera without rotation looks down -Z. Tilting it by π/2 - elevation around X looks along +Y, that far
    # down; turning it by -yaw around Z then faces the heading.
    camera.rotation_euler = (math.pi / 2 - elevation, 0.0, -yaw)
    scene.camera = camera


def build_compositor(scene, back, staging, distances_m, is_decal):
    """Turns the render passes, those of `scene` and the depth of `back`, into the layers, written by one file
    output into `staging`, one file per layer named `<layer>_<frame>.png`. `distances_m` are the camera's distance
    from the anchor and the model's reach; a decal's albedo is as transparent as its opacity pass says."""
    camera_distance_m, reach_m = distances_m
    scene.use_nodes = True
    tree = scene.node_tree
    tree.nodes.clear()
    passes = tree.nodes.new("CompositorNodeRLayers")
    output = tree.nodes.new("CompositorNodeOutputFile")
    output.base_path = staging
    output.file_slots.clear()
    layers = Compositor(tree, passes, output)

    coverage = layers.math("GREATER_THAN", passes.outputs["Alpha"], COVERAGE_THRESHOLD)
    if is_decal:
        coverage = layers.math("MULTIPLY", coverage, layers.surface(OPACITY_CHANNEL[0]))
    albedo = tree.nodes.new("CompositorNodeSetAlpha")
    albedo.mode = "REPLACE_ALPHA"
    tree.links.new(layers.surface("base_color"), albedo.inputs["Image"])
    tree.links.new(coverage, albedo.inputs["Alpha"])
    layers.write("albedo", albedo.outputs[0], "RGBA", "8", is_color=True)

    # World-space normals, from [-1, 1] to [0, 1].
    halved = layers.mix("MULTIPLY", layers.surface("Normal"), 0.5)
    layers.write("normal", layers.mix("ADD", halved, 0.5), "RGB", "16", is_color=False)

    # Depth along the view, from the anchor's: 0 is `reach_m` nearer the camera, 1 is `reach_m` farther. Cycles
    # takes it from a pixel's first sample, not their average: it needs no division by the coverage.
    near_m, far_m = camera_distance_m - reach_m, camera_distance_m + reach_m
    depth = layers.depth_range(passes.outputs["Depth"], near_m, far_m)
    layers.write("depth", depth, "BW", "16", is_color=False)

    # The farthest surface of the model along the view at each pixel, mapped as the depth: the back camera stands
    # as far on the other side, so the nearest it sees is the farthest the main one would. Hollow things (a bowl,
    # a cart) count as filled from their front to their back. The back camera's image is mirrored. Where it sees
    # nothing, the back is the front: no thickness. Neither where the front shows an object whose shadows a mesh
    # casts (ADR 0061): those pixels cast none in screen space.
    back_passes = tree.nodes.new("CompositorNodeRLayers")
    back_passes.scene = back
    back_depth = layers.depth_range(layers.mirror(back_passes.outputs["Depth"]), far_m, near_m)
    has_back = layers.math("GREATER_THAN", layers.mirror(back_passes.outputs["Alpha"]), COVERAGE_THRESHOLD)
    in_screen = layers.math("LESS_THAN", layers.surface(SHADOW_MESH_AOV), SHADOW_MESH_THRESHOLD)
    casts_in_screen = layers.math("MULTIPLY", has_back, in_screen)
    behind = layers.math("MULTIPLY", layers.math("SUBTRACT", back_depth, depth), casts_in_screen)
    layers.write("back_depth", layers.math("ADD", depth, behind), "BW", "16", is_color=False)

    # glTF's packing: occlusion, roughness, metallic.
    orm = tree.nodes.new("CompositorNodeCombineColor")
    orm.mode = "RGB"
    tree.links.new(layers.surface("AO"), orm.inputs["Red"])
    tree.links.new(layers.surface("roughness"), orm.inputs["Green"])
    tree.links.new(layers.surface("metallic"), orm.inputs["Blue"])
    layers.write("orm", orm.outputs[0], "RGB", "8", is_color=False)

    layers.write("emission", layers.surface("Emit"), "RGB", "8", is_color=True)


class Compositor:
    """Builds the compositor's nodes: the few operations the layers need, and their file slots."""

    def __init__(self, tree, passes, output):
        self.tree = tree
        self.passes = passes
        self.output = output

    def surface(self, name):
        """A render pass, as the surface alone gives it. Cycles averages a pass over every sample of a pixel,
        empty ones included: on the few pixels the model only partly covers, dividing by the coverage takes the
        empty samples out."""
        socket = self.passes.outputs[name]
        alpha = self.passes.outputs["Alpha"]
        if socket.type == "VALUE":
            return self.math("DIVIDE", socket, alpha)
        return self.mix("DIVIDE", socket, alpha)

    def depth_range(self, distance, zero_m, one_m):
        """A depth pass's distance from its camera, mapped from `zero_m` (0) to `one_m` (1)."""
        node = self.tree.nodes.new("CompositorNodeMapRange")
        node.use_clamp = True
        self.tree.links.new(distance, node.inputs["Value"])
        node.inputs["From Min"].default_value = zero_m
        node.inputs["From Max"].default_value = one_m
        node.inputs["To Min"].default_value = 0.0
        node.inputs["To Max"].default_value = 1.0
        return node.outputs[0]

    def mirror(self, socket):
        """`socket`'s image mirrored left to right."""
        node = self.tree.nodes.new("CompositorNodeFlip")
        node.axis = "X"
        self.tree.links.new(socket, node.inputs["Image"])
        return node.outputs[0]

    def math(self, operation, value, operand):
        """A math operation on values: `operand` is a socket or a number."""
        node = self.tree.nodes.new("CompositorNodeMath")
        node.operation = operation
        self.tree.links.new(value, node.inputs[0])
        self.feed(node.inputs[1], operand)
        return node.outputs[0]

    def mix(self, blend_type, color, operand):
        """A color operation, channel by channel: `operand` is a socket or a number, taken as a gray."""
        node = self.tree.nodes.new("CompositorNodeMixRGB")
        node.blend_type = blend_type
        self.tree.links.new(color, node.inputs[1])
        self.feed(node.inputs[2], operand)
        return node.outputs[0]

    def feed(self, socket, operand):
        if isinstance(operand, bpy.types.NodeSocket):
            self.tree.links.new(operand, socket)
        elif socket.type == "RGBA":
            socket.default_value = (operand, operand, operand, 1.0)
        else:
            socket.default_value = operand

    def write(self, layer, socket, color_mode, color_depth, is_color):
        """A PNG file per frame for this layer. Color layers are sRGB; data layers keep their values as they are."""
        self.output.file_slots.new(f"{layer}_")
        slot = self.output.file_slots[-1]
        slot.use_node_format = False
        image = slot.format
        image.file_format = "PNG"
        image.color_mode = color_mode
        image.color_depth = color_depth
        image.compression = 100
        if not is_color:
            image.color_management = "OVERRIDE"
            image.view_settings.view_transform = "Raw"
        self.tree.links.new(socket, self.output.inputs[-1])


def make_turntable(scene, model):
    """An empty at the anchor holding the model, turned to face each direction."""
    turntable = bpy.data.objects.new("fresnel_turntable", None)
    scene.collection.objects.link(turntable)
    for obj in model:
        if obj.parent is None:
            obj.parent = turntable
    return turntable


def face(turntable, direction, directions):
    """Turns the model, which faces -Y, to face direction `direction`: the compass heading
    `direction * 2π / directions`, 0 facing +Y and π/2 facing +X, like the camera's yaw."""
    heading = direction * 2 * math.pi / directions
    # Turning by an angle counterclockwise lowers the heading by as much: -Y is heading π.
    turntable.rotation_euler = (0.0, 0.0, math.pi - heading)


def render_animation(scenes, rig, turntable, animation, args, staging):
    """Renders every frame of `animation` from every direction. `scenes` are the main scene and the back one, set
    to each frame together."""
    scene, back = scenes
    play(rig, animation)
    for direction in range(args.directions):
        report("info", f"{animation.name}: direction {direction + 1}/{args.directions}, {animation.frames} frame(s)")
        face(turntable, direction, args.directions)
        for frame in range(animation.frames):
            scene.frame_set(animation.first_frame + frame)
            back.frame_set(animation.first_frame + frame)
            bpy.ops.render.render()
            move_layers(staging, args.output, animation.name, direction, frame)


def move_layers(staging, output, animation, direction, frame):
    """Moves the layers just rendered from the staging directory to `<animation>/<layer>/<direction>_<frame>.png`."""
    for file_name in os.listdir(staging):
        layer = file_name.rsplit("_", 1)[0]
        directory = os.path.join(output, animation, layer)
        os.makedirs(directory, exist_ok=True)
        os.replace(os.path.join(staging, file_name), os.path.join(directory, f"{direction:02}_{frame:03}.png"))


def write_description(args, size_px, reach_m, animations, scene):
    """The description file: what the packer needs to read the frames (docs/asset-pipeline.md). `size_px` is in
    packed pixels; the description gives the frames' size as rendered."""
    frames_per_second = scene.render.fps / scene.render.fps_base
    rendered_px = size_px * args.supersampling
    anchor_px = rendered_px // 2
    lines = [
        f"// Rendered from `{os.path.basename(bpy.data.filepath)}` by Fresnel's Blender render script.",
        "RenderedSprite(",
        f"    size_px: ({rendered_px}, {rendered_px}),",
        f"    anchor_px: ({anchor_px}, {anchor_px}),",
        f"    supersampling: {args.supersampling},",
        f"    depth_range_m: ({-reach_m!r}, {reach_m!r}),",
        f"    directions: {args.directions},",
        f"    shadow: {args.shadow},",
    ]
    if args.decal:
        lines.append("    decal: true,")
    if args.model is not None:
        lines.append(f"    model: {json.dumps(args.model)},")
    lines += [
        "    animations: [",
    ]
    for animation in animations:
        lines.append(
            f'        (name: "{animation.name}", frames: {animation.frames}, '
            f"frames_per_second: {float(frames_per_second)!r}),"
        )
    lines += ["    ],", ")", ""]
    with open(os.path.join(args.output, DESCRIPTION_FILE), "w", encoding="utf-8", newline="\n") as file:
        file.write("\n".join(lines))


main()
