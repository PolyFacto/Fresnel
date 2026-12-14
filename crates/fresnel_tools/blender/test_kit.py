"""Builds Fresnel's mini golf test kit: pieces of a course made of primitives, each with its collision, so that the
engine's demos assemble holes without any art of a game (ADR 0056).

Run by `fresnel_tools test-kit <directory>` (docs/asset-pipeline.md), which starts Blender as:

    blender --background --factory-startup --python test_kit.py -- <directory>

Each model is written to its own Blender file in the directory, `<model>.blend`, with its pack settings next to it,
`<model>.pack.ron`: four directions, since models turn by quarter turns only. Each follows the model conventions:
it stands on the origin, the center of its tile, without armature or action. Every piece is a tile of `TILE_M`: a
stone base `BASE_HEIGHT_M` high with felt on top, its lane running along Y, from -Y (where the ball comes in) to +Y,
between wooden rails. Pieces meet exactly at their tile's edges, as their collision must. Where a piece meets a
neighbor, it reaches `BLEED_M` under it, as the test scene's ground does, so that no gap shows between their sprites:
that part is in the `Decor` collection, rendered and not collided, and falls a little away from the piece.

- `straight`: a straight lane.
- `start`: a straight lane with a tee mat, of the material `felt.tee`: still felt for the collision.
- `end`: a lane closed by a rail at +Y.
- `turn`: a quarter turn, in from -Y and out to +X, its outer corner cut by a rail at 45°.
- `slope`: a lane rising by `SLOPE_RISE_M` from -Y to +Y.
- `ramp`: a straight lane with a wooden kicker across it, rising to `RAMP_HEIGHT_M` then dropping: a jump.
- `cup`: a straight lane with the cup, a hole in the felt, and its flag (`Decor`).
- `post`: a straight lane with a lantern post in its middle: the detailed post in `Decor`, a simple box standing for
  it in `Collision`.

Beside the course, not a piece of it:

- `tree`: a fir on the ground, its trunk and foliage in `Decor`; in `Collision`, a stand-in a little inside them,
  through which its pack settings make it cast its shadow (`shadow: collision`, ADR 0073): out of view, and as long
  as a low light throws it.

Surfaces: felt, wood (the rails, the kicker) and stone (the base, the cup).
"""

import math
import os
import sys

import bmesh
from mathutils import Matrix, Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from primitives import (  # noqa: E402 (found once its directory is on the path)
    ROUND_SEGMENTS,
    STONE,
    Ring,
    Shader,
    add_object,
    boolean,
    box_mesh,
    collection,
    grain_material,
    lathe,
    rod,
    wood_material,
    write_models,
)

# The tile: every piece is a square of this side, centered on its origin, and the lane runs along Y.
TILE_M = 1.0
HALF_TILE_M = TILE_M / 2
# How far a piece reaches under its neighbors, rendered and not collided: about 6 pixels at 128 pixels per meter.
BLEED_M = 0.05
# How far a bleed's felt and rails fall, from level with the piece's at its edge to the bleed's end: twice the
# slope's fall over a bleed, so that it stays under a neighbor sloping down away from the piece too.
BLEED_DROP_M = 0.01
# The stone base, from the ground to the felt.
BASE_HEIGHT_M = 0.1
# The wooden rails along the lane: their width, and their height above the felt.
RAIL_WIDTH_M = 0.08
RAIL_HEIGHT_M = 0.06
# Where the lane's felt ends, on each side, inside the rails.
LANE_HALF_WIDTH_M = HALF_TILE_M - RAIL_WIDTH_M
# The turn's outer corner: a rail at 45° across it, cutting this much off each side.
CHAMFER_M = 0.25
# The slope's rise, from its -Y edge to its +Y edge.
SLOPE_RISE_M = 0.1
# The ramp's kicker, across the lane: where it starts and ends along Y, and how high it ends, before dropping.
RAMP_START_M = -0.2
RAMP_END_M = 0.1
RAMP_HEIGHT_M = 0.04
# The cup: a regulation hole, 108 mm across, deep enough for a 42.7 mm ball to stay in.
CUP_RADIUS_M = 0.054
CUP_DEPTH_M = 0.08
CUP_SEGMENTS = 32
# The cutter of the cup reaches this far above the felt, so that it cuts through it cleanly.
CUTTER_MARGIN_M = 0.05
# The flag in the cup: its pole's radius and height above the felt, and its cloth (along X, thickness, height).
POLE_RADIUS_M = 0.006
POLE_HEIGHT_M = 0.55
FLAG_SIZE_M = (0.18, 0.004, 0.11)
# The tee mat: its size, where its center lies along Y, and how far it stands above the felt.
TEE_SIZE_M = (0.4, 0.3)
TEE_CENTER_Y_M = -0.2
TEE_THICKNESS_M = 0.003
# The lantern post: an octagonal stone shaft on a plinth, a cap, a glowing lamp under a pointed roof. Heights from
# the felt.
POST_SEGMENTS = 8
POST_PLINTH = (0.09, 0.05)
POST_SHAFT = (0.045, 0.4)
POST_CAP = (0.08, 0.03)
LAMP_RADIUS_M = 0.045
LAMP_STEPS = 12
ROOF = (0.075, 0.08)
# The box standing for the post in the collision, as wide as the plinth, as high as the roof's top.
POST_COLLISION_SIDE_M = 2 * POST_PLINTH[0]

# Materials: colors are linear RGB.
FELT = {"light": (0.06, 0.2, 0.07), "dark": (0.03, 0.12, 0.04), "roughness": (0.9, 1.0)}
TEE = {"light": (0.05, 0.12, 0.22), "dark": (0.03, 0.07, 0.14), "roughness": (0.9, 1.0)}
# The felt's grain: features per meter and depth of its bumps, in meters. Its finest octave stays above the
# sprites' pixels (128 per meter in the demos).
FELT_GRAIN_PER_M = 12.0
FELT_BUMP_M = 0.002
# The rails' grain: long along X and Y, fine across Z: lines along every rail, whichever way it runs.
RAIL_GRAIN_SCALE = (2.0, 2.0, 40.0)
FLAG_CLOTH = (0.6, 0.05, 0.03)
POLE_COLOR = (0.8, 0.8, 0.78)
# Roughness of the flag's cloth and its pole's paint.
PLAIN_ROUGHNESS = 0.8
LAMP_GLOW = (1.0, 0.7, 0.35)
# The tree: its trunk (radius at its foot, at its top, height) and its foliage, cones stacked up the trunk (radius
# at their base, height of their base, of their tip), heights from the ground. Its stand-in is the same shapes,
# this much inside them, so that its shadow never falls on the tree's own lit side.
TREE_TRUNK = (0.05, 0.035, 0.5)
TREE_FOLIAGE = ((0.34, 0.3, 0.75), (0.27, 0.6, 1.0), (0.18, 0.85, 1.25))
TREE_STAND_IN_INSET_M = 0.02
TREE_SEGMENTS = 12
# The trunk's grain: long along Z, up the trunk.
TRUNK_GRAIN_SCALE = (40.0, 40.0, 2.0)
FOLIAGE = (0.03, 0.1, 0.04)
# The pack settings written next to each piece (ADR 0072): pieces turn by quarter turns only, so four directions show
# every way they face, in half the memory of the project's eight.
PACK_SETTINGS = """// Written by the test kit's script (docs/asset-pipeline.md#the-test-kit).
PackSettings(
    // Pieces turn by quarter turns only: four directions show every way they face.
    directions: 4,
    // A piece is a tile of a course: what it reaches under its neighbors never shows before them.
    tile_m: ({tile_m}, {tile_m}),
)
""".format(tile_m=TILE_M)
# The tree's: the pieces' directions, and its shadow cast through the stand-in in its collision.
TREE_PACK_SETTINGS = """// Written by the test kit's script (docs/asset-pipeline.md#the-test-kit).
PackSettings(
    // The tree turns by quarter turns only, as the pieces: four directions show every way it faces.
    directions: 4,
    // Its stand-in in `Collision` casts its shadow, out of view included; its trunk and foliage, in `Decor`, cast
    // nothing on the screen.
    shadow: collision,
)
"""


def main():
    directory = sys.argv[sys.argv.index("--") + 1]
    builders = (
        ("straight", build_straight),
        ("start", build_start),
        ("end", build_end),
        ("turn", build_turn),
        ("slope", build_slope),
        ("ramp", build_ramp),
        ("cup", build_cup),
        ("post", build_post),
        ("tree", build_tree),
    )
    write_models(directory, builders, "test kit")
    for name, _ in builders:
        with open(os.path.join(directory, f"{name}.pack.ron"), "w", encoding="utf-8", newline="\n") as file:
            file.write(TREE_PACK_SETTINGS if name == "tree" else PACK_SETTINGS)


# Pieces.


def build_straight():
    straight(Materials())


def build_start():
    materials = Materials()
    lane = straight(materials)
    mat = (*TEE_SIZE_M, TEE_THICKNESS_M)
    center = (0.0, TEE_CENTER_Y_M, BASE_HEIGHT_M + TEE_THICKNESS_M / 2)
    tee = grain_material("felt.tee", TEE, periodic_m=TILE_M, grain_per_m=FELT_GRAIN_PER_M, bump_m=FELT_BUMP_M)
    boolean(lane, box(mat, center), "UNION", tee)


def build_end():
    materials = Materials()
    lane = stretch("lane", materials, (-HALF_TILE_M, HALF_TILE_M), BASE_HEIGHT_M)
    rail = (TILE_M, RAIL_WIDTH_M, RAIL_HEIGHT_M)
    boolean(lane, box(rail, (0.0, HALF_TILE_M - RAIL_WIDTH_M / 2, rail_center_z())), "UNION", materials.wood)
    bleed(materials, "bleed.south", south_bleed(), BASE_HEIGHT_M)


def build_turn():
    materials = Materials()
    lane = stretch("lane", materials, (-HALF_TILE_M, HALF_TILE_M), BASE_HEIGHT_M, rails=(True, False))
    # The outer rail along +Y, and the inner corner's post, where the lane's rails come in and go out.
    north = (TILE_M, RAIL_WIDTH_M, RAIL_HEIGHT_M)
    boolean(lane, box(north, (0.0, HALF_TILE_M - RAIL_WIDTH_M / 2, rail_center_z())), "UNION", materials.wood)
    corner = HALF_TILE_M - RAIL_WIDTH_M / 2
    post = (RAIL_WIDTH_M, RAIL_WIDTH_M, RAIL_HEIGHT_M)
    boolean(lane, box(post, (corner, -corner, rail_center_z())), "UNION", materials.wood)
    boolean(lane, chamfer(), "UNION", materials.wood)
    bleed(materials, "bleed.south", south_bleed(), BASE_HEIGHT_M)
    # Out to +X: the lane's bleed, turned a quarter clockwise.
    bleed(materials, "bleed.east", north_bleed(), BASE_HEIGHT_M, turn=-math.pi / 2)


def build_slope():
    materials = Materials()
    lane = stretch("lane", materials, (-HALF_TILE_M, HALF_TILE_M), BASE_HEIGHT_M)
    # Everything above the ground rises with Y, from nothing at -Y to the whole rise at +Y.
    for vertex in lane.data.vertices:
        if vertex.co.z > 0:
            vertex.co.z += SLOPE_RISE_M * (vertex.co.y + HALF_TILE_M) / TILE_M
    bleed(materials, "bleed.south", south_bleed(), BASE_HEIGHT_M)
    bleed(materials, "bleed.north", north_bleed(), BASE_HEIGHT_M + SLOPE_RISE_M)


def build_ramp():
    materials = Materials()
    lane = straight(materials)
    # The kicker's side, in Y and Z, swept across the lane from rail to rail.
    side = [(RAMP_START_M, BASE_HEIGHT_M), (RAMP_END_M, BASE_HEIGHT_M), (RAMP_END_M, BASE_HEIGHT_M + RAMP_HEIGHT_M)]
    corners = [[(x, y, z) for y, z in side] for x in (-LANE_HALF_WIDTH_M, LANE_HALF_WIDTH_M)]
    boolean(lane, prism(*corners), "UNION", materials.wood)


def build_cup():
    materials = Materials()
    lane = straight(materials)
    depth = CUP_DEPTH_M + CUTTER_MARGIN_M
    cutter = bmesh.new()
    bmesh.ops.create_cone(
        cutter,
        cap_ends=True,
        segments=CUP_SEGMENTS,
        radius1=CUP_RADIUS_M,
        radius2=CUP_RADIUS_M,
        depth=depth,
        matrix=Matrix.Translation((0.0, 0.0, BASE_HEIGHT_M - CUP_DEPTH_M + depth / 2)),
    )
    boolean(lane, cutter, "DIFFERENCE", materials.stone)
    decor = collection("Decor")
    bottom = BASE_HEIGHT_M - CUP_DEPTH_M
    top = BASE_HEIGHT_M + POLE_HEIGHT_M
    pole = rod(Vector((0.0, 0.0, bottom)), Vector((0.0, 0.0, top)), POLE_RADIUS_M)
    add_object("pole", pole, plain_material("pole", POLE_COLOR), within=decor)
    cloth = box(FLAG_SIZE_M, (FLAG_SIZE_M[0] / 2, 0.0, top - FLAG_SIZE_M[2] / 2))
    add_object("flag", cloth, plain_material("flag", FLAG_CLOTH), smooth=False, within=decor)


def build_post():
    materials = Materials()
    straight(materials)
    plinth_radius, plinth_height = POST_PLINTH
    shaft_radius, shaft_height = POST_SHAFT
    cap_radius, cap_height = POST_CAP
    roof_radius, roof_height = ROOF
    felt = BASE_HEIGHT_M
    cap_top = felt + shaft_height + cap_height
    lamp_center = cap_top + LAMP_RADIUS_M
    roof_bottom = lamp_center + LAMP_RADIUS_M
    post = [
        Ring(0, felt),
        Ring(plinth_radius, felt, sharp=True),
        Ring(plinth_radius, felt + plinth_height, sharp=True),
        Ring(shaft_radius, felt + plinth_height, sharp=True),
        Ring(shaft_radius, felt + shaft_height, sharp=True),
        Ring(cap_radius, felt + shaft_height, sharp=True),
        Ring(cap_radius, cap_top, sharp=True),
        Ring(0, cap_top),
    ]
    decor = collection("Decor")
    add_object("post", lathe(post, POST_SEGMENTS), materials.stone, smooth=False, within=decor)
    lamp = [Ring(0, lamp_center - LAMP_RADIUS_M)]
    for step in range(1, LAMP_STEPS):
        angle = step / LAMP_STEPS * math.pi
        lamp.append(Ring(LAMP_RADIUS_M * math.sin(angle), lamp_center - LAMP_RADIUS_M * math.cos(angle)))
    lamp.append(Ring(0, lamp_center + LAMP_RADIUS_M))
    add_object("lamp", lathe(lamp, ROUND_SEGMENTS), glow_material("lamp", LAMP_GLOW), within=decor)
    roof = [Ring(0, roof_bottom), Ring(roof_radius, roof_bottom, sharp=True), Ring(0, roof_bottom + roof_height)]
    add_object("roof", lathe(roof, POST_SEGMENTS), materials.stone, smooth=False, within=decor)
    # What the ball meets: a box around the post, up to its roof.
    height = roof_bottom + roof_height - felt
    side = POST_COLLISION_SIDE_M
    stand_in = box((side, side, height), (0.0, 0.0, felt + height / 2))
    add_object("post_collision", stand_in, materials.stone, smooth=False, within=collection("Collision"))


def build_tree():
    # The wood is a surface of the collision: the whole stand-in's, as it collides.
    wood = wood_material(grain_scale=TRUNK_GRAIN_SCALE)
    foliage = plain_material("foliage", FOLIAGE)
    trunk_foot, trunk_top, trunk_height = TREE_TRUNK
    parts = (
        ("", 0.0, collection("Decor"), foliage),
        ("_stand_in", TREE_STAND_IN_INSET_M, collection("Collision"), wood),
    )
    for suffix, inset, within, leaves in parts:
        trunk = frustum(trunk_foot, trunk_top, 0.0, trunk_height, inset)
        add_object(f"trunk{suffix}", trunk, wood, smooth=False, within=within)
        for index, (radius, bottom, tip) in enumerate(TREE_FOLIAGE):
            cone = frustum(radius, 0.0, bottom, tip, inset)
            add_object(f"foliage_{index}{suffix}", cone, leaves, smooth=False, within=within)


# Parts.


def frustum(bottom_radius, top_radius, bottom, top, inset):
    """A solid of revolution around Z, from a disc of `bottom_radius` at `bottom` narrowing to one of `top_radius`
    at `top`, or to a tip if that is 0; `inset` inside that shape all around."""
    profile = [Ring(0, bottom + inset), Ring(bottom_radius - inset, bottom + inset, sharp=True)]
    if top_radius > inset:
        profile.append(Ring(top_radius - inset, top - inset, sharp=True))
    profile.append(Ring(0, top - inset))
    return lathe(profile, TREE_SEGMENTS)



class Materials:
    """The kit's materials, made in the file being built: their names are the surfaces of the collision."""

    def __init__(self):
        self.felt = grain_material("felt", FELT, periodic_m=TILE_M, grain_per_m=FELT_GRAIN_PER_M, bump_m=FELT_BUMP_M)
        self.stone = grain_material("stone", STONE, periodic_m=TILE_M)
        self.wood = wood_material(grain_scale=RAIL_GRAIN_SCALE)


def straight(materials):
    """A straight lane across the tile, and its bleeds at both ends. Returns the lane."""
    lane = stretch("lane", materials, (-HALF_TILE_M, HALF_TILE_M), BASE_HEIGHT_M)
    bleed(materials, "bleed.south", south_bleed(), BASE_HEIGHT_M)
    bleed(materials, "bleed.north", north_bleed(), BASE_HEIGHT_M)
    return lane


def stretch(name, materials, y_range, height, rails=(True, True), within=None):
    """A stretch of lane from `y_range[0]` to `y_range[1]`, across the tile: a stone base `height` high with felt on
    top, and the rails `rails` asks for, at -X then +X."""
    start, end = y_range
    base = box((TILE_M, end - start, height), (0.0, (start + end) / 2, height / 2))
    base.normal_update()
    for face in base.faces:
        # The base's materials: felt on top, stone elsewhere.
        face.material_index = 0 if face.normal.z > 0.5 else 1
    lane = add_object(name, base, [materials.felt, materials.stone], smooth=False, within=within)
    for side, is_wanted in zip((-1, 1), rails):
        if is_wanted:
            center = (side * (HALF_TILE_M - RAIL_WIDTH_M / 2), (start + end) / 2, height + RAIL_HEIGHT_M / 2)
            boolean(lane, box((RAIL_WIDTH_M, end - start, RAIL_HEIGHT_M), center), "UNION", materials.wood)
    return lane


def bleed(materials, name, y_range, height, turn=0.0):
    """The lane's stretch over `y_range`, its felt at `height` at the tile's edge, falling by `BLEED_DROP_M` to its
    end, turned by `turn` radians about Z: rendered under a neighbor, not collided."""
    part = stretch(name, materials, y_range, height, within=collection("Decor"))
    # It keeps the shading it had before its fall, the neighbor's flat lane's: where the two sprites meet, each
    # shows the other's edge every other pixel, at the same depth, and a tilted normal there would draw the joint.
    shading = [corner.vector.copy() for corner in part.data.corner_normals]
    for vertex in part.data.vertices:
        if vertex.co.z > 0:
            vertex.co.z -= BLEED_DROP_M * (abs(vertex.co.y) - HALF_TILE_M) / BLEED_M
    part.data.normals_split_custom_set(shading)
    part.rotation_euler = (0.0, 0.0, turn)


def south_bleed():
    return (-HALF_TILE_M - BLEED_M, -HALF_TILE_M)


def north_bleed():
    return (HALF_TILE_M, HALF_TILE_M + BLEED_M)


def rail_center_z():
    """The height of a rail's center, on the flat lane."""
    return BASE_HEIGHT_M + RAIL_HEIGHT_M / 2


def chamfer():
    """The turn's outer corner, between its rails: a prism of rail height whose face at 45° faces the lane."""
    inner = HALF_TILE_M - RAIL_WIDTH_M
    corner = [(-inner, inner - CHAMFER_M), (-inner + CHAMFER_M, inner), (-inner, inner)]
    bottom, top = BASE_HEIGHT_M, BASE_HEIGHT_M + RAIL_HEIGHT_M
    return prism([(x, y, bottom) for x, y in corner], [(x, y, top) for x, y in corner])


def prism(first, second):
    """A closed solid between two triangles: `second`'s corners matching `first`'s, each joined to it."""
    mesh = bmesh.new()
    ends = [[mesh.verts.new(corner) for corner in triangle] for triangle in (first, second)]
    mesh.faces.new(ends[0])
    mesh.faces.new(ends[1])
    for index in range(3):
        following = (index + 1) % 3
        mesh.faces.new([ends[0][index], ends[0][following], ends[1][following], ends[1][index]])
    bmesh.ops.recalc_face_normals(mesh, faces=mesh.faces)
    return mesh


def box(size, center):
    """A box of this size centered on `center`, its edges sharp."""
    return box_mesh(size, Matrix.Translation(center), 0.0)


def plain_material(name, color):
    """A plain matte color."""
    shader = Shader(name)
    shader.set("Base Color", (*color, 1.0))
    shader.set("Roughness", PLAIN_ROUGHNESS)
    return shader.material


def glow_material(name, color):
    """Light alone: black and matte, glowing `color`."""
    shader = Shader(name)
    shader.set("Base Color", (0.0, 0.0, 0.0, 1.0))
    shader.set("Roughness", 1.0)
    shader.set("Emission Color", (*color, 1.0))
    shader.set("Emission Strength", 1.0)
    return shader.material


main()
