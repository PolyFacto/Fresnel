"""Builds Fresnel's test scene: static props made of primitives, each showing a kind of material, to develop and
judge lighting on.

Run by `fresnel_tools test-scene <directory>` (docs/asset-pipeline.md), which starts Blender as:

    blender --background --factory-startup --python test_scene.py -- <directory>

Each prop is written to its own Blender file in the directory, `<prop>.blend`, since the render script renders a
whole file as one model. Every prop follows its conventions: it stands on the origin, without armature or action,
so that it renders as one animation of one frame (`static`).

- `ground`: a tile of rough stone flags, which tiles seamlessly on a grid of `TILE_PERIOD_M`. Its pack settings,
  `ground.pack.ron`, written next to it, give its tile: what it reaches under its neighbors is packed behind them.
- `pillar`: a fluted stone column with a chipped plinth: its grooves show the normals and the ambient occlusion.
- `brazier`: a bowl of worn metal on a tripod, holding embers and an emissive fire. The flames are in the `Decor`
  collection: a game's light amid them, the fire's, would be closed in by them in the shadow mesh; they cast on the
  screen.
- `ball`: a ball of polished metal on a stone pedestal.
- `barrel`: wooden staves bound by worn metal hoops: roughness and metal that vary over one surface.
- `wall`: a straight wall of plain matte plaster, one color all over: how a light falls off reads on its face.
- `slab`: a low slab of polished dark stone lying on the ground, the same all over: what stands on it and behind it
  shows in it, faintly, as in any polished non-metal (ADR 0084).
- `orb`: a glowing ball of magic, the projectile of the showcase demo: emission alone, white at its heart, blue at its
  rim. Unlike the others it is centered on the origin, not standing on it: it flies.
- `scorch`: a decal's texture (ADR 0081), a scorch mark: a square lying on the ground around the origin, charred
  black at its heart with a few embers glowing, sooty and fading out towards a ragged edge, a little relief. Its pack
  settings, `scorch.pack.ron`, written next to it, say it is a decal.
- `puddle`: a decal's texture, a puddle of still water: a flat, smooth, dark film of ragged, oval outline, a wet rim
  where it thins out. Laid with little of its color, it keeps the floor's and brings its smoothness and its flat
  normal: glossy under the lights. Its pack settings, `puddle.pack.ron`, say it is a decal flattening what it lies
  on, so that it mirrors what stands around it.
"""

import functools
import math
import os
import random
import sys

import bmesh
from mathutils import Euler, Matrix, Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from primitives import (  # noqa: E402 (found once its directory is on the path)
    NOISE_RANGE,
    ROUND_SEGMENTS,
    SHADE_ATTRIBUTE,
    STONE,
    Ring,
    Shader,
    add_box,
    add_object,
    boolean,
    collection,
    box_mesh,
    grain_material,
    hoop,
    lathe,
    rod,
    wood_material,
    write_models,
)

# Seed of the props' random variations: the same props at every build.
SEED = 7

# Ground: square flags in rows, each row shifted by half a flag. The pattern repeats every `TILE_PERIOD_M`, and the
# tile is that square, centered on the origin: tiles placed on a grid of that period continue each other. Each tile
# reaches `TILE_BLEED_M` under its neighbors on every side, so that no gap shows between two tiles drawn at
# positions between pixels; what overlaps is the same stone in both, and the tile's pack settings (`tile_m`) keep it
# behind the neighbor, the faces its cut leaves included (issue #226). The pattern is shifted by a quarter of a flag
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

# Wall: a straight length of plaster along X, its face towards -Y, standing on the origin at its middle.
WALL_LENGTH_M = 4.0
WALL_HEIGHT_M = 2.5
WALL_THICKNESS_M = 0.2
WALL_BEVEL_M = 0.02
# Slab: its sides along X and Y, how high it stands above the ground, and its edges' bevel.
SLAB_SIZE_M = (2.4, 2.0)
SLAB_HEIGHT_M = 0.06
SLAB_BEVEL_M = 0.01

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

# Scorch: a square this wide, lying at z = 0 around the origin; the mark fades out between two distances from its
# center, its edge moved in and out by a noise, so that it never reaches the square's edge.
SCORCH_SIZE_M = 2.4
SCORCH_FADE_M = (0.55, 0.95)
SCORCH_EDGE_PER_M = 2.5
SCORCH_EDGE_OCTAVES = 4.0
SCORCH_EDGE_REACH_M = 0.18
# Embers glow within this distance of the center, where a noise passes its threshold band.
SCORCH_EMBERS_REACH_M = 0.35
SCORCH_EMBERS_PER_M = 14.0
SCORCH_EMBERS_EDGE = (0.62, 0.7)
# The soot's grain: its features per meter, and its relief.
SCORCH_GRAIN_PER_M = 9.0
SCORCH_GRAIN_OCTAVES = 3.0
SCORCH_BUMP_M = 0.01
# The pack settings written next to the ground's file: its tile, of the pattern's period.
GROUND_PACK_SETTINGS = """// Written by the test scene's script (docs/asset-pipeline.md#the-test-scene).
PackSettings(
    // The ground is a tile of a floor: what it reaches under its neighbors never shows before them.
    tile_m: ({tile_m}, {tile_m}),
)
""".format(tile_m=TILE_PERIOD_M)
# The pack settings written next to each decal's file.
DECAL_PACK_SETTINGS = "// A decal's texture: rendered from straight above (ADR 0081).\nPackSettings(decal: true)\n"
# The puddle's: still water levels the flags under it, whose relief its reflections would otherwise keep (ADR 0084).
PUDDLE_PACK_SETTINGS = (
    "// A decal's texture: rendered from straight above (ADR 0081), flattening what it lies on (ADR 0084).\n"
    "PackSettings(decal: true, flattens: true)\n"
)

# Puddle: a square this wide, lying at z = 0 around the origin; the water thins out between two distances from its
# center, measured on an oval this many times longer along Y than along X, its edge moved in and out by a noise.
PUDDLE_SIZE_M = 2.2
PUDDLE_FADE_M = (0.5, 0.6)
PUDDLE_STRETCH = 1.4
PUDDLE_EDGE_PER_M = 1.8
PUDDLE_EDGE_OCTAVES = 3.0
PUDDLE_EDGE_REACH_M = 0.15

# Materials: colors are linear RGB.
FLAGSTONE = {"light": (0.34, 0.34, 0.35), "dark": (0.18, 0.18, 0.19), "roughness": (0.75, 0.95)}
IRON = (0.4, 0.38, 0.36)
RUST = (0.33, 0.13, 0.05)
# Roughness of bare iron, and of rust.
WORN_METAL_ROUGHNESS = (0.35, 0.9)
# Rust patches: their scale per meter, and the band of the noise where iron turns to rust.
RUST_PER_M = 4.0
RUST_OCTAVES = 6.0
RUST_EDGE = (0.5, 0.62)
# Plaster: a neutral middle grey, matte, the same all over, so that only the light changes across the wall.
PLASTER = (0.5, 0.5, 0.5)
PLASTER_ROUGHNESS = 0.9
POLISHED_METAL = (0.95, 0.93, 0.88)
POLISHED_METAL_ROUGHNESS = 0.1
# Polished dark stone: a non-metal as smooth as the polished metal, which reflects a few percent of what it mirrors.
POLISHED_STONE = (0.05, 0.05, 0.055)
POLISHED_STONE_ROUGHNESS = 0.1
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
# The scorch, from its heart (0) to where it fades out (1): char, then soot.
SCORCH = ((0.0, (0.012, 0.011, 0.01)), (0.55, (0.03, 0.025, 0.02)), (1.0, (0.09, 0.07, 0.055)))
SCORCH_ROUGHNESS = 0.95
# Still water over stone: dark, nearly a mirror.
PUDDLE = (0.03, 0.035, 0.04)
PUDDLE_ROUGHNESS = 0.04
# The orb's glow, from its heart (seen face on, Layer Weight's facing at 0) to its rim (seen edge on, at 1).
# Facing stays low over most of the disc: the white heart is its middle fifth, the rest goes blue.
ORB_GLOW = ((0.0, (1.0, 1.0, 1.0)), (0.1, (0.55, 0.8, 1.0)), (0.4, (0.1, 0.35, 1.0)))


def main():
    directory = sys.argv[sys.argv.index("--") + 1]
    props = (
        ("ground", build_ground),
        ("pillar", build_pillar),
        ("brazier", build_brazier),
        ("ball", build_ball),
        ("barrel", build_barrel),
        ("orb", build_orb),
        ("wall", build_wall),
        ("slab", build_slab),
        ("scorch", build_scorch),
        ("puddle", build_puddle),
    )
    # Each prop its own generator, seeded alike: changing one prop leaves the others as they were.
    builders = [(name, functools.partial(build, random.Random(SEED))) for name, build in props]
    write_models(directory, builders, "test scene")
    pack_settings = {"ground": GROUND_PACK_SETTINGS, "scorch": DECAL_PACK_SETTINGS, "puddle": PUDDLE_PACK_SETTINGS}
    for prop, settings in pack_settings.items():
        with open(os.path.join(directory, f"{prop}.pack.ron"), "w", encoding="utf-8", newline="\n") as file:
            file.write(settings)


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
    stone = grain_material("stone", STONE, periodic_m=None)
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
        flame = add_object(f"flame.{index}", lathe(steps, ROUND_SEGMENTS, flicker), fire, within=collection("Decor"))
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
    stone = grain_material("stone", STONE, periodic_m=None)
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


def build_wall(_rng):
    placement = Matrix.Translation((0, 0, WALL_HEIGHT_M / 2))
    mesh = box_mesh((WALL_LENGTH_M, WALL_THICKNESS_M, WALL_HEIGHT_M), placement, WALL_BEVEL_M)
    add_object("wall", mesh, plaster_material(), smooth=False)


def build_slab(_rng):
    placement = Matrix.Translation((0, 0, SLAB_HEIGHT_M / 2))
    mesh = box_mesh((*SLAB_SIZE_M, SLAB_HEIGHT_M), placement, SLAB_BEVEL_M)
    add_object("slab", mesh, polished_stone_material(), smooth=False)


def build_scorch(_rng):
    """A square lying on the ground, the mark painted on it: what lies beyond the mark is transparent."""
    add_object("scorch", ground_square(SCORCH_SIZE_M), scorch_material(), smooth=False)


def build_puddle(_rng):
    """A square lying on the ground, the water painted on it: what lies beyond the water is transparent."""
    add_object("puddle", ground_square(PUDDLE_SIZE_M), puddle_material(), smooth=False)


def ground_square(size):
    """A square `size` wide lying at z = 0 around the origin, facing up: a decal's canvas."""
    mesh = bmesh.new()
    half = size / 2
    corners = [mesh.verts.new((x * half, y * half, 0.0)) for x, y in ((-1, -1), (1, -1), (1, 1), (-1, 1))]
    mesh.faces.new(corners)
    return mesh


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
    add_object("barrel", mesh, wood_material(shade_jitter=STAVE_SHADE_JITTER))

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


# Materials.


def flagstone_material():
    """The ground's stone: its grain repeats with the tile, and each flag has its shade."""
    return grain_material("flagstone", FLAGSTONE, periodic_m=TILE_PERIOD_M, shade_jitter=FLAG_SHADE_JITTER)


def worn_metal_material():
    """Iron with patches of rust: where it rusts, it is no longer metal, and rougher."""
    shader = Shader("worn_metal")
    rust = shader.map_range(shader.noise(shader.coordinates(), RUST_PER_M, RUST_OCTAVES), RUST_EDGE, (0.0, 1.0))
    shader.set("Base Color", shader.ramp(rust, ((0.0, IRON), (1.0, RUST))))
    shader.set("Metallic", shader.math("SUBTRACT", 1.0, rust))
    shader.set("Roughness", shader.map_range(rust, (0.0, 1.0), WORN_METAL_ROUGHNESS))
    return shader.material


def plaster_material():
    shader = Shader("plaster")
    shader.set("Base Color", (*PLASTER, 1.0))
    shader.set("Metallic", 0.0)
    shader.set("Roughness", PLASTER_ROUGHNESS)
    return shader.material


def polished_metal_material():
    shader = Shader("polished_metal")
    shader.set("Base Color", (*POLISHED_METAL, 1.0))
    shader.set("Metallic", 1.0)
    shader.set("Roughness", POLISHED_METAL_ROUGHNESS)
    return shader.material


def polished_stone_material():
    shader = Shader("polished_stone")
    shader.set("Base Color", (*POLISHED_STONE, 1.0))
    shader.set("Metallic", 0.0)
    shader.set("Roughness", POLISHED_STONE_ROUGHNESS)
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


def scorch_material():
    """Soot over char: black at the heart, brown soot towards a ragged edge where it fades out, matte, with a
    grain of relief and a few embers glowing at its heart."""
    shader = Shader("scorch")
    coordinates = shader.coordinates()
    distance = shader.node("ShaderNodeVectorMath", operation="LENGTH")
    shader.link(coordinates, distance.inputs[0])
    edge = shader.noise(coordinates, SCORCH_EDGE_PER_M, SCORCH_EDGE_OCTAVES)
    # The noise, from -1 to 1 over its usual range, moves the edge in and out.
    wobble = shader.map_range(edge, NOISE_RANGE, (-SCORCH_EDGE_REACH_M, SCORCH_EDGE_REACH_M))
    reach = shader.math("ADD", distance.outputs["Value"], wobble)
    shader.set("Alpha", shader.map_range(reach, SCORCH_FADE_M, (1.0, 0.0)))
    grain = shader.noise(coordinates, SCORCH_GRAIN_PER_M, SCORCH_GRAIN_OCTAVES)
    burn = shader.map_range(reach, (0.0, SCORCH_FADE_M[1]), (0.0, 1.0))
    shader.set("Base Color", shader.ramp(shader.math("ADD", burn, shader.math("MULTIPLY", grain, 0.3)), SCORCH))
    shader.set("Roughness", SCORCH_ROUGHNESS)
    shader.set("Metallic", 0.0)
    shader.bump(grain, SCORCH_BUMP_M)
    embers = shader.map_range(shader.noise(coordinates, SCORCH_EMBERS_PER_M, 1.0), SCORCH_EMBERS_EDGE, (0.0, 1.0))
    heart = shader.map_range(distance.outputs["Value"], (0.0, SCORCH_EMBERS_REACH_M), (1.0, 0.0))
    shader.set("Emission Color", (*EMBER_GLOW, 1.0))
    shader.set("Emission Strength", shader.math("MULTIPLY", embers, heart))
    return shader.material


def puddle_material():
    """Still water: dark, smooth, flat, of a ragged oval outline, thinning out into a wet rim."""
    shader = Shader("puddle")
    coordinates = shader.coordinates()
    oval = shader.node("ShaderNodeVectorMath", operation="MULTIPLY")
    shader.link(coordinates, oval.inputs[0])
    oval.inputs[1].default_value = (1.0, 1.0 / PUDDLE_STRETCH, 1.0)
    distance = shader.node("ShaderNodeVectorMath", operation="LENGTH")
    shader.link(oval.outputs["Vector"], distance.inputs[0])
    edge = shader.noise(coordinates, PUDDLE_EDGE_PER_M, PUDDLE_EDGE_OCTAVES)
    wobble = shader.map_range(edge, NOISE_RANGE, (-PUDDLE_EDGE_REACH_M, PUDDLE_EDGE_REACH_M))
    reach = shader.math("ADD", distance.outputs["Value"], wobble)
    shader.set("Alpha", shader.map_range(reach, PUDDLE_FADE_M, (1.0, 0.0)))
    shader.set("Base Color", (*PUDDLE, 1.0))
    shader.set("Roughness", PUDDLE_ROUGHNESS)
    shader.set("Metallic", 0.0)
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
