"""Writes `blender_white_balance.rs`: Blender's own white balance matrices, which `white_balance.rs` is tested against.

Blender's compositor runs headless, one render per color: a Color Balance node in *White Point* mode, its input
temperature and tint set, its output left at 6,500 K and 10, applied to red, green and blue in turn. What comes out
of each is a column of the 3 × 3 matrix the node applies to linear colors. Run from the workspace's root:

    blender --background --factory-startup --python crates/fresnel_render/src/post_process/blender_white_balance.py -- crates/fresnel_render/src/post_process/blender_white_balance.rs

Then `cargo fmt`. Tested with Blender 4.5.
"""

import os
import sys
import tempfile

import bpy
import numpy

# The temperatures, in kelvins, and tints sampled: Blender's whole range of temperatures, from candles to a blue sky,
# and tints both sides of daylight's 10.
TEMPERATURES_K = [1800, 2500, 3200, 4500, 5500, 6500, 8000, 15000, 30000]
TINTS = [-60, 10, 80]
# Blender's render of a single color: a few pixels, all the same.
RENDER_SIZE = 4


def setup():
    scene = bpy.context.scene
    scene.render.engine = "BLENDER_WORKBENCH"
    scene.render.resolution_x = RENDER_SIZE
    scene.render.resolution_y = RENDER_SIZE
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "OPEN_EXR"
    scene.render.image_settings.color_depth = "32"
    scene.use_nodes = True
    return scene.node_tree


def f32_literal(value):
    """`value` as Rust writes an `f32`: the fewest digits reading back as the same `f32`."""
    written = str(numpy.float32(value))
    return written if "." in written or "e" in written else written + ".0"


def balanced(tree, directory, color, temperature_k, tint):
    """What the Color Balance node makes of the linear `color`, its input white `temperature_k` and `tint`."""
    for node in list(tree.nodes):
        tree.nodes.remove(node)
    rgb = tree.nodes.new("CompositorNodeRGB")
    rgb.outputs[0].default_value = (*color, 1.0)
    balance = tree.nodes.new("CompositorNodeColorBalance")
    balance.correction_method = "WHITEPOINT"
    balance.inputs["Input Temperature"].default_value = temperature_k
    balance.inputs["Input Tint"].default_value = tint
    composite = tree.nodes.new("CompositorNodeComposite")
    tree.links.new(rgb.outputs[0], balance.inputs["Image"])
    tree.links.new(balance.outputs[0], composite.inputs[0])
    bpy.ops.render.render()
    path = os.path.join(directory, "balanced.exr")
    bpy.data.images["Render Result"].save_render(path)
    image = bpy.data.images.load(path)
    pixel = list(image.pixels[0:3])
    bpy.data.images.remove(image)
    return pixel


def main():
    output = sys.argv[sys.argv.index("--") + 1]
    tree = setup()
    directory = tempfile.mkdtemp()
    primaries = [(1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0)]
    lines = [
        "//! Blender's white balance matrices, written by `blender_white_balance.py` (Blender "
        + bpy.app.version_string
        + "): do not edit.",
        "",
        "/// A matrix of Blender's Color Balance node in *White Point* mode: its input temperature (kelvins) and tint,",
        "/// and the matrix's columns, what red, green and blue become.",
        "pub(super) struct BlenderWhiteBalance {",
        "    pub(super) temperature_k: f32,",
        "    pub(super) tint: f32,",
        "    pub(super) columns: [[f32; 3]; 3],",
        "}",
        "",
        "pub(super) const BLENDER_WHITE_BALANCE: &[BlenderWhiteBalance] = &[",
    ]
    for temperature_k in TEMPERATURES_K:
        for tint in TINTS:
            columns = [balanced(tree, directory, primary, temperature_k, tint) for primary in primaries]
            written = ", ".join("[" + ", ".join(f32_literal(value) for value in column) + "]" for column in columns)
            lines.append(
                f"    BlenderWhiteBalance {{ temperature_k: {temperature_k:.1f}, tint: {tint:.1f}, "
                f"columns: [{written}] }},"
            )
    lines.append("];")
    with open(output, "w", newline="\n") as file:
        file.write("\n".join(lines) + "\n")


main()
