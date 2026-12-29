#!/usr/bin/env python3
"""
Adversarial Quake III IBSP v46 test-arena generator for red-team differential
physics testing of urt-hd `crates/sim-core` against real Urban Terror 4.3.4.

Generates identical convex brush geometry for both:
  1. Quake3-UrT-Ded.arm64 (`adversarial_arena.bsp` inside ~/.cache/urt-oracle/adversarial/)
  2. urt-sim-runner / sim-core (`adversarial_arena.json` inside ~/.cache/urt-oracle/adversarial/)

Zones included:
  - Open sprint / strafe-jump / powerslide runway (y in [-384, +384], x in [-3900, +3900])
  - 128-QU wall-jump corridor (y in [704, 832]) + dedicated 90-degree inside corner (2560, 1216)
  - 16-QU, 18-QU, and 20-QU step stairs (y in [-1400, -600])
  - 44-QU low crouch-tunnel ceiling + 60-QU standing-hull clearance probe (y in [-2100, -1600])
  - Walkable ~21.8-deg ramp + steep non-walkable ~55-deg ramp (y in [-3000, -2300])
  - High drop platform at z = 320 QU (y in [-3500, -3100])
  - Waist/chest/overhead mantle ledges at 48, 64, 80, 96 QU (y in [1500, 2800])
  - Compact 768x768 chaotic fuzzing playground with mixed corners, steps, ramps, ledge, low arch
"""

import argparse
import json
import os
import sys
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPT_DIR))

import bsp_gen

DEFAULT_OUT_DIR = Path(os.path.expanduser("~/.cache/urt-oracle/adversarial"))


def adversarial_arena_spec(spawn=(0.0, 0.0, 25.0, 0.0)):
    """Return adversarial test geometry shared identically by UrT 4.3.4 and sim-core."""
    brushes = []

    def add_box(min_pt, max_pt, label, material="concrete/urban_wall", slick=False):
        brushes.append(
            {
                "id": len(brushes) + 1,
                "kind": "box",
                "min": [float(v) for v in min_pt],
                "max": [float(v) for v in max_pt],
                "material": material,
                "slick": slick,
                "label": label,
            }
        )

    def add_ramp(min_pt, max_pt, climb_axis, label, material="asphalt/slide_lane", slick=False):
        brushes.append(
            {
                "id": len(brushes) + 1,
                "kind": "ramp",
                "min": [float(v) for v in min_pt],
                "max": [float(v) for v in max_pt],
                "climb_axis": climb_axis,
                "material": material,
                "slick": slick,
                "label": label,
            }
        )

    # 1-6. Sealed world box: floor z=0, ceiling z=1024, walls +/-4096
    add_box([-4096, -4096, -64], [4096, 4096, 0], "main_floor", "concrete/floor_grid")
    add_box([-4096, -4096, 1024], [4096, 4096, 1088], "ceiling")
    add_box([-4160, -4160, -64], [-4096, 4160, 1088], "west_wall")
    add_box([4096, -4160, -64], [4160, 4160, 1088], "east_wall")
    add_box([-4096, 4096, -64], [4096, 4160, 1088], "north_wall")
    add_box([-4096, -4160, -64], [4096, -4096, 1088], "south_wall")

    # Zone 2: Wall-Jump Corridor (128 QU interior y=704..832) + 90-deg inside corner at (2560, 1216)
    add_box([-512, 640, 0], [1536, 704, 512], "wj_corridor_south", "metal/walljump_panel")
    add_box([-512, 832, 0], [1536, 896, 512], "wj_corridor_north", "metal/walljump_panel")
    add_box([2560, 640, 0], [2624, 1280, 512], "corner90_east", "metal/walljump_panel")
    add_box([2000, 1216, 0], [2624, 1280, 512], "corner90_north", "metal/walljump_panel")

    # Zone 3: Steps (16 QU, 18 QU, 20 QU)
    # Lane A: 16-QU staircase (y=-800..-600)
    add_box([256, -800, 0], [512, -600, 16], "step16_1", "concrete/stair")
    add_box([512, -800, 0], [768, -600, 32], "step16_2", "concrete/stair")
    add_box([768, -800, 0], [1024, -600, 48], "step16_3", "concrete/stair")
    add_box([1024, -800, 0], [1400, -600, 64], "step16_4", "concrete/stair")
    # Lane B: 18-QU staircase (y=-1100..-900)
    add_box([256, -1100, 0], [512, -900, 18], "step18_1", "concrete/stair")
    add_box([512, -1100, 0], [768, -900, 36], "step18_2", "concrete/stair")
    add_box([768, -1100, 0], [1100, -900, 54], "step18_3", "concrete/stair")
    # Lane C: 20-QU step block (y=-1400..-1200)
    add_box([256, -1400, 0], [640, -1200, 20], "step20_block", "concrete/stair")

    # Zone 4: Low Crouch-Tunnel Ceilings (44 QU blocks UrT crouch 48 QU; 52 QU fits UrT crouch & blocks stand 69 QU; 60 QU stand probe)
    add_box([256, -1800, 44], [768, -1600, 108], "low_ceiling_44qu", "concrete/platform_clean")
    add_box([256, -2100, 60], [768, -1900, 124], "stand_probe_ceiling_60qu", "concrete/platform_clean")
    add_box([256, -2260, 52], [768, -2140, 116], "low_ceiling_52qu", "concrete/platform_clean")

    # Zone 5: Mantle / Ledge-Grab Ledges (48, 64, 80, 96 QU)
    add_box([256, 1500, 0], [640, 1750, 48], "ledge_48qu", "concrete/platform_clean")
    add_box([256, 1850, 0], [640, 2100, 64], "ledge_64qu", "concrete/platform_clean")
    add_box([256, 2200, 0], [640, 2450, 80], "ledge_80qu", "concrete/platform_clean")
    add_box([256, 2550, 0], [640, 2800, 96], "ledge_96qu", "concrete/platform_clean")

    # Zone 6: Walkable ~21.8-deg Ramp, Steep Non-Walkable ~55-deg Ramp, High Drop Platform (320 QU)
    add_ramp([256, -2600, 0], [576, -2300, 128], "+x", "walkable_ramp_22deg")
    add_box([576, -2600, 0], [1024, -2300, 128], "walkable_ramp_deck", "concrete/platform_clean")

    add_ramp([256, -3000, 0], [396, -2700, 200], "+x", "steep_ramp_55deg")
    add_box([396, -3000, 0], [640, -2700, 200], "steep_ramp_backing", "concrete/platform_clean")

    add_box([-512, -3500, 0], [0, -3100, 320], "high_drop_320qu", "concrete/platform_clean")

    # Zone 7: Compact 768x768 Chaotic Fuzzing Playground centered at (-2000, 2000)
    add_box([-2448, 1552, 0], [-2384, 2448, 384], "chaos_west")
    add_box([-1616, 1552, 0], [-1552, 2448, 384], "chaos_east")
    add_box([-2384, 1552, 0], [-1616, 1616, 384], "chaos_south")
    add_box([-2384, 2384, 0], [-1616, 2448, 384], "chaos_north")
    add_box([-2150, 1700, 0], [-1950, 1900, 18], "chaos_step18", "concrete/stair")
    add_box([-1950, 1700, 0], [-1750, 1900, 48], "chaos_ledge48", "concrete/platform_clean")
    add_ramp([-2300, 2100, 0], [-2060, 2320, 96], "+x", "chaos_ramp22")
    add_box([-2060, 2100, 0], [-1800, 2320, 96], "chaos_ramp_deck", "concrete/platform_clean")
    add_box([-1900, 1950, 44], [-1700, 2100, 108], "chaos_low_arch", "concrete/platform_clean")
    add_ramp([-2384, 1850, 0], [-2264, 2050, 170], "-x", "chaos_steep55")

    sx, sy, sz, sang = spawn
    spawns = [
        {"classname": "info_player_deathmatch", "origin": [sx, sy, sz], "angle": sang},
        {"classname": "info_player_start", "origin": [sx, sy, sz], "angle": sang},
        {"classname": "team_CTF_redspawn", "origin": [sx, sy, sz], "angle": sang},
        {"classname": "team_CTF_bluespawn", "origin": [sx, sy, sz], "angle": sang},
    ]

    return {
        "name": "adversarial_arena",
        "brushes": brushes,
        "spawns": spawns,
    }


def write_arena(out_bsp: Path, out_json: Path, spawn=(0.0, 0.0, 25.0, 0.0)):
    spec = adversarial_arena_spec(spawn=spawn)
    bsp_bytes = bsp_gen.build_bsp_bytes(spec)
    out_bsp.parent.mkdir(parents=True, exist_ok=True)
    out_bsp.write_bytes(bsp_bytes)
    if out_json is not None:
        out_json.parent.mkdir(parents=True, exist_ok=True)
        out_json.write_text(json.dumps(spec, indent=2) + "\n")
    return spec, len(bsp_bytes)


def main():
    parser = argparse.ArgumentParser(description="Generate adversarial Q3 IBSP v46 arena + JSON manifest")
    parser.add_argument("--out-dir", default=str(DEFAULT_OUT_DIR))
    parser.add_argument("--map-name", default="adversarial_arena")
    args = parser.parse_args()

    out_dir = Path(args.out_dir)
    out_bsp = out_dir / "home/q3ut4/maps" / f"{args.map_name}.bsp"
    out_json = out_dir / f"{args.map_name}.json"
    spec, nbytes = write_arena(out_bsp, out_json)
    print(f"Wrote {out_bsp} ({nbytes} bytes) and {out_json} ({len(spec['brushes'])} brushes)")


if __name__ == "__main__":
    main()
