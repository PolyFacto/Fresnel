"""Shapes and materials made of primitives, shared by the scripts building Fresnel's test content: the test scene's
props (`test_scene.py`) and the mini golf test kit (`test_kit.py`).

`fresnel_tools` writes this module next to the script Blender runs, which imports it from its own directory.
"""

import math
import os

import bmesh
import bpy
from mathutils import Matrix

# Segments around a round part: enough that its outline looks round at the sprites' scale.
ROUND_SEGMENTS = 64
# Segments around a small round part (a leg, a hoop's section).
SMALL_ROUND_SEGMENTS = 16
# Segments of a bevel's rounding, and its profile: Blender's round one.
BEVEL_SEGMENTS = 3
BEVEL_ROUND_PROFILE = 0.5

# Materials: colors are linear RGB.
# Where a fractal noise mostly lies, between 0 and 1: colors and roughness that follow one are spread over it.
NOISE_RANGE = (0.3, 0.7)
STONE = {"light": (0.42, 0.4, 0.37), "dark": (0.24, 0.23, 0.22), "roughness": (0.8, 0.95)}
# Features of the stone's grain, per meter, and the depth of its bumps, in meters. Its octaves (each twice as fine
# as the previous) stop above the sprites' pixels (64 per meter): finer bumps would only flicker from pixel to pixel.
STONE_GRAIN_PER_M = 6.0
STONE_GRAIN_OCTAVES = 3.0
STONE_BUMP_M = 0.015
WOOD_LIGHT = (0.3, 0.17, 0.08)
WOOD_DARK = (0.16, 0.08, 0.035)
WOOD_ROUGHNESS = (0.55, 0.75)
# The wood's grain, by default: fine across X and Y, long along Z (a barrel's staves), without octaves finer than
# the sprites' pixels.
WOOD_GRAIN_SCALE = (40.0, 40.0, 2.0)
WOOD_GRAIN_OCTAVES = 1.0
WOOD_BUMP_M = 0.002

# The face attribute giving each part (a flag, a stave) its shade, from -1 to 1.
SHADE_ATTRIBUTE = "shade"


def write_models(directory, builders, content):
    """Builds each model of `builders`, (name, build) pairs, into its own Blender file in `directory`,
    `<name>.blend`, from Blender's empty factory settings: `build()` adds the model to the scene. `content` names
    the models in the log."""
    os.makedirs(directory, exist_ok=True)
    for name, build in builders:
        bpy.ops.wm.read_factory_settings(use_empty=True)
        build()
        path = os.path.join(directory, f"{name}.blend")
        bpy.ops.wm.save_as_mainfile(filepath=path)
        print(f"fresnel:info:{content}'s {name} written to `{path}`", flush=True)


def collection(name):
    """A collection of the scene named `name`, made if the scene has none."""
    found = bpy.data.collections.get(name)
    if found is None:
        found = bpy.data.collections.new(name)
        bpy.context.scene.collection.children.link(found)
    return found


# Geometry.


class Ring:
    """A point of a lathe's profile: a ring of this radius at this height, or a single point on the axis at radius
    0. `sharp` creases the surface along the ring; `modulated` lets the lathe's modulation change its radius."""

    def __init__(self, radius, height, sharp=False, modulated=False):
        self.radius = radius
        self.height = height
        self.sharp = sharp
        self.modulated = modulated


def lathe(profile, segments, modulation=None, is_closed=False):
    """A surface of revolution around Z, from `profile`, a list of rings. Facing outwards when the profile goes
    counterclockwise around the solid's section, seen with the radius to the right and the height up: from the
    bottom of the axis, out, up and back to the axis, as every profile here does. `modulation(radius, angle,
    height)` gives the radius of a modulated ring at an angle (from +X, counterclockwise). A closed profile joins
    its last ring to its first: a ring-shaped solid."""
    mesh = bmesh.new()
    rows = []
    for ring in profile:
        if ring.radius == 0:
            rows.append([mesh.verts.new((0, 0, ring.height))])
            continue
        row = []
        for segment in range(segments):
            angle = segment / segments * math.tau
            radius = modulation(ring.radius, angle, ring.height) if modulation and ring.modulated else ring.radius
            row.append(mesh.verts.new((radius * math.cos(angle), radius * math.sin(angle), ring.height)))
        rows.append(row)
    pairs = list(zip(rows, rows[1:]))
    if is_closed:
        pairs.append((rows[-1], rows[0]))
    for lower, upper in pairs:
        for segment in range(segments):
            following = (segment + 1) % segments
            corners = [lower[segment % len(lower)], lower[following % len(lower)]]
            corners += [upper[following % len(upper)], upper[segment % len(upper)]]
            # Drop the corner repeated where a row is a single point on the axis.
            unique = [vert for index, vert in enumerate(corners) if vert not in corners[:index]]
            mesh.faces.new(unique)
    for ring, row in zip(profile, rows):
        if ring.sharp:
            for vert in row:
                for edge in vert.link_edges:
                    if edge.other_vert(vert) in row:
                        edge.smooth = False
    return mesh


def hoop(radius, height, section_radius):
    """A ring of round section around Z, like a torus."""
    profile = []
    for step in range(SMALL_ROUND_SEGMENTS):
        angle = step / SMALL_ROUND_SEGMENTS * math.tau
        # Counterclockwise around the section, from its innermost point.
        profile.append(Ring(radius - section_radius * math.cos(angle), height - section_radius * math.sin(angle)))
    return lathe(profile, ROUND_SEGMENTS, is_closed=True)


def rod(start, end, radius):
    """A cylinder from `start` to `end`, closed at both ends."""
    length = (end - start).length
    profile = [Ring(0, 0), Ring(radius, 0, sharp=True), Ring(radius, length, sharp=True), Ring(0, length)]
    mesh = lathe(profile, SMALL_ROUND_SEGMENTS)
    along = (end - start).to_track_quat("Z", "Y").to_matrix().to_4x4()
    bmesh.ops.transform(mesh, matrix=Matrix.Translation(start) @ along, verts=mesh.verts)
    return mesh


def add_box(mesh, size, placement, bevel):
    """Adds a box of this size to `mesh`, centered on the origin then placed, its edges rounded by `bevel`.
    Returns its faces."""
    before = set(mesh.faces)
    verts = bmesh.ops.create_cube(mesh, size=1.0)["verts"]
    bmesh.ops.scale(mesh, vec=size, verts=verts)
    if bevel > 0:
        bmesh.ops.bevel(
            mesh,
            geom=list({edge for vert in verts for edge in vert.link_edges}),
            offset=bevel,
            segments=BEVEL_SEGMENTS,
            profile=BEVEL_ROUND_PROFILE,
            affect="EDGES",
            clamp_overlap=True,
        )
    faces = [face for face in mesh.faces if face not in before]
    bmesh.ops.transform(mesh, matrix=placement, verts=list({vert for face in faces for vert in face.verts}))
    return faces


def box_mesh(size, placement, bevel):
    """A box of this size, centered on the origin then placed, its edges rounded by `bevel`."""
    mesh = bmesh.new()
    add_box(mesh, size, placement, bevel)
    return mesh


def add_object(name, mesh, material, smooth=True, within=None):
    """An object of the scene, from a mesh built with bmesh, with its material (or materials, a list: each face
    takes the one its material index names). Its faces are smooth, except along the edges marked sharp, or flat: a
    box's large faces would bend towards its rounded edges. It lies in the collection `within`, the scene's own
    if `None`."""
    data = bpy.data.meshes.new(name)
    mesh.to_mesh(data)
    mesh.free()
    if smooth:
        data.shade_smooth()
    for each in material if isinstance(material, list) else [material]:
        if each is not None:
            data.materials.append(each)
    obj = bpy.data.objects.new(name, data)
    (within or bpy.context.scene.collection).objects.link(obj)
    return obj


def boolean(obj, cutter_mesh, operation, material=None):
    """Applies a boolean operation of a cutter made of `cutter_mesh` on `obj`. The faces the cut leaves on `obj`
    take the cutter's shading: the cutter is flat, or they would bend towards each other near their shared edges,
    unlike the flat cut through a solid they stand for. With `material`, they take it too; without, `obj`'s
    first."""
    cutter = add_object("cutter", cutter_mesh, material, smooth=False)
    modifier = obj.modifiers.new("boolean", "BOOLEAN")
    modifier.operation = operation
    modifier.solver = "EXACT"
    modifier.object = cutter
    if material is not None:
        modifier.material_mode = "TRANSFER"
    depsgraph = bpy.context.evaluated_depsgraph_get()
    result = bpy.data.meshes.new_from_object(
        obj.evaluated_get(depsgraph), preserve_all_data_layers=True, depsgraph=depsgraph
    )
    obj.modifiers.remove(modifier)
    former = obj.data
    obj.data = result
    result.name = obj.name
    bpy.data.meshes.remove(former)
    cutter_mesh = cutter.data
    bpy.data.objects.remove(cutter)
    bpy.data.meshes.remove(cutter_mesh)


# Materials.


class Shader:
    """A material's node tree, its Principled BSDF and the nodes feeding it."""

    def __init__(self, name):
        self.material = bpy.data.materials.new(name)
        self.material.use_nodes = True
        self.tree = self.material.node_tree
        self.bsdf = self.tree.nodes["Principled BSDF"]

    def node(self, kind, **settings):
        node = self.tree.nodes.new(kind)
        for setting, value in settings.items():
            setattr(node, setting, value)
        return node

    def link(self, output, target):
        self.tree.links.new(output, target)

    def feed(self, socket, value):
        """Feeds a socket a node's output, or a constant."""
        if isinstance(value, bpy.types.NodeSocket):
            self.link(value, socket)
        else:
            socket.default_value = value

    def math(self, operation, *operands):
        node = self.node("ShaderNodeMath", operation=operation)
        for socket, operand in zip(node.inputs, operands):
            self.feed(socket, operand)
        return node.outputs[0]

    def coordinates(self, kind="Object"):
        return self.node("ShaderNodeTexCoord").outputs[kind]

    def noise(self, vector, scale, detail, w=None):
        """Fractal noise from 0 to 1, of features `1 / scale` across: 4D when `w` is given."""
        node = self.node("ShaderNodeTexNoise", noise_dimensions="4D" if w is not None else "3D")
        self.link(vector, node.inputs["Vector"])
        if w is not None:
            self.link(w, node.inputs["W"])
        node.inputs["Scale"].default_value = scale
        node.inputs["Detail"].default_value = detail
        return node.outputs["Fac"]

    def ramp(self, factor, stops, interpolation="LINEAR"):
        """A color from `factor`, through `stops`: (position, linear RGB) pairs."""
        node = self.node("ShaderNodeValToRGB")
        node.color_ramp.interpolation = interpolation
        elements = node.color_ramp.elements
        while len(elements) < len(stops):
            elements.new(0.0)
        for element, (position, color) in zip(elements, stops):
            element.position = position
            element.color = (*color, 1.0)
        self.link(factor, node.inputs["Fac"])
        return node.outputs["Color"]

    def map_range(self, value, source, target):
        """`value` mapped from the range `source` to the range `target`, clamped."""
        node = self.node("ShaderNodeMapRange", clamp=True)
        self.feed(node.inputs["Value"], value)
        node.inputs["From Min"].default_value, node.inputs["From Max"].default_value = source
        node.inputs["To Min"].default_value, node.inputs["To Max"].default_value = target
        return node.outputs["Result"]

    def shaded(self, color, jitter):
        """`color` brightened or darkened by each face's shade attribute (from -1 to 1), by up to `jitter`."""
        shade = self.node("ShaderNodeAttribute", attribute_type="GEOMETRY", attribute_name=SHADE_ATTRIBUTE)
        node = self.node("ShaderNodeHueSaturation")
        self.link(self.math("MULTIPLY_ADD", shade.outputs["Fac"], jitter, 1.0), node.inputs["Value"])
        self.link(color, node.inputs["Color"])
        return node.outputs["Color"]

    def scaled(self, vector, scale):
        """`vector` multiplied axis by axis by `scale`."""
        node = self.node("ShaderNodeVectorMath", operation="MULTIPLY")
        self.link(vector, node.inputs[0])
        node.inputs[1].default_value = scale
        return node.outputs["Vector"]

    def bump(self, height, depth_m):
        """Bumps the surface by `height`, from 0 to 1, as deep as `depth_m` meters."""
        node = self.node("ShaderNodeBump")
        node.inputs["Strength"].default_value = 1.0
        node.inputs["Distance"].default_value = depth_m
        self.link(height, node.inputs["Height"])
        self.link(node.outputs["Normal"], self.bsdf.inputs["Normal"])

    def set(self, socket_name, value):
        self.feed(self.bsdf.inputs[socket_name], value)


def grain_material(
    name,
    colors,
    periodic_m,
    shade_jitter=0.0,
    grain_per_m=STONE_GRAIN_PER_M,
    bump_m=STONE_BUMP_M,
):
    """A rough grain (stone, felt): two colors blended by a noise of `grain_per_m` features per meter, its
    roughness and bumps (`bump_m` deep) following the same noise. With `periodic_m`, the noise repeats every that
    many meters along X and Y; with `shade_jitter`, each face is brightened or darkened by up to that fraction, as
    its shade attribute says."""
    shader = Shader(name)
    coordinates = shader.coordinates()
    if periodic_m is None:
        grain = shader.noise(coordinates, grain_per_m, STONE_GRAIN_OCTAVES)
    else:
        # X and Y each go round a circle as long as the period: the noise of the 4D point they make repeats with
        # them. Each circle's radius keeps the features as large as without the period.
        radius = periodic_m / math.tau
        axes = shader.node("ShaderNodeSeparateXYZ")
        shader.link(coordinates, axes.inputs[0])
        circles = []
        for axis in "XY":
            angle = shader.math("MULTIPLY", axes.outputs[axis], math.tau / periodic_m)
            circles.append(shader.math("MULTIPLY", shader.math("COSINE", angle), radius))
            circles.append(shader.math("MULTIPLY", shader.math("SINE", angle), radius))
        point = shader.node("ShaderNodeCombineXYZ")
        for target, value in zip(point.inputs, circles[:3]):
            shader.link(value, target)
        grain = shader.noise(point.outputs[0], grain_per_m, STONE_GRAIN_OCTAVES, w=circles[3])
    color = shader.ramp(grain, tuple(zip(NOISE_RANGE, (colors["dark"], colors["light"]))))
    if shade_jitter:
        color = shader.shaded(color, shade_jitter)
    shader.set("Base Color", color)
    # Darker hollows are rougher.
    shader.set("Roughness", shader.map_range(grain, NOISE_RANGE, colors["roughness"][::-1]))
    shader.set("Metallic", 0.0)
    shader.bump(grain, bump_m)
    return shader.material


def wood_material(name="wood", grain_scale=WOOD_GRAIN_SCALE, shade_jitter=0.0):
    """Wood whose grain is long along the axes `grain_scale` stretches least; with `shade_jitter`, each part is
    brightened or darkened by up to that fraction, as its shade attribute says."""
    shader = Shader(name)
    grain = shader.noise(shader.scaled(shader.coordinates(), grain_scale), 1.0, WOOD_GRAIN_OCTAVES)
    color = shader.ramp(grain, tuple(zip(NOISE_RANGE, (WOOD_DARK, WOOD_LIGHT))))
    if shade_jitter:
        color = shader.shaded(color, shade_jitter)
    shader.set("Base Color", color)
    shader.set("Metallic", 0.0)
    shader.set("Roughness", shader.map_range(grain, NOISE_RANGE, WOOD_ROUGHNESS[::-1]))
    shader.bump(grain, WOOD_BUMP_M)
    return shader.material
