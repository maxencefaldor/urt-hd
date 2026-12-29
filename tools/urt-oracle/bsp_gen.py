#!/usr/bin/env python3
"""
Clean-room Quake III IBSP v46 test-arena generator for black-box differential
parity testing between official Urban Terror 4.3.4 and urt-hd sim-core.

Emits:
  1. A valid IBSP v46 .bsp file (for Quake3-UrT-Ded CM_LoadMap collision)
  2. A matching JSON brush manifest (consumed identically by sim-runner / sim-core)

Every brush follows Q3 CM_BoundBrush ordering: first 6 brushsides are always the
6 axial bevel planes (-X, +X, -Y, +Y, -Z, +Z), followed by any non-axial slope
planes.
"""

import argparse
import json
import math
import os
import struct
from pathlib import Path

BSP_IDENT = b"IBSP"
BSP_VERSION = 46
HEADER_LUMPS = 17

LUMP_ENTITIES = 0
LUMP_SHADERS = 1
LUMP_PLANES = 2
LUMP_NODES = 3
LUMP_LEAFS = 4
LUMP_LEAFSURFACES = 5
LUMP_LEAFBRUSHES = 6
LUMP_MODELS = 7
LUMP_BRUSHES = 8
LUMP_BRUSHSIDES = 9
LUMP_DRAWVERTS = 10
LUMP_DRAWINDEXES = 11
LUMP_FOGS = 12
LUMP_SURFACES = 13
LUMP_LIGHTMAPS = 14
LUMP_LIGHTGRID = 15
LUMP_VISIBILITY = 16

CONTENTS_SOLID = 1
SURF_SLICK = 0x2


def default_arena_spec():
    """Shared deterministic test geometry for both UrT 4.3.4 and urt-hd sim-core."""
    brushes = [
        # 1. Main giant flat floor at z = 0.0 (-4096..4096 X/Y)
        {
            "id": 1,
            "kind": "box",
            "min": [-4096.0, -4096.0, -64.0],
            "max": [4096.0, 4096.0, 0.0],
            "material": "concrete/floor_grid",
            "slick": False,
            "label": "main_floor",
        },
        # 2. Sealed ceiling at z = 1024
        {
            "id": 2,
            "kind": "box",
            "min": [-4096.0, -4096.0, 1024.0],
            "max": [4096.0, 4096.0, 1088.0],
            "material": "concrete/urban_wall",
            "slick": False,
            "label": "ceiling",
        },
        # 3-6. Sealed perimeter walls at +/-4096
        {
            "id": 3,
            "kind": "box",
            "min": [-4160.0, -4160.0, -64.0],
            "max": [-4096.0, 4160.0, 1088.0],
            "material": "concrete/urban_wall",
            "slick": False,
            "label": "west_wall",
        },
        {
            "id": 4,
            "kind": "box",
            "min": [4096.0, -4160.0, -64.0],
            "max": [4160.0, 4160.0, 1088.0],
            "material": "concrete/urban_wall",
            "slick": False,
            "label": "east_wall",
        },
        {
            "id": 5,
            "kind": "box",
            "min": [-4096.0, 4096.0, -64.0],
            "max": [4096.0, 4160.0, 1088.0],
            "material": "concrete/urban_wall",
            "slick": False,
            "label": "north_wall",
        },
        {
            "id": 6,
            "kind": "box",
            "min": [-4096.0, -4160.0, -64.0],
            "max": [4096.0, -4096.0, 1088.0],
            "material": "concrete/urban_wall",
            "slick": False,
            "label": "south_wall",
        },
        # 7. Wall-Jump Corridor South Wall (face at y = 320, normal +Y; also outer face at y = 256, normal -Y!)
        # Player running along y = 0 has completely open flat runway (>250 QU clear on both sides).
        # Wall-jump lane at y = 320..448 (128 QU wide corridor!) or single wall at y = 256.
        {
            "id": 7,
            "kind": "box",
            "min": [-512.0, 256.0, 0.0],
            "max": [2560.0, 320.0, 512.0],
            "material": "metal/walljump_panel",
            "slick": False,
            "label": "walljump_south",
        },
        # 8. Wall-Jump Corridor North Wall (face at y = 448, normal -Y -> 128 QU chimney with #7!)
        {
            "id": 8,
            "kind": "box",
            "min": [-512.0, 448.0, 0.0],
            "max": [2560.0, 512.0, 512.0],
            "material": "metal/walljump_panel",
            "slick": False,
            "label": "walljump_north",
        },
        # 9. Downhill Powerslide Launch Deck (z = 128, x = -1280..-768, y = -1024..-512)
        {
            "id": 9,
            "kind": "box",
            "min": [-1280.0, -1024.0, 0.0],
            "max": [-768.0, -512.0, 128.0],
            "material": "concrete/platform_clean",
            "slick": False,
            "label": "ramp_deck",
        },
        # 10. Downhill Powerslide Ramp sloping down toward +X (high at x=-768 z=128, low at x=-384 z=0 -> 18.435 deg slope)
        {
            "id": 10,
            "kind": "ramp",
            "min": [-768.0, -1024.0, 0.0],
            "max": [-384.0, -512.0, 128.0],
            "climb_axis": "-x",
            "material": "asphalt/slide_lane",
            "slick": False,
            "label": "downhill_ramp",
        },
        # 11. 16-QU Step-Up Test Block (x = 1536..1792, y = -256..256, z = 0..16)
        {
            "id": 11,
            "kind": "box",
            "min": [1536.0, -256.0, 0.0],
            "max": [1792.0, 256.0, 16.0],
            "material": "concrete/stair",
            "slick": False,
            "label": "step_16",
        },
    ]

    # Note: In UrT/Q3, info_player_deathmatch spawns the player with feet at origin.z - 24 (+1 nudge)
    # Using z = 25 places player cleanly 1 QU above z = 0 floor, settling to z = 24.03125 on first tick.
    spawns = [
        {"classname": "info_player_deathmatch", "origin": [0, 0, 25], "angle": 0},
        {"classname": "info_player_start", "origin": [0, 0, 25], "angle": 0},
        {"classname": "team_CTF_redspawn", "origin": [0, 0, 25], "angle": 0},
        {"classname": "team_CTF_bluespawn", "origin": [0, 0, 25], "angle": 0},
    ]
    return {
        "name": "oracle_arena",
        "brushes": brushes,
        "spawns": spawns,
    }


def _brush_planes(b):
    """Return list of (nx, ny, nz, dist) planes in exact Q3 CM_BoundBrush order."""
    minx, miny, minz = b["min"]
    maxx, maxy, maxz = b["max"]
    # Q3 CM_BoundBrush order: -X, +X, -Y, +Y, -Z, +Z
    planes = [
        (-1.0, 0.0, 0.0, -minx),
        (1.0, 0.0, 0.0, maxx),
        (0.0, -1.0, 0.0, -miny),
        (0.0, 1.0, 0.0, maxy),
        (0.0, 0.0, -1.0, -minz),
        (0.0, 0.0, 1.0, maxz),
    ]
    if b["kind"] == "ramp":
        dx = maxx - minx
        dy = maxy - miny
        dz = maxz - minz
        axis = b["climb_axis"]
        if axis == "+x":
            nx, ny, nz = -dz, 0.0, dx
            px, py, pz = minx, miny, minz
        elif axis == "-x":
            nx, ny, nz = dz, 0.0, dx
            px, py, pz = maxx, miny, minz
        elif axis == "+y":
            nx, ny, nz = 0.0, -dz, dy
            px, py, pz = minx, miny, minz
        elif axis == "-y":
            nx, ny, nz = 0.0, dz, dy
            px, py, pz = minx, maxy, minz
        else:
            raise ValueError(f"Unknown climb_axis: {axis}")
        length = math.sqrt(nx * nx + ny * ny + nz * nz)
        nx, ny, nz = nx / length, ny / length, nz / length
        dist = nx * px + ny * py + nz * pz
        planes.append((nx, ny, nz, dist))
    return planes


def build_bsp_bytes(spec):
    # Entities lump
    ent_lines = [
        "{",
        '"classname" "worldspawn"',
        '"message" "UrT 4.3.4 Black-Box Parity Oracle Arena"',
        "}",
    ]
    for sp in spec["spawns"]:
        ox, oy, oz = sp["origin"]
        ent_lines.extend(
            [
                "{",
                f'"classname" "{sp["classname"]}"',
                f'"origin" "{ox} {oy} {oz}"',
                f'"angle" "{sp["angle"]}"',
                "}",
            ]
        )
    entities_data = ("\n".join(ent_lines) + "\n\x00").encode("ascii")

    # Shaders lump: 0 = solid normal, 1 = solid slick
    def pack_shader(name, sflags, cflags):
        raw = name.encode("ascii")[:63]
        raw = raw + b"\x00" * (64 - len(raw))
        return raw + struct.pack("<ii", sflags, cflags)

    shaders_data = pack_shader("textures/common/caulk", 0, CONTENTS_SOLID) + pack_shader(
        "textures/common/slick", SURF_SLICK, CONTENTS_SOLID
    )

    # Planes, brushsides, brushes
    planes = []
    brushsides = []
    brushes_out = []

    def add_plane(nx, ny, nz, dist):
        idx = len(planes)
        planes.append((nx, ny, nz, dist))
        return idx

    # Plane 0 for the root BSP split node (x = 0)
    root_plane_idx = add_plane(1.0, 0.0, 0.0, 0.0)

    for b in spec["brushes"]:
        shader_num = 1 if b.get("slick", False) else 0
        first_side = len(brushsides)
        bplanes = _brush_planes(b)
        for nx, ny, nz, dist in bplanes:
            pidx = add_plane(nx, ny, nz, dist)
            brushsides.append((pidx, shader_num))
        brushes_out.append((first_side, len(bplanes), shader_num))

    planes_data = b"".join(struct.pack("<ffff", *p) for p in planes)
    brushsides_data = b"".join(struct.pack("<ii", p, s) for p, s in brushsides)
    brushes_data = b"".join(struct.pack("<iii", fs, ns, sh) for fs, ns, sh in brushes_out)

    # Single BSP split node pointing to 2 leaves (-1 -> leaf 0, -2 -> leaf 1),
    # both containing all brushes so every point in the world traces against all brushes cleanly.
    num_brushes = len(brushes_out)
    leafbrushes_indices = list(range(num_brushes))
    leafbrushes_data = b"".join(struct.pack("<i", i) for i in leafbrushes_indices)

    # dnode_t: planeNum, children[2], mins[3], maxs[3]
    nodes_data = struct.pack(
        "<iiiiiiiii",
        root_plane_idx,
        -1,
        -2,
        -4160,
        -4160,
        -64,
        4160,
        4160,
        1088,
    )

    # dleaf_t: cluster, area, mins[3], maxs[3], firstLeafSurface, numLeafSurfaces, firstLeafBrush, numLeafBrushes
    leaf0 = struct.pack(
        "<iiiiiiiiiiii",
        0,
        0,
        0,
        -4160,
        -64,
        4160,
        4160,
        1088,
        0,
        0,
        0,
        num_brushes,
    )
    leaf1 = struct.pack(
        "<iiiiiiiiiiii",
        0,
        0,
        -4160,
        -4160,
        -64,
        0,
        4160,
        1088,
        0,
        0,
        0,
        num_brushes,
    )
    leafs_data = leaf0 + leaf1

    # dmodel_t: mins[3], maxs[3], firstSurface, numSurfaces, firstBrush, numBrushes
    models_data = struct.pack(
        "<ffffffiiii",
        -4160.0,
        -4160.0,
        -64.0,
        4160.0,
        4160.0,
        1088.0,
        0,
        0,
        0,
        num_brushes,
    )

    lumps = [b""] * HEADER_LUMPS
    lumps[LUMP_ENTITIES] = entities_data
    lumps[LUMP_SHADERS] = shaders_data
    lumps[LUMP_PLANES] = planes_data
    lumps[LUMP_NODES] = nodes_data
    lumps[LUMP_LEAFS] = leafs_data
    lumps[LUMP_LEAFBRUSHES] = leafbrushes_data
    lumps[LUMP_MODELS] = models_data
    lumps[LUMP_BRUSHES] = brushes_data
    lumps[LUMP_BRUSHSIDES] = brushsides_data

    # Assemble header + 4-byte aligned lumps
    header_size = 8 + HEADER_LUMPS * 8
    offset = header_size
    lump_table = []
    body_chunks = []
    for data in lumps:
        pad = (4 - (len(data) % 4)) % 4
        lump_table.append((offset, len(data)))
        body_chunks.append(data + (b"\x00" * pad))
        offset += len(data) + pad

    header = bytearray()
    header += BSP_IDENT
    header += struct.pack("<i", BSP_VERSION)
    for ofs, length in lump_table:
        header += struct.pack("<ii", ofs, length)

    return bytes(header) + b"".join(body_chunks)


def main():
    parser = argparse.ArgumentParser(description="Generate Q3 IBSP v46 oracle test arena")
    parser.add_argument(
        "--out-bsp",
        default=os.path.expanduser("~/.cache/urt-oracle/UrbanTerror43/q3ut4/maps/oracle_arena.bsp"),
        help="Output .bsp path inside q3ut4/maps/",
    )
    parser.add_argument(
        "--out-json",
        default=str(Path(__file__).resolve().parent / "oracle_arena.json"),
        help="Output shared JSON brush manifest for sim-core parity replay",
    )
    parser.add_argument(
        "--spawn",
        nargs=4,
        type=float,
        metavar=("X", "Y", "Z", "ANGLE"),
        help="Optional override spawn (x y z angle_deg) for specialized tests (e.g. ramp or walljump)",
    )
    args = parser.parse_args()

    spec = default_arena_spec()
    if args.spawn:
        sx, sy, sz, ang = args.spawn
        for sp in spec["spawns"]:
            sp["origin"] = [sx, sy, sz]
            sp["angle"] = ang

    bsp_bytes = build_bsp_bytes(spec)
    out_bsp = Path(args.out_bsp)
    out_bsp.parent.mkdir(parents=True, exist_ok=True)
    out_bsp.write_bytes(bsp_bytes)

    out_json = Path(args.out_json)
    out_json.parent.mkdir(parents=True, exist_ok=True)
    out_json.write_text(json.dumps(spec, indent=2) + "\n")

    print(f"Wrote {out_bsp} ({len(bsp_bytes)} bytes) and {out_json} ({len(spec['brushes'])} brushes)")


if __name__ == "__main__":
    main()
