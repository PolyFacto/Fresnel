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

The fog volumes that are on (ADR 0080) become one volume, a box around the view filled with a *Principled Volume*:
its density and color blended at each point from the engine's defaults by each fog volume in the order they apply,
by its weight there (1 in its shape, a smoothstep down to 0 across its margin), as Fresnel's GPU blends them; the
density at a height `density × exp(−(z − height) / falloff)`; its height and density moved by noise as Fresnel's
(ADR 0082), its octaves Blender's *Noise Texture* nodes, one a size, weighed as Fresnel weighs its own: the same
swirls' size and contrast, another pattern. The *Principled Volume*'s *Color* is the mist's albedo
and its *Absorption Color* black: it takes out `density` of the light per meter, scatters back `color` of it.

A capture taken with Fresnel's screen-space reflections on (`reflections` in its description, ADR 0084) is rendered
with one glossy bounce: polished surfaces mirror what stands around them, lit directly, and the floor then shows in
them. The others stay direct light only. The decals lying flat (the test scene's puddle) are their model's plane,
laid 2 cm above the ground where the decal is, over the floor's uneven flags, cut out by its material's alpha,
casting no shadow; Fresnel lays them over whatever stands in their box, flags and joints. A decal laid with a share
of its color (`albedo`, Fresnel's `DecalLayers::albedo`) is that share of its material and, for the rest, a film as
smooth, which shows the floor under it and mirrors what stands around it.

As in Fresnel: point and spot lights are points (no radius, no soft falloff), no light bounces (Fresnel has no global
illumination), the model's own `Collision` collection is not rendered, and the floor hides neither the world's ground
from what stands on it nor any light from itself (`FLOOR_MODELS`). Unlike Fresnel, by design: what glows lights what
is around it, a reflection shows what the camera does not see and ripples with a surface's relief, where Fresnel's
shows the screen alone and smooths the relief (ADR 0084), the sky is hidden by what stands around a surface, not only by the model's own ambient occlusion, and
every surface is seen as it is, not as a sprite rendered from one of a few directions; an area light's shadows
soften away from what casts them, where Fresnel casts them from its center. And the fog: Cycles integrates the mist
along each ray up to the box's top, where Fresnel does in a grid of cells over the view from Medium up (in closed form
above it), and at Low reads the fog where the surface lies and takes it as reaching up forever; and Cycles' mist dims
the light scattered deep in it, the mist shadowing itself, which Fresnel's does not. The mist is hidden from shadow
rays: it dims no light reaching a surface, as in Fresnel. It scatters evenly (the *Principled Volume*'s anisotropy
0), as Fresnel's.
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

# Bounces through the cut-out parts of a decal's plane: they are no bounce of light.
CUT_OUT_BOUNCES = 8
# Meters a decal's plane lies above the ground: over the highest of the test scene's flags, which stand at uneven
# heights and tilts.
DECAL_LIFT_M = 0.02
# Radians off straight down a decal may aim and still lie flat.
FLAT_TOLERANCE_RAD = 0.01

# The models of the floor: the test scene's ground tile. The camera sees them, and the glossy rays of a capture
# with reflections; no other ray does: tiles reach under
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

# Fog: the box holding the mist, around the camera's target, in meters: wide enough for the view's rays to cross the
# mist from far above, the camera looking down. It ends just under the floor (Z = 0), which hides nothing from the
# light: below it, the mist would keep thickening, and darken the light of the ground below the horizon, which stands
# for what the floor sends back.
FOG_DOMAIN_HALF_WIDTH_M = 40.0
FOG_DOMAIN_BOTTOM_M = -0.01
FOG_DOMAIN_TOP_M = 15.0
# The least falloff and the largest exponent the density is read with, as Fresnel's (`shaders/fog_density.wgsl`).
MIN_FOG_FALLOFF_M = 0.01
MAX_FOG_EXPONENT = 80.0
# The fog's noise, as Fresnel's (`shaders/fog_density.wgsl`): its octaves at a whole power of two, how much weaker
# each is than the one before, the least size of its swirls and its contrast.
SWIRL_OCTAVES = 3
SWIRL_ROUGHNESS = 0.5
MIN_SWIRL_SIZE_M = 0.01
SWIRL_CONTRAST = 2.5
# Where the height's noise is read on the ground, away from the density's: Fresnel uses another lattice, which
# Blender's noise has no seed for.
HEIGHT_NOISE_OFFSET_M = (57.3, -31.9, 0.0)
# The distance below which a point stands in a shape without a margin: rounding.
INSIDE_M = 1e-6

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
    fog(scene, shot)
    reflects = shot.get("reflections", False)
    for sprite, collection in zip(shot["sprites"], load_models(models, shot["sprites"], reflects)):
        place(scene, sprite, collection, shot["sprite_directions"])
    lay_decals(scene, models, shot.get("decals", []))
    scene.render.filepath = os.path.abspath(os.path.join(capture, REFERENCE_FILE))
    bpy.ops.render.render(write_still=True)
    report("info", f"rendered `{scene.render.filepath}`")


def setup_render(scene, shot):
    width, height = shot["size_px"]
    scene.render.engine = "CYCLES"
    use_gpu(scene)
    scene.cycles.samples = SAMPLES
    scene.cycles.use_denoising = True
    # Direct light only: no bounce of any kind, but through the cut-out parts of decals, and one off polished
    # surfaces when Fresnel's reflections were on.
    for bounces in ("max_bounces", "diffuse_bounces", "glossy_bounces", "transmission_bounces", "volume_bounces"):
        setattr(scene.cycles, bounces, 0)
    scene.cycles.transparent_max_bounces = CUT_OUT_BOUNCES if shot.get("decals") else 0
    if shot.get("reflections", False):
        scene.cycles.max_bounces = 1
        scene.cycles.glossy_bounces = 1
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


def fog(scene, shot):
    """The fog volumes that are on, in a box around the view, as one *Principled Volume*; nothing without any."""
    volumes = shot.get("fogs", [])
    if not volumes:
        return
    target = Vector(shot["camera"]["target"])
    mesh = bpy.data.meshes.new("fog")
    half = FOG_DOMAIN_HALF_WIDTH_M
    low, high = FOG_DOMAIN_BOTTOM_M, FOG_DOMAIN_TOP_M
    corners = [(target.x + x * half, target.y + y * half, z) for z in (low, high) for y in (-1, 1) for x in (-1, 1)]
    # Turning counterclockwise seen from outside: their normals point out, as a volume's must for rays to enter it.
    faces = [(0, 2, 3, 1), (4, 5, 7, 6), (0, 1, 5, 4), (2, 6, 7, 3), (0, 4, 6, 2), (1, 3, 7, 5)]
    mesh.from_pydata(corners, [], faces)
    domain = bpy.data.objects.new("fog", mesh)
    # Hidden from shadow rays: the mist dims no light on its way to a surface, as Fresnel's; the light test's
    # clearing then shows as without fog. Cycles still dims the light scattered deep in the mist by the mist itself.
    domain.visible_shadow = False
    scene.collection.objects.link(domain)
    material = bpy.data.materials.new("fog")
    material.use_nodes = True
    domain.data.materials.append(material)
    graph = FogGraph(scene, material.node_tree)
    defaults = shot["fog_defaults"]
    density = graph.value(defaults["density"])
    height = graph.value(defaults["height_m"])
    falloff = graph.value(defaults["falloff_m"])
    color = graph.color(defaults["color"])
    varied = {field: graph.value(defaults[field]) for field in ("height_variation_m", "density_variation",
                                                                 "swirl_size_m")}
    for index, volume in enumerate(volumes):
        weight = graph.weight(index, volume)
        named = volume["fog"]
        if named["density"] is not None:
            density = graph.mix(density, graph.value(named["density"]), weight)
        if named["height_m"] is not None:
            height = graph.mix(height, graph.value(named["height_m"]), weight)
        if named["falloff_m"] is not None:
            falloff = graph.mix(falloff, graph.value(named["falloff_m"]), weight)
        if named["color"] is not None:
            color = graph.mix(color, graph.color(named["color"]), weight, "RGBA")
        for field, value in varied.items():
            if named[field] is not None:
                varied[field] = graph.mix(value, graph.value(named[field]), weight)
    position = graph.node("ShaderNodeNewGeometry").outputs["Position"]
    x, y, z = graph.separate(position)
    ground = graph.vector_math("ADD", graph.combine(x, y), HEIGHT_NOISE_OFFSET_M)
    swirl_size = varied["swirl_size_m"]
    height = graph.math("ADD", height, graph.math("MULTIPLY", varied["height_variation_m"],
                                                  graph.swirls(ground, swirl_size)))
    varying = graph.math("MULTIPLY", varied["density_variation"], graph.swirls(position, swirl_size))
    density = graph.math("MULTIPLY", density, graph.math("MAXIMUM", graph.math("ADD", varying, 1.0), 0.0))
    # density × exp(min((height − z) / max(falloff, least), largest)).
    exponent = graph.math("DIVIDE", graph.math("SUBTRACT", height, z), graph.math("MAXIMUM", falloff, MIN_FOG_FALLOFF_M))
    at_height = graph.math("MULTIPLY", density, graph.math("EXPONENT", graph.math("MINIMUM", exponent, MAX_FOG_EXPONENT)))
    volume = graph.node("ShaderNodeVolumePrincipled")
    volume.inputs["Absorption Color"].default_value = (0.0, 0.0, 0.0, 1.0)
    graph.links.new(color, volume.inputs["Color"])
    graph.links.new(at_height, volume.inputs["Density"])
    output = graph.tree.nodes["Material Output"]
    graph.links.new(volume.outputs["Volume"], output.inputs["Volume"])
    for link in list(output.inputs["Surface"].links):
        graph.links.remove(link)


class FogGraph:
    """The nodes of the fog's material, built socket by socket."""

    def __init__(self, scene, tree):
        self.scene = scene
        self.tree = tree
        self.links = tree.links
        for node in list(tree.nodes):
            if node.type != "OUTPUT_MATERIAL":
                tree.nodes.remove(node)

    def node(self, kind, **settings):
        new = self.tree.nodes.new(kind)
        for name, value in settings.items():
            setattr(new, name, value)
        return new

    def value(self, number):
        node = self.node("ShaderNodeValue")
        node.outputs[0].default_value = number
        return node.outputs[0]

    def color(self, rgb):
        node = self.node("ShaderNodeRGB")
        node.outputs[0].default_value = (*rgb, 1.0)
        return node.outputs[0]

    def connect(self, socket, value):
        """Gives `socket` `value`: a number, or a socket linked to it."""
        if isinstance(value, (int, float)):
            socket.default_value = value
        else:
            self.links.new(value, socket)

    def math(self, operation, first, second=None):
        node = self.node("ShaderNodeMath", operation=operation)
        self.connect(node.inputs[0], first)
        if second is not None:
            self.connect(node.inputs[1], second)
        return node.outputs[0]

    def vector_math(self, operation, first, second=None):
        node = self.node("ShaderNodeVectorMath", operation=operation)
        self.connect(node.inputs[0], first)
        if second is not None:
            if isinstance(second, (tuple, list)):
                node.inputs[1].default_value = second
            else:
                self.links.new(second, node.inputs[1])
        return node.outputs["Value" if operation == "LENGTH" else "Vector"]

    def separate(self, vector):
        node = self.node("ShaderNodeSeparateXYZ")
        self.links.new(vector, node.inputs[0])
        return node.outputs

    def combine(self, x, y):
        node = self.node("ShaderNodeCombineXYZ")
        self.connect(node.inputs[0], x)
        self.connect(node.inputs[1], y)
        return node.outputs[0]

    def mix(self, value, towards, weight, data_type="FLOAT"):
        """`value` moved towards `towards` by `weight`: `towards × weight + value × (1 − weight)`."""
        node = self.node("ShaderNodeMix", data_type=data_type, clamp_factor=False)
        # The node holds the sockets of every data type: those of `data_type` are the enabled ones.
        factor, first, second = [socket for socket in node.inputs if socket.enabled][:3]
        self.connect(factor, weight)
        self.links.new(value, first)
        self.links.new(towards, second)
        return [socket for socket in node.outputs if socket.enabled][0]

    def swirls(self, point, swirl_size):
        """The noise at `point` in swirls of `swirl_size`, from −1 to 1, as Fresnel's `fog_swirls`: octaves of whole
        powers of two in size, from the power above the size, faded in as it grows towards it, down to the power
        `SWIRL_OCTAVES` below it, faded out; normalized to vary as much at any size, times `SWIRL_CONTRAST`."""
        level = self.math("LOGARITHM", self.math("MAXIMUM", swirl_size, MIN_SWIRL_SIZE_M), 2.0)
        whole = self.math("FLOOR", level)
        between = self.math("SUBTRACT", level, whole)
        whole_strengths = [SWIRL_ROUGHNESS ** octave for octave in range(SWIRL_OCTAVES)]
        whole_sum = sum(whole_strengths)
        whole_squares = sum(strength * strength for strength in whole_strengths)
        total = 0.0
        squares = 0.0
        for octave in range(SWIRL_OCTAVES + 1):
            weight = self.math("POWER", SWIRL_ROUGHNESS, self.math("ADD", between, octave - 1.0))
            if octave == 0:
                weight = self.math("MULTIPLY", weight, between)
            elif octave == SWIRL_OCTAVES:
                weight = self.math("MULTIPLY", weight, self.math("SUBTRACT", 1.0, between))
            # Swirls of 2^(whole + 1 − octave) meters: the noise's lattice that many meters wide.
            scale = self.math("POWER", 2.0, self.math("SUBTRACT", octave - 1.0, whole))
            noise = self.node("ShaderNodeTexNoise", noise_dimensions="3D", normalize=True)
            self.links.new(point, noise.inputs["Vector"])
            self.links.new(scale, noise.inputs["Scale"])
            noise.inputs["Detail"].default_value = 0.0
            signed = self.math("SUBTRACT", self.math("MULTIPLY", noise.outputs["Fac"], 2.0), 1.0)
            total = self.math("ADD", total, self.math("MULTIPLY", weight, signed))
            squares = self.math("ADD", squares, self.math("MULTIPLY", weight, weight))
        evenness = self.math("SQRT", self.math("DIVIDE", whole_squares, squares))
        normalized = self.math("MULTIPLY", total, self.math("DIVIDE", evenness, whole_sum))
        return self.math("MAXIMUM", self.math("MINIMUM", self.math("MULTIPLY", normalized, SWIRL_CONTRAST), 1.0), -1.0)

    def weight(self, index, volume):
        """How much each point stands in `volume`: 1 for a global volume, else 1 in its shape, a smoothstep down
        to 0 across its margin (Fresnel's `Volume::weight`)."""
        shape = volume["shape"]
        if shape == "Everywhere":
            return 1.0
        # The point in the volume's own axes: an empty at its place, turned by its heading (a compass: its own +Y
        # along the heading).
        empty = bpy.data.objects.new(f"fog_volume_{index}", None)
        empty.location = volume["position"]
        empty.rotation_euler = (0.0, 0.0, -volume.get("heading_rad", 0.0))
        self.scene.collection.objects.link(empty)
        coordinates = self.node("ShaderNodeTexCoord", object=empty)
        local = coordinates.outputs["Object"]
        if shape == "Box":
            half = [size / 2 for size in volume["size_m"]]
            outside = self.vector_math("SUBTRACT", self.vector_math("ABSOLUTE", local), half)
            distance = self.vector_math("LENGTH", self.vector_math("MAXIMUM", outside, (0.0, 0.0, 0.0)))
        elif shape == "Cylinder":
            x, y, z = self.separate(local)
            across = self.math("MAXIMUM", self.math("SUBTRACT", self.vector_math("LENGTH", self.combine(x, y)),
                                                    volume["radius_m"]), 0.0)
            along = self.math("MAXIMUM", self.math("SUBTRACT", self.math("ABSOLUTE", z), volume["height_m"] / 2), 0.0)
            distance = self.vector_math("LENGTH", self.combine(across, along))
        elif shape == "Sphere":
            distance = self.math("MAXIMUM", self.math("SUBTRACT", self.vector_math("LENGTH", local),
                                                      volume["radius_m"]), 0.0)
        else:
            raise ReferenceError(f"a fog volume of an unknown shape `{shape}`")
        margin = volume["margin_m"]
        if margin <= 0:
            return self.math("LESS_THAN", distance, INSIDE_M)
        fade = self.node("ShaderNodeMapRange", interpolation_type="SMOOTHSTEP", clamp=True)
        self.links.new(distance, fade.inputs["Value"])
        fade.inputs["From Min"].default_value = 0.0
        fade.inputs["From Max"].default_value = margin
        fade.inputs["To Min"].default_value = 1.0
        fade.inputs["To Max"].default_value = 0.0
        return fade.outputs["Result"]


def load_models(models, sprites, reflects):
    """The collection of each sprite's model, each model loaded once from its Blender file, kept out of the scene:
    the sprites show it as instances. Its emission is scaled to the first of its sprites' brightness. The floor
    shows in polished surfaces if the capture `reflects`."""
    loaded = {}
    collections = []
    for sprite in sprites:
        name = sprite["model"]
        if name not in loaded:
            loaded[name] = load_model(models, name)
            if name in FLOOR_MODELS:
                seen_by_the_camera_alone(loaded[name]["collection"], reflects)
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


def seen_by_the_camera_alone(collection, reflects):
    """Hides the objects of `collection` from every ray but the camera's, and the glossy rays if the capture
    `reflects`: they cast no shadow and nothing else sees them."""
    for obj in collection.objects:
        obj.visible_shadow = False
        obj.visible_diffuse = False
        obj.visible_glossy = reflects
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


def lay_decals(scene, models, decals):
    """An instance of each decal's model where the decal is, just above the floor, its top towards the decal's
    heading, at its scale, casting no shadow. A decal aimed elsewhere than straight down is left out."""
    loaded = {}
    shares = {}
    for decal in decals:
        name = decal["model"]
        if abs(decal["aim_elevation_rad"] + math.pi / 2) > FLAT_TOLERANCE_RAD:
            report("warn", f"the decal `{name}` does not lie flat: Blender renders without it")
            continue
        if name not in loaded:
            loaded[name] = load_model(models, name)["collection"]
            for obj in loaded[name].objects:
                obj.visible_shadow = False
            keep_color_under(loaded[name], decal["albedo"])
            shares[name] = decal["albedo"]
        elif decal["albedo"] != shares[name]:
            report("warn", f"the decal `{name}` is laid with several shares of its color: Blender uses its first, "
                           f"{shares[name]}")
        instance = bpy.data.objects.new(f"{name}_decal", None)
        instance.instance_type = "COLLECTION"
        instance.instance_collection = loaded[name]
        instance.location = Vector(decal["position"]) + Vector((0.0, 0.0, DECAL_LIFT_M))
        # The image's top faces the heading, and it is the model's -Y: the render script turns every model half a
        # turn for its first direction, a decal's too.
        instance.rotation_euler = (0.0, 0.0, math.pi - decal["aim_heading_rad"])
        instance.scale = (decal["scale"],) * 3
        scene.collection.objects.link(instance)


def keep_color_under(collection, share):
    """Makes the materials of `collection`, a decal's model, lay `share` of their color only, as Fresnel's
    `DecalLayers::albedo`: for the rest, a film as smooth as the material, which shows what lies under it and mirrors
    by Fresnel's law what stands around it, where the material's alpha covers."""
    if share >= 1.0:
        return
    materials = {slot.material for obj in collection.objects for slot in obj.material_slots
                 if slot.material is not None and slot.material.use_nodes}
    for material in materials:
        tree = material.node_tree
        for surface in [node for node in tree.nodes if node.type == "BSDF_PRINCIPLED" and node.outputs[0].is_linked]:
            fresnel = tree.nodes.new("ShaderNodeFresnel")
            fresnel.inputs["IOR"].default_value = surface.inputs["IOR"].default_value
            mirrored = tree.nodes.new("ShaderNodeMath")
            mirrored.operation = "MULTIPLY"
            tree.links.new(fresnel.outputs[0], mirrored.inputs[0])
            copy_input(tree, surface.inputs["Alpha"], mirrored.inputs[1])
            gloss = tree.nodes.new("ShaderNodeBsdfAnisotropic")
            copy_input(tree, surface.inputs["Roughness"], gloss.inputs["Roughness"])
            film = tree.nodes.new("ShaderNodeMixShader")
            tree.links.new(mirrored.outputs[0], film.inputs[0])
            tree.links.new(tree.nodes.new("ShaderNodeBsdfTransparent").outputs[0], film.inputs[1])
            tree.links.new(gloss.outputs[0], film.inputs[2])
            laid = tree.nodes.new("ShaderNodeMixShader")
            laid.inputs[0].default_value = share
            for link in list(surface.outputs[0].links):
                tree.links.new(laid.outputs[0], link.to_socket)
            tree.links.new(film.outputs[0], laid.inputs[1])
            tree.links.new(surface.outputs[0], laid.inputs[2])


def copy_input(tree, source, target):
    """Gives `target` what `source` receives: its value, or what is linked to it."""
    if source.is_linked:
        tree.links.new(source.links[0].from_socket, target)
    else:
        target.default_value = source.default_value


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
