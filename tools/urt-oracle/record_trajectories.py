#!/usr/bin/env python3
"""
Records deterministic 125Hz (8ms) ground-truth movement trajectories from real
official Urban Terror 4.3.4 (zUrT43_qvm.pk3 / vm/qagame.qvm) over the open-source
id Tech 3 Protocol 68 UDP layer.

Scenarios recorded:
  1. run_straight         - Always-run accel, top speed, ground friction decel
  2. sprint_straight      - Sprint accel, top speed, stamina drain, fatigue taper, exhaustion & regen
  3. walk_straight        - Quiet walk (BUTTON_WALKING) speed & stamina regen
  4. crouch_walk          - Crouched speed & viewheight transition (38 -> 20)
  5. backpedal_straight   - Backpedal speed ratio
  6. jump_apex            - Standing normal jump & exhausted jump apex/stamina cost
  7. circle_jump_90deg    - 90-degree circle jump takeoff + air strafe
  8. strafe_jump_3x       - 3x chained strafe jumps with optimal air-strafe yaw steering
  9. wall_jump_3x         - 3-chain wall-jump in 128-QU chimney + 4th-attempt cap check
 10. powerslide_flat      - Sprint -> jump -> crouch landing into flat powerslide
 11. powerslide_downhill  - Sprint -> jump -> crouch landing onto 18.435-deg downhill ramp

Outputs:
  - Per-scenario JSON files in ~/.cache/urt-oracle/trajectories/<scenario>.json
    containing exact per-tick (8ms) inputs + ground-truth UrT 4.3.4 playerState_t.
  - Summary JSON of measured UrT 4.3.4 physics constants.
"""

import argparse
import json
import math
import os
import subprocess
import sys
import time
from pathlib import Path
from typing import Callable, Dict, List, Optional, Tuple

SCRIPT_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPT_DIR))

import bsp_gen
from q3_proto import (
    BUTTON_SPRINT,
    BUTTON_WALKING,
    UrTClient,
    UserCmd,
    angle2short,
    short2angle,
)

DEFAULT_CACHE = Path(os.path.expanduser("~/.cache/urt-oracle"))


def default_ded_bin(cache_dir: Path, use_stock: bool = False) -> Path:
    if use_stock:
        return cache_dir / "UrbanTerror43/Quake3-UrT.app/Contents/MacOS/Quake3-UrT.x86_64"
    arm_bin = cache_dir / "ioq3-urt4/build/oracle-arm64/Quake3-UrT-Ded.arm64"
    if arm_bin.exists():
        return arm_bin
    return cache_dir / "UrbanTerror43/Quake3-UrT.app/Contents/MacOS/Quake3-UrT.x86_64"


def run_urt_scenario(
    name: str,
    cache_dir: Path,
    port: int,
    spawn: Tuple[float, float, float, float],
    gametype: int,
    g_stamina: int,
    actions_fn: Callable,
    use_stock: bool = False,
) -> Dict:
    # Rebuild oracle_arena.bsp with exact scenario spawn point
    spec = bsp_gen.default_arena_spec()
    sx, sy, sz, sang = spawn
    for sp in spec["spawns"]:
        sp["origin"] = [sx, sy, sz]
        sp["angle"] = sang
    bsp_path = cache_dir / "UrbanTerror43/q3ut4/maps/oracle_arena.bsp"
    bsp_path.parent.mkdir(parents=True, exist_ok=True)
    bsp_path.write_bytes(bsp_gen.build_bsp_bytes(spec))

    bin_path = default_ded_bin(cache_dir, use_stock=use_stock)
    is_native_ded = bin_path.name == "Quake3-UrT-Ded.arm64"
    trace_path = cache_dir / f"_raw_{name}.jsonl"
    if trace_path.exists():
        trace_path.unlink()

    env = os.environ.copy()
    if is_native_ded:
        env["URT_ORACLE_TRACE"] = str(trace_path)

    cmd = [
        str(bin_path),
        "+set", "dedicated", "1",
        "+set", "ttycon", "0",
        "+set", "fs_basepath", str(cache_dir / "UrbanTerror43"),
        "+set", "fs_homepath", str(cache_dir / "home"),
        "+set", "net_port", str(port),
        "+set", "sv_pure", "0",
        "+set", "pmove_fixed", "1",
        "+set", "pmove_msec", "8",
        "+set", "g_gravity", "800",
        "+set", "g_gametype", str(gametype),
        "+set", "g_stamina", str(g_stamina),
        "+set", "g_walljumps", "3",
        "+set", "sv_floodprotect", "0",
        "+map", "oracle_arena",
    ]
    if is_native_ded:
        cmd[1:1] = ["+set", "vm_game", "1"]

    proc = subprocess.Popen(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    udp_snaps = []
    delta_yaw_deg = sang  # spawn delta_angles[YAW]

    try:
        t0 = time.time()
        while time.time() - t0 < 10.0:
            line = proc.stdout.readline()
            if not line:
                break
            if "auth_status changed" in line or "0 teams" in line:
                break
        time.sleep(0.15)

        cl = UrTClient("127.0.0.1", port)
        cl.connect(timeout=6.0)
        cl.add_reliable_command("gear GLAORAA")
        cl.add_reliable_command("team f")

        base_wall = time.monotonic()
        base_srv = cl.latest_snap.server_time
        last_cmd_t = base_srv
        cmds: List[UserCmd] = []
        recording_start_t: Optional[int] = None

        def mark_start():
            nonlocal recording_start_t
            recording_start_t = last_cmd_t

        def pump(dur_s: float, fwd: int = 0, right: int = 0, up: int = 0, btns: int = 0,
                 yaw_deg: float = 0.0, pitch_deg: float = 0.0, dyn_fn=None):
            nonlocal last_cmd_t, cmds, base_wall, base_srv, delta_yaw_deg
            end_w = time.monotonic() + dur_s
            step_i = 0
            while time.monotonic() < end_w:
                target_t = base_srv + int((time.monotonic() - base_wall) * 1000)
                while last_cmd_t + 8 <= target_t:
                    last_cmd_t += 8
                    if dyn_fn is not None:
                        f2, r2, u2, b2, y2, p2 = dyn_fn(step_i, cl.latest_snap.ps if cl.latest_snap else None)
                    else:
                        f2, r2, u2, b2, y2, p2 = fwd, right, up, btns, yaw_deg, pitch_deg
                    step_i += 1
                    # Convert absolute world yaw_deg to cmd angle relative to spawn delta_angles[YAW]
                    rel_yaw = y2 - delta_yaw_deg
                    cmds.append(
                        UserCmd(
                            serverTime=last_cmd_t,
                            angles=[angle2short(p2), angle2short(rel_yaw), 0],
                            forwardmove=f2,
                            rightmove=r2,
                            upmove=u2,
                            buttons=b2,
                        )
                    )
                    if len(cmds) > 24:
                        cmds = cmds[-24:]
                    cl.send_usercmds(cmds)
                for sn in cl.poll(0.002):
                    udp_snaps.append(sn)
                    if sn.ps["pm_type"] == 0 and sn.ps["speed"] > 0:
                        delta_yaw_deg = short2angle(sn.ps["delta_angles[1]"] & 0xFFFF)
                    drift = sn.server_time - (base_srv + int((time.monotonic() - base_wall) * 1000))
                    if abs(drift) > 32:
                        base_srv += drift
                        if last_cmd_t < sn.server_time - 32:
                            last_cmd_t = sn.server_time

        # Initial settle after spawning
        pump(0.85, yaw_deg=sang)
        mark_start()
        actions_fn(pump, cl)
        cl.close()
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=3)
        except Exception:
            proc.kill()

    # Build clean tick stream
    frames = []
    if is_native_ded and trace_path.exists():
        raw_steps = []
        with open(trace_path) as f:
            for line in f:
                if not line.strip():
                    continue
                r = json.loads(line)
                if r["pm_type"] != 0:
                    continue
                if recording_start_t is not None and r["ps_t"] < recording_start_t:
                    continue
                if not raw_steps or r["ps_t"] > raw_steps[-1]["ps_t"]:
                    raw_steps.append(r)

        for idx, r in enumerate(raw_steps):
            abs_yaw_deg = (delta_yaw_deg + short2angle(r["ang"][1] & 0xFFFF)) % 360.0
            abs_pitch_deg = short2angle(r["ang"][0] & 0xFFFF)
            if abs_pitch_deg > 180.0:
                abs_pitch_deg -= 360.0
            frames.append({
                "tick": idx,
                "command_time_ms": r["ps_t"],
                "dt_ms": 8 if idx == 0 else (r["ps_t"] - raw_steps[idx - 1]["ps_t"]),
                "input": {
                    "forwardmove": r["fwd"],
                    "rightmove": r["right"],
                    "upmove": r["up"],
                    "buttons": r["btns"],
                    "yaw_deg": round(abs_yaw_deg, 4),
                    "pitch_deg": round(abs_pitch_deg, 4),
                },
                "state": {
                    "pos": r["pos"],
                    "vel": r["vel"],
                    "stamina": round(r["stats"][0] / 100.0, 2),
                    "stamina_raw": r["stats"][0],
                    "health": r["stats"][6],
                    "viewheight": r["vh"],
                    "pm_flags": r["pmf"],
                    "pm_time": r["pmt"],
                    "speed": r["spd"],
                    "gravity": r["grav"],
                    "on_ground": r["gnd"] == 1022,
                    "ground_entity": r["gnd"],
                    "weapon": r["weap"],
                },
            })
    else:
        # Fallback: 20Hz UDP snapshots from stock binary
        for idx, sn in enumerate(udp_snaps):
            p = sn.ps
            if p["pm_type"] != 0 or p["speed"] == 0:
                continue
            frames.append({
                "tick": idx,
                "command_time_ms": p["commandTime"],
                "dt_ms": 50,
                "input": {
                    "forwardmove": 0, "rightmove": 0, "upmove": 0, "buttons": 0,
                    "yaw_deg": round(p["viewangles[1]"], 4), "pitch_deg": round(p["viewangles[0]"], 4),
                },
                "state": {
                    "pos": [p["origin[0]"], p["origin[1]"], p["origin[2]"]],
                    "vel": [p["velocity[0]"], p["velocity[1]"], p["velocity[2]"]],
                    "stamina": round(p["stats"][0] / 100.0, 2),
                    "stamina_raw": p["stats"][0],
                    "health": p["stats"][6],
                    "viewheight": p["viewheight"],
                    "pm_flags": p["pm_flags"],
                    "pm_time": p["pm_time"],
                    "speed": p["speed"],
                    "gravity": p["gravity"],
                    "on_ground": p["groundEntityNum"] == 1022,
                    "ground_entity": p["groundEntityNum"],
                    "weapon": p["weapon"],
                },
            })

    return {
        "scenario": name,
        "oracle_version": "Urban Terror 4.3.4 (q3urt43 Jun 18 2018)",
        "oracle_binary": bin_path.name,
        "sample_rate_hz": 125 if is_native_ded else 20,
        "cvars": {
            "pmove_fixed": 1,
            "pmove_msec": 8,
            "g_gravity": 800,
            "g_gametype": gametype,
            "g_stamina": g_stamina,
            "g_walljumps": 3,
        },
        "spawn": {"pos": [sx, sy, sz], "yaw_deg": sang},
        "arena_file": "oracle_arena.json",
        "num_frames": len(frames),
        "frames": frames,
    }


def build_scenarios():
    """Return map of scenario_name -> (spawn, gametype, g_stamina, actions_fn)."""

    def s_run_straight(pump, cl):
        pump(1.2, fwd=127, yaw_deg=0.0)
        pump(0.6, fwd=0, yaw_deg=0.0)

    def s_sprint_straight(pump, cl):
        pump(6.2, fwd=127, btns=BUTTON_SPRINT, yaw_deg=0.0)
        pump(0.8, fwd=0, btns=0, yaw_deg=0.0)

    def s_walk_straight(pump, cl):
        pump(1.2, fwd=64, btns=BUTTON_WALKING, yaw_deg=0.0)

    def s_crouch_walk(pump, cl):
        pump(1.2, fwd=127, up=-127, yaw_deg=0.0)

    def s_backpedal_straight(pump, cl):
        pump(1.2, fwd=-127, yaw_deg=0.0)

    def s_jump_apex(pump, cl):
        pump(0.04, up=127, yaw_deg=0.0)
        pump(0.95, up=0, yaw_deg=0.0)

    def s_circle_jump_90deg(pump, cl):
        def cj_gnd(i, ps):
            return (127, 127, 0, BUTTON_SPRINT, -2.0 * i, 0.0)
        pump(0.36, dyn_fn=cj_gnd)
        pump(0.032, fwd=127, right=127, up=127, btns=BUTTON_SPRINT, yaw_deg=-90.0)
        def cj_air(i, ps):
            return (127, 127, 0, BUTTON_SPRINT, -90.0 - 1.0 * i, 0.0)
        pump(0.85, dyn_fn=cj_air)

    def s_strafe_jump_3x(pump, cl):
        pump(0.8, fwd=127, btns=BUTTON_SPRINT, yaw_deg=0.0)
        yaw_state = {"yaw": 0.0}
        for j in range(3):
            sign = 1 if (j % 2 == 0) else -1
            pump(0.024, fwd=127, right=127 * sign, up=127, btns=BUTTON_SPRINT, yaw_deg=yaw_state["yaw"])

            def air_steer(i, ps, sign=sign):
                if ps is not None:
                    vx, vy = ps["velocity[0]"], ps["velocity[1]"]
                    spd = math.hypot(vx, vy)
                    if spd > 10.0:
                        vel_deg = math.degrees(math.atan2(vy, vx))
                        wish_spd = 220.0
                        cos_opt = max(-1.0, min(1.0, (wish_spd - wish_spd * 0.008) / spd))
                        opt_deg = math.degrees(math.acos(cos_opt))
                        wish_target = vel_deg - sign * (opt_deg + 2.0)
                        yaw_state["yaw"] = wish_target + sign * 45.0
                return (127, 127 * sign, 0, BUTTON_SPRINT, yaw_state["yaw"], 0.0)

            pump(0.712, dyn_fn=air_steer)

    def s_wall_jump_3x(pump, cl):
        # Spawn (0, 384, 25), facing +Y (90 deg) toward north wall y=448; south wall y=320
        pump(0.20, fwd=127, yaw_deg=90.0)
        pump(0.032, fwd=127, up=127, yaw_deg=90.0)
        pump(0.36, fwd=127, up=0, yaw_deg=90.0)
        # WJ #1 off north wall
        pump(0.04, fwd=127, up=127, yaw_deg=90.0)
        pump(0.46, fwd=127, up=0, yaw_deg=270.0)
        # WJ #2 off south wall
        pump(0.04, fwd=127, up=127, yaw_deg=270.0)
        pump(0.46, fwd=127, up=0, yaw_deg=90.0)
        # WJ #3 off north wall
        pump(0.04, fwd=127, up=127, yaw_deg=90.0)
        pump(0.46, fwd=127, up=0, yaw_deg=270.0)
        # Attempt WJ #4 (rejected by g_walljumps 3)
        pump(0.05, fwd=127, up=127, yaw_deg=270.0)
        pump(0.40, fwd=127, up=0, yaw_deg=270.0)

    def s_powerslide_flat(pump, cl):
        pump(1.1, fwd=127, btns=BUTTON_SPRINT, yaw_deg=0.0)
        pump(0.04, fwd=127, up=127, btns=BUTTON_SPRINT, yaw_deg=0.0)
        pump(0.48, fwd=127, up=0, btns=BUTTON_SPRINT, yaw_deg=0.0)
        pump(1.0, fwd=127, up=-127, btns=BUTTON_SPRINT, yaw_deg=0.0)

    def s_powerslide_downhill(pump, cl):
        # Spawn on launch deck (-1200, -768, 153), facing +X (0 deg) toward 18.435 deg downhill ramp (-768..-384)
        pump(1.15, fwd=127, btns=BUTTON_SPRINT, yaw_deg=0.0)
        pump(0.05, fwd=127, up=127, btns=BUTTON_SPRINT, yaw_deg=0.0)
        pump(0.25, fwd=127, up=0, btns=BUTTON_SPRINT, yaw_deg=0.0)
        pump(1.85, fwd=127, up=-127, btns=BUTTON_SPRINT, yaw_deg=0.0)

    return {
        "run_straight": ((0, 0, 25, 0), 0, 0, s_run_straight),
        "sprint_straight": ((0, 0, 25, 0), 0, 0, s_sprint_straight),
        "walk_straight": ((0, 0, 25, 0), 0, 0, s_walk_straight),
        "crouch_walk": ((0, 0, 25, 0), 0, 0, s_crouch_walk),
        "backpedal_straight": ((0, 0, 25, 0), 0, 0, s_backpedal_straight),
        "jump_apex": ((0, 0, 25, 0), 0, 0, s_jump_apex),
        "circle_jump_90deg": ((0, 0, 25, 0), 9, 2, s_circle_jump_90deg),
        "strafe_jump_3x": ((0, 0, 25, 0), 9, 2, s_strafe_jump_3x),
        "wall_jump_3x": ((0, 384, 25, 90), 0, 0, s_wall_jump_3x),
        "powerslide_flat": ((0, 0, 25, 0), 9, 2, s_powerslide_flat),
        "powerslide_downhill": ((-1200, -768, 153, 0), 9, 2, s_powerslide_downhill),
    }


def extract_ground_truth_metrics(recordings: Dict[str, Dict]) -> Dict:
    """Compute exact summary physics measurements from the recorded UrT 4.3.4 trajectories."""
    summary = {}
    if "run_straight" in recordings:
        fs = recordings["run_straight"]["frames"]
        max_vx = max(f["state"]["vel"][0] for f in fs)
        summary["run_speed_ups"] = round(max_vx, 2)
    if "walk_straight" in recordings:
        fs = recordings["walk_straight"]["frames"]
        summary["walk_speed_ups"] = round(max(f["state"]["vel"][0] for f in fs), 2)
    if "crouch_walk" in recordings:
        fs = recordings["crouch_walk"]["frames"]
        summary["crouch_speed_ups"] = round(max(f["state"]["vel"][0] for f in fs), 2)
        summary["crouch_viewheight_qu"] = min(f["state"]["viewheight"] for f in fs)
        summary["stand_viewheight_qu"] = max(f["state"]["viewheight"] for f in fs)
    if "backpedal_straight" in recordings:
        fs = recordings["backpedal_straight"]["frames"]
        summary["backpedal_speed_ups"] = round(abs(min(f["state"]["vel"][0] for f in fs)), 2)
    if "sprint_straight" in recordings:
        fs = recordings["sprint_straight"]["frames"]
        summary["sprint_ground_speed_ups"] = round(max(f["state"]["vel"][0] for f in fs), 2)
        summary["stamina_max"] = round(max(f["state"]["stamina"] for f in fs), 2)
        # Steady exhausted speed (last ticks holding sprint while stamina <= 0)
        ex = [f["state"]["vel"][0] for f in fs if f["input"]["buttons"] & BUTTON_SPRINT and f["state"]["stamina"] <= 0]
        if ex:
            summary["exhausted_speed_ups"] = round(ex[-1], 2)
    if "jump_apex" in recordings:
        fs = recordings["jump_apex"]["frames"]
        z0 = fs[0]["state"]["pos"][2]
        max_z = max(f["state"]["pos"][2] for f in fs)
        stam0 = fs[0]["state"]["stamina"]
        min_stam = min(f["state"]["stamina"] for f in fs)
        summary["jump_apex_rise_qu"] = round(max_z - z0, 4)
        summary["jump_stamina_cost"] = round(stam0 - min_stam, 2)
    if "strafe_jump_3x" in recordings:
        fs = recordings["strafe_jump_3x"]["frames"]
        summary["strafe_jump_3x_peak_ups"] = round(
            max(math.hypot(f["state"]["vel"][0], f["state"]["vel"][1]) for f in fs), 2
        )
    if "wall_jump_3x" in recordings:
        fs = recordings["wall_jump_3x"]["frames"]
        wjs = []
        for i in range(1, len(fs)):
            p, s = fs[i - 1]["state"], fs[i]["state"]
            if (not p["on_ground"]) and (not s["on_ground"]) and (s["vel"][2] - p["vel"][2] > 50):
                wjs.append({
                    "tick": i,
                    "vel_after": s["vel"],
                    "stamina_cost": round(p["stamina"] - s["stamina"], 2),
                })
        summary["wall_jumps_executed"] = len(wjs)
        summary["wall_jump_events"] = wjs
    if "powerslide_flat" in recordings:
        fs = recordings["powerslide_flat"]["frames"]
        summary["sprint_air_speed_ups"] = round(max(f["state"]["vel"][0] for f in fs if not f["state"]["on_ground"]), 2)
        slide_ticks = [f for f in fs if f["state"]["on_ground"] and f["state"]["viewheight"] == 20 and f["state"]["vel"][0] >= 300]
        summary["powerslide_flat_ticks"] = len(slide_ticks)
    if "powerslide_downhill" in recordings:
        fs = recordings["powerslide_downhill"]["frames"]
        summary["powerslide_downhill_peak_vx_ups"] = round(
            max((f["state"]["vel"][0] for f in fs if f["state"]["on_ground"]), default=0.0), 2
        )
    return summary


def main():
    parser = argparse.ArgumentParser(description="Record 125Hz UrT 4.3.4 ground-truth trajectories")
    parser.add_argument("--cache-dir", default=str(DEFAULT_CACHE))
    parser.add_argument("--out-dir", default=str(DEFAULT_CACHE / "trajectories"))
    parser.add_argument("--scenarios", nargs="*", help="Subset of scenario names (default: all)")
    parser.add_argument("--stock-x64", action="store_true", help="Use stock Quake3-UrT.x86_64 (20Hz UDP)")
    parser.add_argument("--base-port", type=int, default=27965)
    args = parser.parse_args()

    cache_dir = Path(args.cache_dir)
    out_dir = Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)

    all_scenarios = build_scenarios()
    selected = args.scenarios if args.scenarios else list(all_scenarios.keys())

    recordings = {}
    for idx, name in enumerate(selected):
        if name not in all_scenarios:
            raise ValueError(f"Unknown scenario '{name}'. Valid: {list(all_scenarios.keys())}")
        spawn, gametype, g_stamina, fn = all_scenarios[name]
        print(f"[{idx + 1}/{len(selected)}] Recording '{name}' (gametype={gametype}, g_stamina={g_stamina})...")
        rec = run_urt_scenario(
            name=name,
            cache_dir=cache_dir,
            port=args.base_port + idx,
            spawn=spawn,
            gametype=gametype,
            g_stamina=g_stamina,
            actions_fn=fn,
            use_stock=args.stock_x64,
        )
        recordings[name] = rec
        out_path = out_dir / f"{name}.json"
        out_path.write_text(json.dumps(rec, indent=2) + "\n")
        print(f"    -> saved {rec['num_frames']} frames ({rec['sample_rate_hz']}Hz) to {out_path}")

    summary = extract_ground_truth_metrics(recordings)
    summary_path = out_dir / "ground_truth_summary.json"
    summary_path.write_text(json.dumps(summary, indent=2) + "\n")
    print("\n=== MEASURED UrT 4.3.4 GROUND-TRUTH SUMMARY ===")
    print(json.dumps(summary, indent=2))


if __name__ == "__main__":
    main()
