"""Builds Fresnel's test scene: static props made of primitives, each showing a kind of material, to develop and
judge lighting on.

Run by `fresnel_tools test-scene <directory>` (docs/asset-pipeline.md), which starts Blender as:

    blender --background --factory-startup --python test_scene.py -- <directory>

Each prop is written to its own Blender file in the directory, `<prop>.blend`, since the render script renders a
whole file as one model. Every prop follows its conventions: it stands on the origin, without armature or action,
so that it renders as one animation of one frame (`static`).

- `ground`: a tile of rough stone flags, which tiles seamlessly on a grid of `TILE_PERIOD_M`.
- `pillar`: a fluted stone column with a chipped plinth: its grooves show the normals and the ambient occlusion.
- `brazier`: a bowl of worn metal on a tripod, holding embers and an emissive fire.
- `ball`: a ball of polished metal on a stone pedestal.
- `barrel`: wooden staves bound by worn metal hoops: roughness and metal that vary over one surface.
- `orb`: a glowing ball of magic, the projectile of the showcase demo: emission alone, white at its heart, blue at its
  rim. Unlike the others it is centered on the origin, not standing on it: it flies.
"""

import math
import os
import random
import sys

import bmesh
import bpy
from mathutils import Euler, Matrix, Vector

# Segments around a round part: enough that its outline looks round at the sprites' scale.
ROUND_SEGMENTS = 64
# Segments around a small round part (a leg, a hoop's section).
SMALL_ROUND_SEGMENTS = 16
# Segments of a bevel's rounding, and its profile: Blender's round one.
BEVEL_SEGMENTS = 3
BEVEL_ROUND_PROFILE = 0.5
# Seed of the props' random variations: the same props at every build.
SEED = 7

# Ground: square flags in rows, each row shifted by half a flag. The pattern repeats every `TILE_PERIOD_M`, and the
# tile is that square, centered on the origin: tiles placed on a grid of that period continue each other. Each tile
# reaches `TILE_BLEED_M` under its neighbors on every side, so that no gap shows between two tiles drawn at
# positions between pixels; what overlaps is the same stone in both. The pattern is shifted by a quarter of a flag
# along the rows, so that the tile's edges cut through flags, never along a joint: the ambient occlusion of a joint
# would change where its other side is missing.
TILE_PERIOD_M = 2.0
TILE_BLEED_M = 0.05
FLAG_SIZE_M = 1.0
FLAG_THICKNESS_M = 0.12
FLAG_JOINT_M = 0.03
FLAG_BEVEL_M = 0.02
FLAG_ROW_SHIFT_M = 0.25
# How much each flag stands out from the others: height and tilt.
FLAG_HEIGHT_JITTER_M = 0.006
FLAG_TILT_JITTER_DEG = 0.8
# How far a flag's color strays from the stone's, as a fraction of its brightness.
FLAG_SHADE_JITTER = 0.25

# Pillar, from the ground up: a square plinth, a round base, a fluted shaft, a flared capital, a square abacus.
PLINTH_SIZE_M = 0.9
PLINTH_HEIGHT_M = 0.22
PLINTH_BEVEL_M = 0.03
# The chip knocked off a corner of the plinth: a turned cube this wide, centered on the corner.
PLINTH_CHIP_M = 0.16
# How far the chipping cube leans on two of its axes, in degrees: about on its corner.
PLINTH_CHIP_TILT_DEG = (30.0, 50.0)
BASE_RADIUS_M = 0.38
BASE_HEIGHT_M = 0.1
SHAFT_RADIUS_M = 0.3
SHAFT_HEIGHT_M = 2.3
FLUTES = 16
FLUTE_DEPTH_M = 0.03
# Share of each flute's span that is hollowed out; the rest is the flat ridge between two flutes.
FLUTE_SHARE = 0.8
# Segments around the shaft: enough for each flute to be round.
SHAFT_SEGMENTS = FLUTES * 16
CAPITAL_RADIUS_M = 0.41
CAPITAL_HEIGHT_M = 0.13
ABACUS_SIZE_M = 0.86
ABACUS_HEIGHT_M = 0.16
# Profile segments of the round base's and the capital's curves.
MOULDING_STEPS = 8

# Brazier: a bowl on three legs bound by a ring, embers in the bowl, flames above them.
BOWL_RADIUS_M = 0.32
BOWL_THICKNESS_M = 0.025
BOWL_CENTER_HEIGHT_M = 0.95
BOWL_RIM_RADIUS_M = 0.022
# Profile segments of the bowl, from its bottom to its rim.
BOWL_STEPS = 16
LEGS = 3
LEG_RADIUS_M = 0.022
LEG_FOOT_SPREAD_M = 0.34
LEG_TOP_SPREAD_M = 0.2
LEG_TOP_HEIGHT_M = 0.72
LEG_RING_HEIGHT_M = 0.35
LEG_RING_SECTION_M = 0.014
EMBERS = 14
EMBER_RADIUS_M = (0.045, 0.075)
# How much each ember is stretched across and flattened: lumps rather than balls.
EMBER_STRETCH = (0.8, 1.2)
EMBER_FLATTEN = (0.6, 0.9)
# Height of the embers' heap, below the bowl's center.
EMBERS_DEPTH_M = 0.06
# Flames: height, widest radius, where they stand around the center and how far, how much they lean out.
FLAMES = (
    (0.62, 0.15, 0.0, 0.0),
    (0.42, 0.1, 0.12, 15.0),
    (0.38, 0.09, 0.13, 15.0),
    (0.45, 0.1, 0.11, 12.0),
    (0.3, 0.08, 0.17, 20.0),
)
# Profile segments of a flame, from its root to its tip.
FLAME_STEPS = 16
# How a flame's outline waves around it: lobes, their depth as a fraction of the radius, their twist per meter.
FLAME_LOBES = 3
FLAME_LOBE_DEPTH = 0.18
FLAME_TWIST_PER_M = 9.0
# A flame's shape: where it is widest, as a fraction of its height, and how sharply it thins to its tip (1 is a
# cone, less is rounder).
FLAME_WIDEST_AT = 0.3
FLAME_TIP_SHARPNESS = 0.7

# Ball: polished metal on a square stone pedestal.
BALL_RADIUS_M = 0.3
PEDESTAL_SIZE_M = 0.5
PEDESTAL_HEIGHT_M = 0.65
PEDESTAL_BEVEL_M = 0.02
# How deep the ball sits in the pedestal's top, so that it rests on it rather than touching a point.
BALL_SEAT_M = 0.02
# Profile segments of the ball, from pole to pole.
BALL_STEPS = 32

# Barrel: staves bulging at the middle, grooves between them, a lid sunk in the top, four hoops.
BARREL_HEIGHT_M = 0.9
BARREL_END_RADIUS_M = 0.26
BARREL_MIDDLE_RADIUS_M = 0.31
STAVES = 14
STAVE_GROOVE_WIDTH_M = 0.012
STAVE_GROOVE_DEPTH_M = 0.006
# Segments around the barrel: enough for each groove to be round.
BARREL_SEGMENTS = STAVES * 32
# Profile segments of the staves, from bottom to top.
BARREL_STEPS = 16
LID_INSET_M = 0.025
LID_DEPTH_M = 0.02
HOOP_HEIGHTS_M = (0.08, 0.25, BARREL_HEIGHT_M - 0.25, BARREL_HEIGHT_M - 0.08)
HOOP_WIDTH_M = 0.045
HOOP_THICKNESS_M = 0.008
# How far a hoop's inside sinks into the staves, so that no gap shows under it.
HOOP_SINK_M = 0.003

# Orb: a ball of light, centered on the origin.
ORB_RADIUS_M = 0.12
# Profile segments of the orb, from pole to pole.
ORB_STEPS = 16

# Materials: colors are linear RGB.
# Where a fractal noise mostly lies, between 0 and 1: colors and roughness that follow one are spread over it.
NOISE_RANGE = (0.3, 0.7)
STONE = {"light": (0.42, 0.4, 0.37), "dark": (0.24, 0.23, 0.22), "roughness": (0.8, 0.95)}
FLAGSTONE = {"light": (0.34, 0.34, 0.35), "dark": (0.18, 0.18, 0.19), "roughness": (0.75, 0.95)}
# Features of the stone's grain, per meter, and the depth of its bumps, in meters. Its octaves (each twice as fine
# as the previous) stop above the sprites' pixels (64 per meter): finer bumps would only flicker from pixel to pixel.
STONE_GRAIN_PER_M = 6.0
STONE_GRAIN_OCTAVES = 3.0
STONE_BUMP_M = 0.015
IRON = (0.4, 0.38, 0.36)
RUST = (0.33, 0.13, 0.05)
# Roughness of bare iron, and of rust.
WORN_METAL_ROUGHNESS = (0.35, 0.9)
# Rust patches: their scale per meter, and the band of the noise where iron turns to rust.
RUST_PER_M = 4.0
RUST_OCTAVES = 6.0
RUST_EDGE = (0.5, 0.62)
POLISHED_METAL = (0.95, 0.93, 0.88)
POLISHED_METAL_ROUGHNESS = 0.1
WOOD_LIGHT = (0.3, 0.17, 0.08)
WOOD_DARK = (0.16, 0.08, 0.035)
WOOD_ROUGHNESS = (0.55, 0.75)
# The wood's grain: fine across the staves, long along them, without octaves finer than the sprites' pixels.
WOOD_GRAIN_SCALE = (40.0, 40.0, 2.0)
WOOD_GRAIN_OCTAVES = 1.0
WOOD_BUMP_M = 0.002
# How far a stave's color strays from the wood's, as a fraction of its brightness.
STAVE_SHADE_JITTER = 0.2
# Fire, from root to tip: the colors it glows.
FIRE = ((0.0, (1.0, 0.85, 0.45)), (0.45, (1.0, 0.42, 0.06)), (1.0, (0.75, 0.1, 0.01)))
EMBER = (0.035, 0.03, 0.025)
EMBER_ROUGHNESS = 0.9
EMBER_GLOW = (1.0, 0.18, 0.02)
# Glowing cracks of the embers: their scale per meter, and the band of the noise where they glow.
EMBER_GLOW_PER_M = 30.0
EMBER_GLOW_OCTAVES = 1.0
EMBER_GLOW_EDGE = (0.45, 0.65)
# The orb's glow, from its heart (seen face on, Layer Weight's facing at 0) to its rim (seen edge on, at 1).
# Facing stays low over most of the disc: the white heart is its middle fifth, the rest goes blue.
ORB_GLOW = ((0.0, (1.0, 1.0, 1.0)), (0.1, (0.55, 0.8, 1.0)), (0.4, (0.1, 0.35, 1.0)))

# The face attribute giving each flag or stave its shade, from -1 to 1.
SHADE_ATTRIBUTE = "shade"


def main():
    directory = sys.argv[sys.argv.index("--") + 1]
    os.makedirs(directory, exist_ok=True)
    for name, build in (
        ("ground", build_ground),
        ("pillar", build_pillar),
        ("brazier", build_brazier),
        ("ball", build_ball),
        ("barrel", build_barrel),
        ("orb", build_orb),
    ):
        bpy.ops.wm.read_factory_settings(use_empty=True)
        build(random.Random(SEED))
        path = os.path.join(directory, f"{name}.blend")
        bpy.ops.wm.save_as_mainfile(filepath=path)
        print(f"fresnel:info:test scene's {name} written to `{path}`", flush=True)


# Props.


def build_ground(rng):
    """Rows of flags along X, one meter apart along Y, cut to the tile and its bleed. A flag and its copies one
    period away are the same: same height, tilt and shade."""
    mesh = bmesh.new()
    shade = mesh.faces.layers.float.new(SHADE_ATTRIBUTE)
    reach = TILE_PERIOD_M / 2 + TILE_BLEED_M
    periods = round(TILE_PERIOD_M / FLAG_SIZE_M)
    shades = iter(spread_shades(periods**2, rng))
    flags = {}
    # Rows from the one cut by the tile's near edge to the one cut by its far edge.
    for row in range(-periods, periods + 1):
        y = row * FLAG_SIZE_M
        shift = FLAG_ROW_SHIFT_M + (row % 2) * FLAG_SIZE_M / 2
        for column in range(-periods - 1, periods + 1):
            x = column * FLAG_SIZE_M + shift
            key = (column % periods, row % periods)
            if key not in flags:
                tilt = [math.radians(rng.uniform(-FLAG_TILT_JITTER_DEG, FLAG_TILT_JITTER_DEG)) for _ in "xy"]
                flags[key] = (
                    rng.uniform(-FLAG_HEIGHT_JITTER_M, FLAG_HEIGHT_JITTER_M),
                    Euler(tilt + [0]),
                    next(shades),
                )
            height, tilt, flag_shade = flags[key]
            size = FLAG_SIZE_M - FLAG_JOINT_M
            placement = Matrix.Translation((x, y, height - FLAG_THICKNESS_M / 2)) @ tilt.to_matrix().to_4x4()
            faces = add_box(mesh, (size, size, FLAG_THICKNESS_M), placement, FLAG_BEVEL_M)
            for face in faces:
                face[shade] = flag_shade
    ground = add_object("ground", mesh, flagstone_material(), smooth=False)
    # Only what lies within the tile and its bleed: a box as high as the flags, and more.
    cutter_height = 4 * FLAG_THICKNESS_M
    boolean(ground, box_mesh((2 * reach, 2 * reach, cutter_height), Matrix(), 0.0), "INTERSECT")


def build_pillar(rng):
    stone = stone_material("stone", STONE, periodic_m=None)
    plinth = add_object(
        "plinth",
        box_mesh(
            (PLINTH_SIZE_M, PLINTH_SIZE_M, PLINTH_HEIGHT_M),
            Matrix.Translation((0, 0, PLINTH_HEIGHT_M / 2)),
            PLINTH_BEVEL_M,
        ),
        stone,
        smooth=False,
    )
    # A cube standing on one of its corners, sunk into a corner of the plinth's top.
    corner = Vector((PLINTH_SIZE_M / 2, -PLINTH_SIZE_M / 2, PLINTH_HEIGHT_M))
    tilt = [math.radians(rng.uniform(*PLINTH_CHIP_TILT_DEG)) for _ in "xy"]
    chip_turn = Euler(tilt + [rng.uniform(0, math.pi / 2)]).to_matrix().to_4x4()
    boolean(plinth, box_mesh((PLINTH_CHIP_M,) * 3, Matrix.Translation(corner) @ chip_turn, 0.0), "DIFFERENCE")

    base_bottom = PLINTH_HEIGHT_M
    shaft_bottom = base_bottom + BASE_HEIGHT_M
    # The round base: a quarter round from its widest at the bottom to the shaft's radius at the top.
    base = [Ring(0, base_bottom), Ring(BASE_RADIUS_M, base_bottom, sharp=True)]
    for step in range(1, MOULDING_STEPS + 1):
        angle = step / MOULDING_STEPS * math.pi / 2
        radius = SHAFT_RADIUS_M + (BASE_RADIUS_M - SHAFT_RADIUS_M) * math.cos(angle)
        base.append(Ring(radius, base_bottom + BASE_HEIGHT_M * math.sin(angle)))
    base[-1].sharp = True
    base.append(Ring(0, shaft_bottom))
    add_object("base", lathe(base, ROUND_SEGMENTS), stone)

    shaft_top = shaft_bottom + SHAFT_HEIGHT_M
    shaft = [
        Ring(0, shaft_bottom),
        Ring(SHAFT_RADIUS_M, shaft_bottom, sharp=True, modulated=True),
        Ring(SHAFT_RADIUS_M, shaft_top, sharp=True, modulated=True),
        Ring(0, shaft_top),
    ]
    add_object("shaft", lathe(shaft, SHAFT_SEGMENTS, flute), stone)

    # The capital flares from the shaft's radius to its own, curving outwards like a bowl.
    abacus_bottom = shaft_top + CAPITAL_HEIGHT_M
    capital = [Ring(0, shaft_top), Ring(SHAFT_RADIUS_M, shaft_top, sharp=True)]
    for step in range(1, MOULDING_STEPS + 1):
        rise = step / MOULDING_STEPS
        radius = SHAFT_RADIUS_M + (CAPITAL_RADIUS_M - SHAFT_RADIUS_M) * rise**2
        capital.append(Ring(radius, shaft_top + CAPITAL_HEIGHT_M * rise))
    capital[-1].sharp = True
    capital.append(Ring(0, abacus_bottom))
    add_object("capital", lathe(capital, ROUND_SEGMENTS), stone)

    abacus = Matrix.Translation((0, 0, abacus_bottom + ABACUS_HEIGHT_M / 2))
    abacus_mesh = box_mesh((ABACUS_SIZE_M, ABACUS_SIZE_M, ABACUS_HEIGHT_M), abacus, PLINTH_BEVEL_M)
    add_object("abacus", abacus_mesh, stone, smooth=False)


def flute(radius, angle, _height):
    """The shaft's radius at this angle: hollowed by a round flute, with a flat ridge between two."""
    span = 2 * math.pi / FLUTES
    # From -1 to 1 across the hollow part of the flute this angle lies in.
    across = ((angle % span) / span - 0.5) * 2 / FLUTE_SHARE
    if abs(across) >= 1:
        return radius
    return radius - FLUTE_DEPTH_M * math.sqrt(1 - across**2)


def build_brazier(rng):
    metal = worn_metal_material()
    # The bowl: half a sphere, outside up to the rim, then inside down to the bottom.
    outer = BOWL_RADIUS_M
    inner = BOWL_RADIUS_M - BOWL_THICKNESS_M
    bowl = [Ring(0, BOWL_CENTER_HEIGHT_M - outer)]
    for step in range(1, BOWL_STEPS + 1):
        angle = step / BOWL_STEPS * math.pi / 2
        bowl.append(Ring(outer * math.sin(angle), BOWL_CENTER_HEIGHT_M - outer * math.cos(angle)))
    bowl[-1].sharp = True
    for step in range(BOWL_STEPS, 0, -1):
        angle = step / BOWL_STEPS * math.pi / 2
        bowl.append(Ring(inner * math.sin(angle), BOWL_CENTER_HEIGHT_M - inner * math.cos(angle)))
    bowl[-BOWL_STEPS].sharp = True
    bowl.append(Ring(0, BOWL_CENTER_HEIGHT_M - inner))
    add_object("bowl", lathe(bowl, ROUND_SEGMENTS), metal)
    add_object("rim", hoop(BOWL_RADIUS_M - BOWL_THICKNESS_M / 2, BOWL_CENTER_HEIGHT_M, BOWL_RIM_RADIUS_M), metal)

    for leg in range(LEGS):
        heading = leg * 2 * math.pi / LEGS
        outwards = Vector((math.sin(heading), math.cos(heading), 0))
        foot = outwards * LEG_FOOT_SPREAD_M
        top = outwards * LEG_TOP_SPREAD_M + Vector((0, 0, LEG_TOP_HEIGHT_M))
        add_object(f"leg.{leg}", rod(foot, top, LEG_RADIUS_M), metal)
    ring_spread = LEG_FOOT_SPREAD_M + (LEG_TOP_SPREAD_M - LEG_FOOT_SPREAD_M) * LEG_RING_HEIGHT_M / LEG_TOP_HEIGHT_M
    add_object("leg_ring", hoop(ring_spread, LEG_RING_HEIGHT_M, LEG_RING_SECTION_M), metal)

    embers = bmesh.new()
    heap_top = BOWL_CENTER_HEIGHT_M - EMBERS_DEPTH_M
    for _ in range(EMBERS):
        radius = rng.uniform(*EMBER_RADIUS_M)
        height = heap_top - rng.uniform(0, EMBERS_DEPTH_M)
        # Within the bowl at that height, an ember's radius from its side.
        room = math.sqrt(max(inner**2 - (BOWL_CENTER_HEIGHT_M - height) ** 2, 0)) - radius
        along = rng.uniform(0, 2 * math.pi)
        distance = room * math.sqrt(rng.uniform(0, 1))
        lumpy = Matrix.Diagonal(
            (rng.uniform(*EMBER_STRETCH), rng.uniform(*EMBER_STRETCH), rng.uniform(*EMBER_FLATTEN), 1)
        )
        turn = Euler([rng.uniform(0, math.tau) for _ in "xyz"]).to_matrix().to_4x4()
        at = Matrix.Translation((distance * math.sin(along), distance * math.cos(along), height))
        bmesh.ops.create_icosphere(embers, subdivisions=1, radius=radius, matrix=at @ turn @ lumpy)
    add_object("embers", embers, ember_material(), smooth=False)

    fire = fire_material()
    for index, (height, radius, distance, lean_deg) in enumerate(FLAMES):
        heading = index * 2 * math.pi / len(FLAMES)
        root = Vector((distance * math.sin(heading), distance * math.cos(heading), heap_top - EMBERS_DEPTH_M / 2))
        steps = []
        for step in range(FLAME_STEPS + 1):
            along = step / FLAME_STEPS
            # Round at its root, widest a quarter of the way up, then thinning to a point.
            steps.append(Ring(radius * flame_width(along), height * along, modulated=True))
        flame = add_object(f"flame.{index}", lathe(steps, ROUND_SEGMENTS, flicker), fire)
        # Leaning out from the center, away from it.
        flame.rotation_euler = (math.radians(-lean_deg), 0, -heading)
        flame.location = root


def flame_width(along):
    """A flame's radius at this fraction of its height, as a fraction of its widest."""
    return math.sin(math.pi / 2 * min(along / FLAME_WIDEST_AT, 1)) * (1 - along) ** FLAME_TIP_SHARPNESS


def flicker(radius, angle, height):
    """A flame's radius at this angle: lobes waving around it, twisting as it rises."""
    return radius * (1 + FLAME_LOBE_DEPTH * math.sin(FLAME_LOBES * angle + FLAME_TWIST_PER_M * height))


def build_ball(_rng):
    stone = stone_material("stone", STONE, periodic_m=None)
    pedestal = Matrix.Translation((0, 0, PEDESTAL_HEIGHT_M / 2))
    pedestal_mesh = box_mesh((PEDESTAL_SIZE_M, PEDESTAL_SIZE_M, PEDESTAL_HEIGHT_M), pedestal, PEDESTAL_BEVEL_M)
    add_object("pedestal", pedestal_mesh, stone, smooth=False)
    bottom = PEDESTAL_HEIGHT_M - BALL_SEAT_M
    ball = []
    for step in range(BALL_STEPS + 1):
        angle = step / BALL_STEPS * math.pi
        ball.append(Ring(BALL_RADIUS_M * math.sin(angle), bottom + BALL_RADIUS_M * (1 - math.cos(angle))))
    add_object("ball", lathe(ball, ROUND_SEGMENTS), polished_metal_material())


def build_orb(_rng):
    orb = []
    for step in range(ORB_STEPS + 1):
        angle = step / ORB_STEPS * math.pi
        orb.append(Ring(ORB_RADIUS_M * math.sin(angle), -ORB_RADIUS_M * math.cos(angle)))
    add_object("orb", lathe(orb, ROUND_SEGMENTS), orb_material())


def build_barrel(rng):
    lid_height = BARREL_HEIGHT_M - LID_DEPTH_M
    staves = [Ring(0, 0), Ring(BARREL_END_RADIUS_M, 0, sharp=True, modulated=True)]
    for step in range(1, BARREL_STEPS):
        height = step / BARREL_STEPS * BARREL_HEIGHT_M
        staves.append(Ring(barrel_radius(height), height, modulated=True))
    staves += [
        Ring(BARREL_END_RADIUS_M, BARREL_HEIGHT_M, sharp=True, modulated=True),
        Ring(BARREL_END_RADIUS_M - LID_INSET_M, BARREL_HEIGHT_M, sharp=True),
        Ring(BARREL_END_RADIUS_M - LID_INSET_M, lid_height, sharp=True),
        Ring(0, lid_height),
    ]
    mesh = lathe(staves, BARREL_SEGMENTS, stave_groove)
    # Each stave its shade, from the angle of its faces' centers.
    shades = spread_shades(STAVES, rng)
    shade = mesh.faces.layers.float.new(SHADE_ATTRIBUTE)
    for face in mesh.faces:
        center = face.calc_center_median()
        angle = math.atan2(center.y, center.x) % math.tau
        face[shade] = shades[int(angle / math.tau * STAVES) % STAVES]
    add_object("barrel", mesh, wood_material())

    metal = worn_metal_material()
    for index, height in enumerate(HOOP_HEIGHTS_M):
        bottom = height - HOOP_WIDTH_M / 2
        top = height + HOOP_WIDTH_M / 2
        band = [
            Ring(barrel_radius(bottom) - HOOP_SINK_M, bottom, sharp=True),
            Ring(barrel_radius(bottom) + HOOP_THICKNESS_M, bottom, sharp=True),
            Ring(barrel_radius(top) + HOOP_THICKNESS_M, top, sharp=True),
            Ring(barrel_radius(top) - HOOP_SINK_M, top, sharp=True),
        ]
        add_object(f"hoop.{index}", lathe(band, ROUND_SEGMENTS, is_closed=True), metal)


def spread_shades(count, rng):
    """Shades for `count` parts, from -1 to 1, evenly spread so that neighbors differ, in a random order."""
    shades = [2 * index / (count - 1) - 1 for index in range(count)]
    rng.shuffle(shades)
    return shades


def barrel_radius(height):
    """The staves' radius at this height: widest at the middle, a parabola."""
    middle = 2 * height / BARREL_HEIGHT_M - 1
    return BARREL_END_RADIUS_M + (BARREL_MIDDLE_RADIUS_M - BARREL_END_RADIUS_M) * (1 - middle**2)


def stave_groove(radius, angle, _height):
    """The staves' radius at this angle: a round groove where two staves meet."""
    span = 2 * math.pi / STAVES
    # Meters from the nearest joint between two staves, along the surface.
    from_joint = abs((angle + span / 2) % span - span / 2) * radius
    across = 2 * from_joint / STAVE_GROOVE_WIDTH_M
    if across >= 1:
        return radius
    return radius - STAVE_GROOVE_DEPTH_M * math.sqrt(1 - across**2)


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


def add_object(name, mesh, material, smooth=True):
    """An object of the scene, from a mesh built with bmesh, with its material. Its faces are smooth, except
    along the edges marked sharp, or flat: a box's large faces would bend towards its rounded edges."""
    data = bpy.data.meshes.new(name)
    mesh.to_mesh(data)
    mesh.free()
    if smooth:
        data.shade_smooth()
    if material is not None:
        data.materials.append(material)
    obj = bpy.data.objects.new(name, data)
    bpy.context.scene.collection.objects.link(obj)
    return obj


def boolean(obj, cutter_mesh, operation):
    """Applies a boolean operation of a cutter made of `cutter_mesh` on `obj`. The faces the cut leaves on `obj`
    take the cutter's shading: the cutter is flat, or they would bend towards each other near their shared edges,
    unlike the flat cut through a solid they stand for."""
    cutter = add_object("cutter", cutter_mesh, None, smooth=False)
    modifier = obj.modifiers.new("boolean", "BOOLEAN")
    modifier.operation = operation
    modifier.solver = "EXACT"
    modifier.object = cutter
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


def stone_material(name, colors, periodic_m, shade_jitter=0.0):
    """Rough stone: two colors blended by a noise, its roughness and bumps following the same noise. With
    `periodic_m`, the noise repeats every that many meters along X and Y; with `shade_jitter`, each face is
    brightened or darkened by up to that fraction, as its shade attribute says."""
    shader = Shader(name)
    coordinates = shader.coordinates()
    if periodic_m is None:
        grain = shader.noise(coordinates, STONE_GRAIN_PER_M, STONE_GRAIN_OCTAVES)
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
        grain = shader.noise(point.outputs[0], STONE_GRAIN_PER_M, STONE_GRAIN_OCTAVES, w=circles[3])
    color = shader.ramp(grain, tuple(zip(NOISE_RANGE, (colors["dark"], colors["light"]))))
    if shade_jitter:
        color = shader.shaded(color, shade_jitter)
    shader.set("Base Color", color)
    # Darker hollows are rougher.
    shader.set("Roughness", shader.map_range(grain, NOISE_RANGE, colors["roughness"][::-1]))
    shader.set("Metallic", 0.0)
    shader.bump(grain, STONE_BUMP_M)
    return shader.material


def flagstone_material():
    """The ground's stone: its grain repeats with the tile, and each flag has its shade."""
    return stone_material("flagstone", FLAGSTONE, periodic_m=TILE_PERIOD_M, shade_jitter=FLAG_SHADE_JITTER)


def worn_metal_material():
    """Iron with patches of rust: where it rusts, it is no longer metal, and rougher."""
    shader = Shader("worn_metal")
    rust = shader.map_range(shader.noise(shader.coordinates(), RUST_PER_M, RUST_OCTAVES), RUST_EDGE, (0.0, 1.0))
    shader.set("Base Color", shader.ramp(rust, ((0.0, IRON), (1.0, RUST))))
    shader.set("Metallic", shader.math("SUBTRACT", 1.0, rust))
    shader.set("Roughness", shader.map_range(rust, (0.0, 1.0), WORN_METAL_ROUGHNESS))
    return shader.material


def polished_metal_material():
    shader = Shader("polished_metal")
    shader.set("Base Color", (*POLISHED_METAL, 1.0))
    shader.set("Metallic", 1.0)
    shader.set("Roughness", POLISHED_METAL_ROUGHNESS)
    return shader.material


def wood_material():
    """Wood whose grain runs along the staves, each stave of its own shade."""
    shader = Shader("wood")
    grain = shader.noise(shader.scaled(shader.coordinates(), WOOD_GRAIN_SCALE), 1.0, WOOD_GRAIN_OCTAVES)
    color = shader.ramp(grain, tuple(zip(NOISE_RANGE, (WOOD_DARK, WOOD_LIGHT))))
    shader.set("Base Color", shader.shaded(color, STAVE_SHADE_JITTER))
    shader.set("Metallic", 0.0)
    shader.set("Roughness", shader.map_range(grain, NOISE_RANGE, WOOD_ROUGHNESS[::-1]))
    shader.bump(grain, WOOD_BUMP_M)
    return shader.material


def fire_material():
    """Flames glowing from yellow at their root to red at their tip, over each flame's height."""
    shader = Shader("fire")
    height = shader.node("ShaderNodeSeparateXYZ")
    shader.link(shader.coordinates("Generated"), height.inputs[0])
    shader.set("Base Color", (0.0, 0.0, 0.0, 1.0))
    shader.set("Roughness", 1.0)
    shader.set("Emission Color", shader.ramp(height.outputs["Z"], FIRE))
    shader.set("Emission Strength", 1.0)
    return shader.material


def ember_material():
    """Charred wood glowing in its cracks."""
    shader = Shader("ember")
    cracks = shader.noise(shader.coordinates(), EMBER_GLOW_PER_M, EMBER_GLOW_OCTAVES)
    shader.set("Base Color", (*EMBER, 1.0))
    shader.set("Roughness", EMBER_ROUGHNESS)
    shader.set("Emission Color", (*EMBER_GLOW, 1.0))
    shader.set("Emission Strength", shader.map_range(cracks, EMBER_GLOW_EDGE, (0.0, 1.0)))
    return shader.material


def orb_material():
    """Light alone: black and matte, so that lights add nothing to it, glowing white at its heart and blue at its
    rim."""
    shader = Shader("orb")
    facing = shader.node("ShaderNodeLayerWeight")
    shader.set("Base Color", (0.0, 0.0, 0.0, 1.0))
    shader.set("Roughness", 1.0)
    shader.set("Emission Color", shader.ramp(facing.outputs["Facing"], ORB_GLOW))
    shader.set("Emission Strength", 1.0)
    return shader.material


main()
