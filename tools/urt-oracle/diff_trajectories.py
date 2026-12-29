#!/usr/bin/env python3
"""
Tick-by-tick differential trajectory comparator: real Urban Terror 4.3.4 ground
truth vs urt-hd sim-core.

Reports per-scenario:
  - max_pos_err_qu
  - max_vel_err_ups
  - max_stamina_err
  - max_viewheight_err
  - first_divergence_tick (with side-by-side UrT vs sim-core state snapshot!)
"""

import argparse
import json
import math
import os
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Dict, List, Optional

SCRIPT_DIR = Path(__file__).resolve().parent
SIM_RUNNER_DIR = SCRIPT_DIR / "sim-runner"
DEFAULT_ARENA = SCRIPT_DIR / "oracle_arena.json"
DEFAULT_TRAJ_DIR = Path(os.path.expanduser("~/.cache/urt-oracle/trajectories"))


def find_cargo() -> str:
    c = shutil.which("cargo")
    if c:
        return c
    cand = Path(os.path.expanduser("~/.rustup/toolchains/stable-aarch64-apple-darwin/bin/cargo"))
    if cand.exists():
        return str(cand)
    # Fallback: scan rustup toolchains
    tc_root = Path(os.path.expanduser("~/.rustup/toolchains"))
    if tc_root.exists():
        for tc in sorted(tc_root.iterdir()):
            b = tc / "bin/cargo"
            if b.exists():
                return str(b)
    raise RuntimeError("cargo not found in PATH or ~/.rustup/toolchains/")


def ensure_sim_runner() -> Path:
    bin_path = SIM_RUNNER_DIR / "target/release/urt-sim-runner"
    cargo = find_cargo()
    env = os.environ.copy()
    env["PATH"] = f"{Path(cargo).parent}:{env.get('PATH', '')}"
    subprocess.check_call(
        [cargo, "build", "--release", "--manifest-path", str(SIM_RUNNER_DIR / "Cargo.toml")],
        env=env,
        stdout=subprocess.DEVNULL,
    )
    return bin_path


def vec_dist(a: List[float], b: List[float]) -> float:
    return math.sqrt((a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2 + (a[2] - b[2]) ** 2)


def compare_trajectory(
    oracle_json_path: Path,
    arena_json_path: Path,
    sim_runner_bin: Path,
    config_json_path: Optional[Path] = None,
    pos_tol: float = 2.0,
    vel_tol: float = 5.0,
    stam_tol: float = 5.0,
) -> Dict:
    oracle = json.loads(oracle_json_path.read_text())
    cmd = [str(sim_runner_bin), str(oracle_json_path), str(arena_json_path)]
    if config_json_path:
        cmd.append(str(config_json_path))
    raw_sim = subprocess.check_output(cmd, text=True)
    sim = json.loads(raw_sim)

    o_frames = oracle["frames"]
    s_frames = sim["frames"]
    n = min(len(o_frames), len(s_frames))

    max_pos_err = 0.0
    max_vel_err = 0.0
    max_stam_err = 0.0
    max_vh_err = 0.0
    first_div: Optional[Dict] = None

    for i in range(n):
        of = o_frames[i]["state"]
        sf = s_frames[i]
        pe = vec_dist(of["pos"], sf["pos"])
        ve = vec_dist(of["vel"], sf["vel"])
        se = abs(of["stamina"] - sf["stamina"])
        vhe = abs(of["viewheight"] - sf["viewheight"])

        if pe > max_pos_err:
            max_pos_err = pe
        if ve > max_vel_err:
            max_vel_err = ve
        if se > max_stam_err:
            max_stam_err = se
        if vhe > max_vh_err:
            max_vh_err = vhe

        if first_div is None and (pe > pos_tol or ve > vel_tol or se > stam_tol):
            first_div = {
                "tick": i,
                "command_time_ms": o_frames[i]["command_time_ms"],
                "pos_err_qu": round(pe, 4),
                "vel_err_ups": round(ve, 4),
                "stamina_err": round(se, 2),
                "viewheight_err": round(vhe, 2),
                "urt": {
                    "pos": [round(v, 3) for v in of["pos"]],
                    "vel": [round(v, 2) for v in of["vel"]],
                    "stamina": of["stamina"],
                    "viewheight": of["viewheight"],
                    "on_ground": of["on_ground"],
                },
                "sim": {
                    "pos": [round(v, 3) for v in sf["pos"]],
                    "vel": [round(v, 2) for v in sf["vel"]],
                    "stamina": round(sf["stamina"], 2),
                    "viewheight": round(sf["viewheight"], 2),
                    "on_ground": sf["on_ground"],
                    "mode": sf["mode"],
                },
                "input": o_frames[i]["input"],
            }

    return {
        "scenario": oracle["scenario"],
        "ticks": n,
        "max_pos_err_qu": round(max_pos_err, 3),
        "max_vel_err_ups": round(max_vel_err, 3),
        "max_stamina_err": round(max_stam_err, 2),
        "max_viewheight_err": round(max_vh_err, 2),
        "first_divergence_tick": first_div["tick"] if first_div else None,
        "first_divergence": first_div,
    }


def main():
    parser = argparse.ArgumentParser(description="Diff recorded UrT 4.3.4 trajectories against urt-hd sim-core")
    parser.add_argument("paths", nargs="*", help="Specific trajectory JSON file(s); defaults to all in ~/.cache/urt-oracle/trajectories/")
    parser.add_argument("--arena", default=str(DEFAULT_ARENA))
    parser.add_argument("--config", default=None, help="Optional PhysicsConfig JSON override for sim-core")
    parser.add_argument("--pos-tol", type=float, default=2.0)
    parser.add_argument("--vel-tol", type=float, default=5.0)
    parser.add_argument("--stam-tol", type=float, default=5.0)
    parser.add_argument("--json-out", default=None, help="Optional path to write full JSON diff report")
    args = parser.parse_args()

    sim_runner_bin = ensure_sim_runner()
    arena_path = Path(args.arena)
    cfg_path = Path(args.config) if args.config else None

    if args.paths:
        files = [Path(p) for p in args.paths]
    else:
        files = []
        for p in sorted(DEFAULT_TRAJ_DIR.glob("*.json")):
            if p.name in ("ground_truth_summary.json", "diff_report.json"):
                continue
            try:
                head = json.loads(p.read_text())
                if isinstance(head, dict) and "scenario" in head and "frames" in head:
                    files.append(p)
            except Exception:
                continue
    if not files:
        print(f"No trajectory files found in {DEFAULT_TRAJ_DIR}. Run record_trajectories.py first.", file=sys.stderr)
        sys.exit(1)

    results = []
    print(f"{'Scenario':22s} {'Ticks':>5s} {'MaxPosErr':>10s} {'MaxVelErr':>10s} {'MaxStamErr':>10s} {'MaxVHErr':>9s} {'FirstDivTick':>13s}")
    print("-" * 86)
    for f in files:
        res = compare_trajectory(
            f, arena_path, sim_runner_bin, cfg_path, args.pos_tol, args.vel_tol, args.stam_tol
        )
        results.append(res)
        fdt = str(res["first_divergence_tick"]) if res["first_divergence_tick"] is not None else "PASS"
        print(
            f"{res['scenario']:22s} {res['ticks']:5d} "
            f"{res['max_pos_err_qu']:9.2f}q {res['max_vel_err_ups']:9.2f}u "
            f"{res['max_stamina_err']:10.2f} {res['max_viewheight_err']:9.2f} {fdt:>13s}"
        )

    print("\n=== FIRST DIVERGENCE DETAILS ===")
    for res in results:
        fd = res["first_divergence"]
        if fd:
            print(
                f"  {res['scenario']} @ tick {fd['tick']} (pos_err={fd['pos_err_qu']} QU, vel_err={fd['vel_err_ups']} UPS, stam_err={fd['stamina_err']}):\n"
                f"    UrT 4.3.4: pos={fd['urt']['pos']} vel={fd['urt']['vel']} stam={fd['urt']['stamina']} vh={fd['urt']['viewheight']} gnd={fd['urt']['on_ground']}\n"
                f"    sim-core : pos={fd['sim']['pos']} vel={fd['sim']['vel']} stam={fd['sim']['stamina']} vh={fd['sim']['viewheight']} gnd={fd['sim']['on_ground']} mode={fd['sim']['mode']}"
            )

    if args.json_out:
        Path(args.json_out).write_text(json.dumps(results, indent=2) + "\n")
        print(f"\nWrote diff report to {args.json_out}")


if __name__ == "__main__":
    main()
