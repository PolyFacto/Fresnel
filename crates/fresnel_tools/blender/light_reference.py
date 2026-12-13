"""Renders, in Blender, what a light test capture shows in Fresnel: the same models at the same places, through the
same isometric camera, under the same lights converted to Blender's units, with Cycles and direct light only, at the
same exposure, graded as the volumes graded it, through AgX (docs/architecture/rendering.md#light-test).

Run by `fresnel_tools light-reference` (docs/asset-pipeline.md), which starts Blender as:

    blender --background --factory-startup --python light_reference.py -- <models directory> <capture>...

Each capture is a directory the light test demo wrote: `shot.json` describes the view, and the script writes
`blender.png` beside its `fresnel.png`, the same size. A model named `ball` in the description is the Blender file
`<models directory>/ball.blend`, the one its sprite was rendered from.

Units (ADR 0078): Blender's watts are taken at 683 lumens each, the luminous efficacy of the light the eye sees best,
which Blender's documentation uses. A point light of `lm` lumens has `lm / 683` W, a spot light too (ADR 0079: its
cone masks the light of the bulb, as Blender's, its *Spot Size* and *Blend* Fresnel's `cone_angle` and
`cone_blend`); an area light of `lm` a rectangle of `lm / 683` W, *Normalize* on (ADR 0079: its power is the
whole rectangle's, its luminance `lm / (π × width × height)`), *Spread* 180°, unseen by the camera, its width along
Fresnel's `right` and lit along its `aim`; a directional light of `lux` a
strength of `lux / 683` W/m²; the ambient light's sky (and ground) a radiance of `lux / (π × 683)` times its color,
the radiance of a uniform hemisphere lighting a surface facing it with `lux`; emission of `nits` cd/m² a strength of
`nits / 683` times what the model's materials set. A pixel's value in Blender, times 683, is then Fresnel's luminance
in cd/m², and Fresnel's exposure `1 / (1.2 × 2^EV100)` is Blender's `log2(683 / 1.2) - EV100`.

The grading is the compositor's, before the view transform, in Fresnel's order (ADR 0080): an *Exposure* node (the
exposure above, the view's own left at 0, so that the grading sees what Fresnel's sees), a *Color Balance* node in
*White Point* mode (Fresnel's `temperature_k` and `tint`), one in *Lift/Gamma/Gain* mode (its six inputs, Fresnel's
fields of the same names), then the saturation, an *RGB to BW* node mixed with the image by Fresnel's `saturation`.
Fresnel's vignette and film grain have no node: Blender renders without them.

As in Fresnel: point and spot lights are points (no radius, no soft falloff), no light bounces (Fresnel has no global
illumination), the model's own `Collision` collection is not rendered, and the floor hides neither the world's ground
from what stands on it nor any light from itself (`FLOOR_MODELS`). Unlike Fresnel, by design: what glows lights what
is around it, the sky is hidden by what stands around a surface, not only by the model's own ambient occlusion, and
every surface is seen as it is, not as a sprite rendered from one of a few directions; an area light's shadows
soften away from what casts them, where Fresnel casts them from its center.
"""

import json
import math
import os
import sys

import bpy
from mathutils import Matrix, Vector

# The Blender release the script is tested on, as the render script's.
SUPPORTED_BLENDER = (4, 5)

# Lumens per watt: the luminous efficacy of 555 nm light, the eye's most sensitive.
LUMENS_PER_WATT = 683.0
# Fresnel's exposure: `1 / (EXPOSURE_CALIBRATION × 2^EV100)` turns luminance into what is shown.
EXPOSURE_CALIBRATION = 1.2

# Samples per pixel, then denoised: the direct light of a few small lights converges fast.
SAMPLES = 128
# Room between the camera and the target, in meters: everything in view stands between.
CAMERA_DISTANCE_M = 100.0
CLIP_MARGIN_M = 1.0

# The models of the floor: the test scene's ground tile. The camera sees them, no other ray does: tiles reach under
# their neighbors (the same stone in both), which would shadow each other along every seam; and Fresnel's ambient
# light lights from the ground below the horizon as well as from the sky, standing for what the floor sends back,
# which a render of direct light only cannot give: through the floor, the world's ground gives it back.
FLOOR_MODELS = {"ground"}

# The collection whose objects collide and are not rendered (ADR 0056), as the render script names it.
COLLISION_COLLECTION = "Collision"
# Object types that are not part of a model: the model file's own camera and lights.
SCENE_TYPES = {"CAMERA", "LIGHT", "LIGHT_PROBE", "SPEAKER"}

# GPU backends tried, in order, before the CPU.
GPU_BACKENDS = ("OPTIX", "CUDA", "HIP", "ONEAPI")

# The files of a capture.
DESCRIPTION_FILE = "shot.json"
REFERENCE_FILE = "blender.png"


class ReferenceError(Exception):
    """A problem with a capture or a model, reported without a traceback."""


def main():
    arguments = sys.argv[sys.argv.index("--") + 1 :]
    models, captures = arguments[0], arguments[1:]
    try:
        check_blender_version()
        for capture in captures:
            render_capture(models, capture)
    except ReferenceError as error:
        report("error", str(error))
        sys.exit(1)


def report(level, message):
    """A line `fresnel_tools` forwards to its log, at this level."""
    print(f"fresnel:{level}:{message}", flush=True)


def check_blender_version():
    if tuple(bpy.app.version[:2]) != SUPPORTED_BLENDER:
        supported = ".".join(map(str, SUPPORTED_BLENDER))
        raise ReferenceError(f"Blender {bpy.app.version_string} is not supported: the light reference is tested on "
                             f"Blender {supported} LTS only")


def render_capture(models, capture):
    with open(os.path.join(capture, DESCRIPTION_FILE), encoding="utf-8") as file:
        shot = json.load(file)
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    setup_render(scene, shot)
    place_camera(scene, shot)
    light(scene, shot)
    for sprite, collection in zip(shot["sprites"], load_models(models, shot["sprites"])):
        place(scene, sprite, collection, shot["sprite_directions"])
    scene.render.filepath = os.path.abspath(os.path.join(capture, REFERENCE_FILE))
    bpy.ops.render.render(write_still=True)
    report("info", f"rendered `{scene.render.filepath}`")


def setup_render(scene, shot):
    width, height = shot["size_px"]
    scene.render.engine = "CYCLES"
    use_gpu(scene)
    scene.cycles.samples = SAMPLES
    scene.cycles.use_denoising = True
    # Direct light only: no bounce of any kind.
    for bounces in ("max_bounces", "diffuse_bounces", "glossy_bounces", "transmission_bounces", "volume_bounces",
                    "transparent_max_bounces"):
        setattr(scene.cycles, bounces, 0)
    scene.cycles.caustics_reflective = False
    scene.cycles.caustics_refractive = False
    scene.render.resolution_x = width
    scene.render.resolution_y = height
    scene.render.resolution_percentage = 100
    scene.display_settings.display_device = "sRGB"
    scene.view_settings.view_transform = "AgX"
    scene.view_settings.look = "None"
    scene.view_settings.gamma = 1.0
    scene.view_settings.exposure = 0.0
    grade(scene, math.log2(LUMENS_PER_WATT / EXPOSURE_CALIBRATION) - shot["exposure_ev100"], shot["grading"])
    if shot["tonemapping"] != "AgX":
        report("warn", f"Fresnel used {shot['tonemapping']}: Blender renders through AgX, which it has")
    if shot["bloom_intensity"] > 0:
        report("warn", "Fresnel's bloom was on: Blender renders without it")
    for effect in ("vignette", "film_grain"):
        if shot["grading"][effect] > 0:
            report("warn", f"Fresnel's {effect.replace('_', ' ')} was on: Blender renders without it")
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"
    scene.render.image_settings.color_depth = "8"


def grade(scene, exposure, grading):
    """The compositor's chain: the render, exposed by `exposure` stops, graded as `grading` says, Fresnel's order."""
    scene.use_nodes = True
    tree = scene.node_tree
    tree.nodes.clear()
    image = tree.nodes.new("CompositorNodeRLayers").outputs["Image"]

    def node(kind, inputs, **settings):
        new = tree.nodes.new(kind)
        for name, value in settings.items():
            setattr(new, name, value)
        for name, value in inputs.items():
            new.inputs[name].default_value = value
        return new

    exposed = node("CompositorNodeExposure", {"Exposure": exposure})
    tree.links.new(image, exposed.inputs["Image"])
    white_point = node("CompositorNodeColorBalance",
                       {"Input Temperature": grading["temperature_k"], "Input Tint": grading["tint"]},
                       correction_method="WHITEPOINT")
    tree.links.new(exposed.outputs["Image"], white_point.inputs["Image"])
    balance = node("CompositorNodeColorBalance", {
        "Base Lift": grading["lift_base"], "Color Lift": (*grading["lift_color"], 1.0),
        "Base Gamma": grading["gamma_base"], "Color Gamma": (*grading["gamma_color"], 1.0),
        "Base Gain": grading["gain_base"], "Color Gain": (*grading["gain_color"], 1.0),
    }, correction_method="LIFT_GAMMA_GAIN")
    tree.links.new(white_point.outputs["Image"], balance.inputs["Image"])
    grey = tree.nodes.new("CompositorNodeRGBToBW")
    tree.links.new(balance.outputs["Image"], grey.inputs["Image"])
    # Mixed from the grey towards the image: past 1, beyond it, the colors richer.
    saturated = node("CompositorNodeMixRGB", {"Fac": grading["saturation"]}, blend_type="MIX", use_clamp=False)
    tree.links.new(grey.outputs["Val"], saturated.inputs[1])
    tree.links.new(balance.outputs["Image"], saturated.inputs[2])
    composite = tree.nodes.new("CompositorNodeComposite")
    tree.links.new(saturated.outputs["Image"], composite.inputs["Image"])


def use_gpu(scene):
    """Renders on the first GPU Cycles finds, else on the CPU."""
    preferences = bpy.context.preferences.addons["cycles"].preferences
    for backend in GPU_BACKENDS:
        try:
            preferences.compute_device_type = backend
        except TypeError:
            continue
        preferences.get_devices()
        devices = [device for device in preferences.devices if device.type == backend]
        if devices:
            for device in devices:
                device.use = True
            scene.cycles.device = "GPU"
            return
    scene.cycles.device = "CPU"


def place_camera(scene, shot):
    """An orthographic camera as Fresnel's: looking at the target from `elevation` above the horizon, towards the
    compass heading `yaw`, showing `view_height_m` meters of the world across the image's height."""
    view = shot["camera"]
    width, height = shot["size_px"]
    camera = bpy.data.objects.new("camera", bpy.data.cameras.new("camera"))
    scene.collection.objects.link(camera)
    camera.data.type = "ORTHO"
    # Blender's orthographic scale spans the image's larger side.
    camera.data.ortho_scale = view["view_height_m"] * max(width, height) / height
    camera.data.clip_start = CLIP_MARGIN_M
    camera.data.clip_end = 2 * CAMERA_DISTANCE_M
    elevation, yaw = view["elevation_rad"], view["yaw_rad"]
    forward = Vector((math.sin(yaw) * math.cos(elevation), math.cos(yaw) * math.cos(elevation), -math.sin(elevation)))
    camera.location = Vector(view["target"]) - CAMERA_DISTANCE_M * forward
    # As the render script's camera: without rotation it looks down -Z.
    camera.rotation_euler = (math.pi / 2 - elevation, 0.0, -yaw)
    scene.camera = camera


def light(scene, shot):
    """The world as the ambient light, the directional light, the point, spot and area lights, in Blender's units."""
    world(scene, shot["ambient"])
    sun = shot["sun"]
    if sun is not None:
        data = bpy.data.lights.new("sun", "SUN")
        data.energy = sun["illuminance_lux"] / LUMENS_PER_WATT
        data.color = sun["color"]
        obj = bpy.data.objects.new("sun", data)
        # A sun shines along its -Z: its +Z towards where it stands.
        obj.rotation_euler = Vector(sun["direction"]).to_track_quat("Z", "Y").to_euler()
        scene.collection.objects.link(obj)
    for index, point in enumerate(shot["points"]):
        bulb(scene, f"point_{index}", "POINT", point)
    for index, spot in enumerate(shot.get("spots", [])):
        obj = bulb(scene, f"spot_{index}", "SPOT", spot)
        obj.data.spot_size = spot["cone_angle_rad"]
        obj.data.spot_blend = spot["cone_blend"]
        # A spot shines along its -Z.
        obj.rotation_euler = Vector(spot["aim"]).to_track_quat("-Z", "Y").to_euler()
    for index, area in enumerate(shot.get("areas", [])):
        panel(scene, f"area_{index}", area)


def bulb(scene, name, kind, light):
    """A light of `kind` ("POINT" or "SPOT") at a point, of Fresnel's `light`, linked to `scene`: its object."""
    # Cycles' lights have no range: what Fresnel fades out at `range_m`, Blender lights.
    data = bpy.data.lights.new(name, kind)
    data.energy = light["intensity_lm"] / LUMENS_PER_WATT
    data.color = light["color"]
    data.shadow_soft_size = 0.0
    data.use_soft_falloff = False
    obj = bpy.data.objects.new(name, data)
    obj.location = light["position"]
    scene.collection.objects.link(obj)
    return obj


def panel(scene, name, light):
    """A rectangle lit on one side, of Fresnel's area `light`, linked to `scene`: its object."""
    # Cycles' lights have no range: what Fresnel fades out at `range_m`, Blender lights.
    data = bpy.data.lights.new(name, "AREA")
    data.energy = light["intensity_lm"] / LUMENS_PER_WATT
    data.color = light["color"]
    data.normalize = True
    data.spread = math.pi
    data.shape = "RECTANGLE"
    data.size = light["width_m"]
    data.size_y = light["height_m"]
    obj = bpy.data.objects.new(name, data)
    obj.location = light["position"]
    # An area light shines along its -Z, its width along its X.
    right = Vector(light["right"])
    z = -Vector(light["aim"])
    obj.rotation_euler = Matrix((right, z.cross(right), z)).transposed().to_euler()
    obj.visible_camera = False
    scene.collection.objects.link(obj)
    return obj


def world(scene, ambient):
    """The ambient light: a sky above the horizon and a ground below, each of uniform radiance; black without one."""
    scene.world = bpy.data.worlds.new("ambient")
    scene.world.use_nodes = True
    nodes, links = scene.world.node_tree.nodes, scene.world.node_tree.links
    background = nodes["Background"]
    if ambient is None:
        background.inputs["Strength"].default_value = 0.0
        return
    background.inputs["Strength"].default_value = ambient["illuminance_lux"] / (math.pi * LUMENS_PER_WATT)
    coordinates = nodes.new("ShaderNodeTexCoord")
    axes = nodes.new("ShaderNodeSeparateXYZ")
    above = nodes.new("ShaderNodeMath")
    above.operation = "GREATER_THAN"
    above.inputs[1].default_value = 0.0
    mix = nodes.new("ShaderNodeMix")
    mix.data_type = "RGBA"
    mix.inputs["A"].default_value = (*ambient["ground"], 1.0)
    mix.inputs["B"].default_value = (*ambient["sky"], 1.0)
    links.new(coordinates.outputs["Generated"], axes.inputs[0])
    links.new(axes.outputs["Z"], above.inputs[0])
    links.new(above.outputs[0], mix.inputs["Factor"])
    links.new(mix.outputs["Result"], background.inputs["Color"])


def load_models(models, sprites):
    """The collection of each sprite's model, each model loaded once from its Blender file, kept out of the scene:
    the sprites show it as instances. Its emission is scaled to the first of its sprites' brightness."""
    loaded = {}
    collections = []
    for sprite in sprites:
        name = sprite["model"]
        if name not in loaded:
            loaded[name] = load_model(models, name)
            if name in FLOOR_MODELS:
                seen_by_the_camera_alone(loaded[name]["collection"])
            scale_emission(loaded[name], sprite["emission_nits"] / LUMENS_PER_WATT)
        elif sprite["emission_nits"] != loaded[name]["nits"]:
            report("warn", f"`{name}` glows at several brightnesses: Blender uses its first, "
                           f"{loaded[name]['nits']} cd/m²")
        loaded[name].setdefault("nits", sprite["emission_nits"])
        collections.append(loaded[name]["collection"])
    return collections


def load_model(models, name):
    path = os.path.abspath(os.path.join(models, f"{name}.blend"))
    if not os.path.isfile(path):
        raise ReferenceError(f"the model `{name}` has no Blender file `{path}`")
    with bpy.data.libraries.load(path, link=False) as (source, target):
        target.objects = source.objects
        target.collections = source.collections
    hidden = set()
    for collection in target.collections:
        if collection is not None and collection.name.split(".")[0] == COLLISION_COLLECTION:
            hidden.update(collection.all_objects)
    model = bpy.data.collections.new(f"model_{name}")
    for obj in target.objects:
        if obj is not None and obj.type not in SCENE_TYPES and obj not in hidden:
            model.objects.link(obj)
    return {"collection": model}


def seen_by_the_camera_alone(collection):
    """Hides the objects of `collection` from every ray but the camera's: they cast no shadow and nothing sees them."""
    for obj in collection.objects:
        obj.visible_shadow = False
        obj.visible_diffuse = False
        obj.visible_glossy = False
        obj.visible_transmission = False
        obj.visible_volume_scatter = False


def scale_emission(model, scale):
    """Multiplies the emission of every material of `model` by `scale`."""
    materials = {slot.material for obj in model["collection"].objects for slot in obj.material_slots
                 if slot.material is not None and slot.material.use_nodes}
    for material in materials:
        tree = material.node_tree
        for node in list(tree.nodes):
            if node.type == "BSDF_PRINCIPLED":
                scale_input(tree, node.inputs["Emission Strength"], scale)
            elif node.type == "EMISSION":
                scale_input(tree, node.inputs["Strength"], scale)


def scale_input(tree, socket, scale):
    """Multiplies what `socket` receives by `scale`: its value, or what is linked to it."""
    if not socket.is_linked:
        socket.default_value *= scale
        return
    link = socket.links[0]
    multiply = tree.nodes.new("ShaderNodeMath")
    multiply.operation = "MULTIPLY"
    multiply.inputs[1].default_value = scale
    tree.links.new(link.from_socket, multiply.inputs[0])
    tree.links.new(multiply.outputs[0], socket)


def place(scene, sprite, collection, directions):
    """An instance of `collection` where the sprite stands, turned to the direction its sprite shows: the nearest of
    the `directions` it was rendered from, as the render script turns it, and on its animation's first frame."""
    instance = bpy.data.objects.new(f"{sprite['model']}_instance", None)
    instance.instance_type = "COLLECTION"
    instance.instance_collection = collection
    instance.location = sprite["position"]
    step = 2 * math.pi / directions
    heading = round(sprite["heading_rad"] / step) % directions * step
    # The model faces -Y, heading π, as in the render script.
    instance.rotation_euler = (0.0, 0.0, math.pi - heading)
    scene.collection.objects.link(instance)
    pose(collection, sprite["animation"], scene)


def pose(collection, animation, scene):
    """Puts the armatures of `collection` on the first frame of `animation`, if it is one of the file's actions."""
    action = bpy.data.actions.get(animation)
    if action is None:
        return
    for obj in collection.objects:
        if obj.type != "ARMATURE":
            continue
        obj.animation_data_create()
        obj.animation_data.action = action
        if obj.animation_data.action_slot is None and action.slots:
            obj.animation_data.action_slot = action.slots[0]
    scene.frame_set(round(action.frame_range[0]))


main()
