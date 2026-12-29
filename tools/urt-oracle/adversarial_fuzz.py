#!/usr/bin/env python3
"""
Adversarial Physics Red-Team Harness for urt-hd (`crates/sim-core`) against real
official Urban Terror 4.3.4 (`Quake3-UrT-Ded.arm64`, 125Hz `pmove_fixed 1`, `pmove_msec 8`).

Executes 36 targeted adversarial attack scenarios + deterministic chaotic fuzzers
covering:
  A. Stamina & Exhaustion Boundary Attacks
  B. Powerslide Edge-Case Attacks
  C. Wall-Jump & Auto-Jump Torture
  D. Steps, Slopes, Low Ceilings, Mantle/Ledge-Grab & High Drops
  E. Long-Horizon Strafe-Jump & Air-Control Attacks
  F. Seeded Chaotic Input Fuzzing (5 seeds x 500 ticks in mixed obstacle playground)

Strict isolation:
  - Writes ALL BSPs, traces, trajectories, and diff reports into
    ~/.cache/urt-oracle/adversarial/
  - Builds urt-sim-runner with CARGO_TARGET_DIR=~/.cache/urt-oracle/target-fuzz
"""

import argparse
import concurrent.futures
import json
import math
import os
import random
import shutil
import subprocess
import sys
import time
from pathlib import Path
from typing import Callable, Dict, List, Optional, Tuple

SCRIPT_DIR = Path(__file__).resolve().parent
SIM_RUNNER_DIR = SCRIPT_DIR / "sim-runner"
sys.path.insert(0, str(SCRIPT_DIR))

import adversarial_arena
from q3_proto import (
    BUTTON_SPRINT,
    BUTTON_WALKING,
    UrTClient,
    UserCmd,
    angle2short,
    short2angle,
)

DEFAULT_CACHE = Path(os.path.expanduser("~/.cache/urt-oracle"))
DEFAULT_ADV_DIR = DEFAULT_CACHE / "adversarial"
DEFAULT_TARGET_DIR = DEFAULT_CACHE / "target-fuzz"


def find_ded_bin(cache_dir: Path) -> Path:
    for cand in [
        cache_dir / "Quake3-UrT-Ded.arm64",
        cache_dir / "ioq3-urt4/build/oracle-arm64/Quake3-UrT-Ded.arm64",
    ]:
        if cand.exists():
            return cand
    raise FileNotFoundError(
        f"Quake3-UrT-Ded.arm64 not found under {cache_dir}. Run setup_oracle.py first."
    )


def build_sim_runner(target_dir: Path = DEFAULT_TARGET_DIR) -> Path:
    env = os.environ.copy()
    env["CARGO_TARGET_DIR"] = str(target_dir)
    env["PATH"] = f"/opt/homebrew/opt/rustup/bin:{os.path.expanduser('~/.cargo/bin')}:{env.get('PATH', '')}"
    cargo = shutil.which("cargo", path=env["PATH"])
    if not cargo:
        raise RuntimeError("cargo not found in PATH")

    cmd = [
        cargo,
        "build",
        "--release",
        "--manifest-path",
        str(SIM_RUNNER_DIR / "Cargo.toml"),
    ]
    for attempt in range(2):
        res = subprocess.run(cmd, env=env, capture_output=True, text=True)
        if res.returncode == 0:
            return target_dir / "release/urt-sim-runner"
        if attempt == 0:
            print("sim-runner compile failed (sibling edit?); retrying in 5s...", file=sys.stderr)
            time.sleep(5.0)
        else:
            raise RuntimeError(f"cargo build failed:\n{res.stderr}")
    raise RuntimeError("unreachable")


def record_single_scenario(
    name: str,
    cache_dir: Path,
    adv_dir: Path,
    port: int,
    spawn: Tuple[float, float, float, float],
    gametype: int,
    g_stamina: int,
    actions_fn: Callable,
    max_retries: int = 3,
) -> Dict:
    """Record a single 125Hz ground-truth trajectory from real UrT 4.3.4."""
    bin_path = find_ded_bin(cache_dir)
    map_name = f"adv_{name.lower()}"
    home_dir = adv_dir / "homes" / name
    bsp_path = home_dir / "q3ut4/maps" / f"{map_name}.bsp"
    adversarial_arena.write_arena(bsp_path, out_json=None, spawn=spawn)

    frames = []
    bad_dt = 0
    for attempt in range(max_retries):
        trace_path = adv_dir / "raw" / f"{name}.jsonl"
        trace_path.parent.mkdir(parents=True, exist_ok=True)
        if trace_path.exists():
            trace_path.unlink()

        env = os.environ.copy()
        env["URT_ORACLE_TRACE"] = str(trace_path)

        cmd = [
            str(bin_path),
            "+set", "vm_game", "1",
            "+set", "dedicated", "1",
            "+set", "ttycon", "0",
            "+set", "fs_basepath", str(cache_dir / "UrbanTerror43"),
            "+set", "fs_homepath", str(home_dir),
            "+set", "net_port", str(port + attempt * 100),
            "+set", "sv_pure", "0",
            "+set", "pmove_fixed", "1",
            "+set", "pmove_msec", "8",
            "+set", "g_gravity", "800",
            "+set", "g_gametype", str(gametype),
            "+set", "g_stamina", str(g_stamina),
            "+set", "g_walljumps", "3",
            "+set", "sv_floodprotect", "0",
            "+map", map_name,
        ]

        proc = subprocess.Popen(
            cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True
        )
        delta_yaw_deg = spawn[3]
        connect_failed = False

        try:
            t0 = time.time()
            while time.time() - t0 < 10.0:
                line = proc.stdout.readline()
                if not line:
                    break
                if "auth_status changed" in line or "0 teams" in line:
                    break
            time.sleep(0.25)

            cl = UrTClient("127.0.0.1", port + attempt * 100)
            cl.connect(timeout=8.0)
            cl.add_reliable_command("gear GLAORAA")
            cl.add_reliable_command("team f")

            base_wall = time.monotonic()
            base_srv = cl.latest_snap.server_time
            last_cmd_t = base_srv
            cmds: List[UserCmd] = []
            recording_start_t: Optional[int] = None
            recording_active = False

            def mark_start():
                nonlocal recording_start_t, recording_active
                recording_start_t = last_cmd_t
                recording_active = True

            def pump(
                dur_s: float,
                fwd: int = 0,
                right: int = 0,
                up: int = 0,
                btns: int = 0,
                yaw_deg: float = 0.0,
                pitch_deg: float = 0.0,
                dyn_fn=None,
            ):
                nonlocal last_cmd_t, cmds, base_wall, base_srv, delta_yaw_deg
                end_w = time.monotonic() + dur_s
                step_i = 0
                while time.monotonic() < end_w:
                    target_t = base_srv + int((time.monotonic() - base_wall) * 1000)
                    while last_cmd_t + 8 <= target_t:
                        last_cmd_t += 8
                        if dyn_fn is not None:
                            f2, r2, u2, b2, y2, p2 = dyn_fn(
                                step_i, cl.latest_snap.ps if cl.latest_snap else None
                            )
                        else:
                            f2, r2, u2, b2, y2, p2 = fwd, right, up, btns, yaw_deg, pitch_deg
                        step_i += 1
                        rel_yaw = y2 - delta_yaw_deg
                        cmds.append(
                            UserCmd(
                                serverTime=last_cmd_t,
                                angles=[angle2short(p2), angle2short(rel_yaw), 0],
                                forwardmove=int(f2),
                                rightmove=int(r2),
                                upmove=int(u2),
                                buttons=int(b2),
                            )
                        )
                        if len(cmds) > 24:
                            cmds = cmds[-24:]
                        cl.send_usercmds(cmds)
                    for sn in cl.poll(0.002):
                        if sn.ps["pm_type"] == 0 and sn.ps["speed"] > 0:
                            delta_yaw_deg = short2angle(sn.ps["delta_angles[1]"] & 0xFFFF)
                        if not recording_active:
                            drift = sn.server_time - (
                                base_srv + int((time.monotonic() - base_wall) * 1000)
                            )
                            if abs(drift) > 32:
                                base_srv += drift
                                if last_cmd_t < sn.server_time - 32:
                                    last_cmd_t = sn.server_time

            def pump_ticks(n_ticks: int, tick_fn):
                """Emit exact deterministic per-tick inputs for `n_ticks` 8ms ticks."""
                nonlocal last_cmd_t, cmds, base_wall, base_srv, delta_yaw_deg
                for step_i in range(n_ticks):
                    next_cmd_t = last_cmd_t + 8
                    # Wait until server time catches up so we never run ahead of svs.time
                    while True:
                        now_srv = base_srv + int((time.monotonic() - base_wall) * 1000)
                        if now_srv >= next_cmd_t:
                            break
                        for sn in cl.poll(0.001):
                            if sn.ps["pm_type"] == 0 and sn.ps["speed"] > 0:
                                delta_yaw_deg = short2angle(sn.ps["delta_angles[1]"] & 0xFFFF)
                    last_cmd_t = next_cmd_t
                    f2, r2, u2, b2, y2, p2 = tick_fn(
                        step_i, cl.latest_snap.ps if cl.latest_snap else None
                    )
                    rel_yaw = y2 - delta_yaw_deg
                    cmds.append(
                        UserCmd(
                            serverTime=last_cmd_t,
                            angles=[angle2short(p2), angle2short(rel_yaw), 0],
                            forwardmove=int(f2),
                            rightmove=int(r2),
                            upmove=int(u2),
                            buttons=int(b2),
                        )
                    )
                    if len(cmds) > 24:
                        cmds = cmds[-24:]
                    cl.send_usercmds(cmds)
                    for sn in cl.poll(0.001):
                        if sn.ps["pm_type"] == 0 and sn.ps["speed"] > 0:
                            delta_yaw_deg = short2angle(sn.ps["delta_angles[1]"] & 0xFFFF)

            # Settle cleanly on ground after spawn
            pump(0.85, yaw_deg=spawn[3])
            mark_start()
            actions_fn(pump, pump_ticks, cl)
            # Small flush wait so last packets arrive at server
            time.sleep(0.06)
            cl.close()
        except Exception as exc:
            connect_failed = True
            print(f"  [retry {attempt+1}] {name}: {exc}", file=sys.stderr)
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=3)
            except Exception:
                proc.kill()

        if connect_failed:
            time.sleep(0.3)
            continue

        # Parse trace
        raw_steps = []
        if trace_path.exists():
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

        frames = []
        bad_dt = 0
        for idx, r in enumerate(raw_steps):
            dt_ms = 8 if idx == 0 else (r["ps_t"] - raw_steps[idx - 1]["ps_t"])
            if idx > 0 and dt_ms != 8:
                bad_dt += 1
            abs_yaw_deg = (delta_yaw_deg + short2angle(r["ang"][1] & 0xFFFF)) % 360.0
            abs_pitch_deg = short2angle(r["ang"][0] & 0xFFFF)
            if abs_pitch_deg > 180.0:
                abs_pitch_deg -= 360.0
            frames.append(
                {
                    "tick": idx,
                    "command_time_ms": r["ps_t"],
                    "dt_ms": dt_ms,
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
                        "stats": r["stats"],
                        "viewheight": r["vh"],
                        "pm_flags": r["pmf"],
                        "pm_time": r["pmt"],
                        "speed": r["spd"],
                        "gravity": r["grav"],
                        "on_ground": r["gnd"] == 1022,
                        "ground_entity": r["gnd"],
                        "weapon": r["weap"],
                    },
                }
            )

        if len(frames) >= 20 and bad_dt == 0:
            return {
                "scenario": name,
                "oracle_version": "Urban Terror 4.3.4 (q3urt43 Jun 18 2018)",
                "oracle_binary": bin_path.name,
                "sample_rate_hz": 125,
                "cvars": {
                    "pmove_fixed": 1,
                    "pmove_msec": 8,
                    "g_gravity": 800,
                    "g_gametype": gametype,
                    "g_stamina": g_stamina,
                    "g_walljumps": 3,
                },
                "spawn": {"pos": list(spawn[:3]), "yaw_deg": spawn[3]},
                "arena_file": "adversarial_arena.json",
                "num_frames": len(frames),
                "bad_dt_count": bad_dt,
                "frames": frames,
            }
        print(
            f"  [retry {attempt+1}] {name}: frames={len(frames)} bad_dt={bad_dt}",
            file=sys.stderr,
        )

    return {
        "scenario": name,
        "oracle_version": "Urban Terror 4.3.4 (q3urt43 Jun 18 2018)",
        "oracle_binary": bin_path.name,
        "sample_rate_hz": 125,
        "cvars": {
            "pmove_fixed": 1,
            "pmove_msec": 8,
            "g_gravity": 800,
            "g_gametype": gametype,
            "g_stamina": g_stamina,
            "g_walljumps": 3,
        },
        "spawn": {"pos": list(spawn[:3]), "yaw_deg": spawn[3]},
        "arena_file": "adversarial_arena.json",
        "num_frames": len(frames),
        "bad_dt_count": bad_dt,
        "frames": frames,
    }


def make_chaos_fn(seed: int, start_yaw: float):
    """Deterministic seeded chaotic input generator (500 ticks)."""

    def _fn(pump, pump_ticks, cl):
        rng = random.Random(seed)
        state = {
            "fwd": 0,
            "right": 0,
            "up": 0,
            "btns": 0,
            "yaw": start_yaw,
            "yaw_rate": 0.0,
            "pitch": 0.0,
            "pitch_rate": 0.0,
            "hold_move": 0,
            "hold_up": 0,
            "hold_btn": 0,
            "hold_turn": 0,
        }

        def tick_fn(i, ps):
            if state["hold_move"] <= 0:
                state["fwd"] = rng.choice([-127, 0, 127, 127, 127])
                state["right"] = rng.choice([-127, 0, 0, 127])
                state["hold_move"] = rng.randint(4, 32)
            else:
                state["hold_move"] -= 1

            if state["hold_up"] <= 0:
                r = rng.random()
                if r < 0.25:
                    state["up"] = 127
                    state["hold_up"] = rng.randint(1, 14)
                elif r < 0.48:
                    state["up"] = -127
                    state["hold_up"] = rng.randint(3, 35)
                else:
                    state["up"] = 0
                    state["hold_up"] = rng.randint(4, 24)
            else:
                state["hold_up"] -= 1

            if state["hold_btn"] <= 0:
                r = rng.random()
                if r < 0.45:
                    state["btns"] = BUTTON_SPRINT
                elif r < 0.62:
                    state["btns"] = BUTTON_WALKING
                else:
                    state["btns"] = 0
                state["hold_btn"] = rng.randint(5, 40)
            else:
                state["hold_btn"] -= 1

            if state["hold_turn"] <= 0:
                state["yaw_rate"] = rng.uniform(-6.0, 6.0)
                state["pitch_rate"] = rng.uniform(-1.5, 1.5)
                state["hold_turn"] = rng.randint(5, 30)
            else:
                state["hold_turn"] -= 1

            state["yaw"] = (state["yaw"] + state["yaw_rate"]) % 360.0
            state["pitch"] = max(-55.0, min(55.0, state["pitch"] + state["pitch_rate"]))

            fwd = state["fwd"]
            right = state["right"]
            if state["btns"] & BUTTON_WALKING:
                fwd = int(fwd * 64 / 127)
                right = int(right * 64 / 127)
            return (fwd, right, state["up"], state["btns"], state["yaw"], state["pitch"])

        pump_ticks(500, tick_fn)

    return _fn


def build_adversarial_scenarios():
    """Return ordered dict: name -> (category, spawn, gametype, g_stamina, actions_fn)."""
    scenarios = {}

    # =========================================================================
    # A. STAMINA & EXHAUSTION BOUNDARY ATTACKS
    # =========================================================================
    def a1_diag_back_strafe(pump, pump_ticks, cl):
        # W+D+SPRINT
        pump(1.0, fwd=127, right=127, btns=BUTTON_SPRINT, yaw_deg=0.0)
        pump(0.4, yaw_deg=0.0)
        # W+A+SPRINT
        pump(1.0, fwd=127, right=-127, btns=BUTTON_SPRINT, yaw_deg=0.0)
        pump(0.4, yaw_deg=0.0)
        # S+SPRINT (backpedal + sprint)
        pump(1.0, fwd=-127, right=0, btns=BUTTON_SPRINT, yaw_deg=0.0)
        pump(0.4, yaw_deg=0.0)
        # A+SPRINT (strafe-only + sprint)
        pump(1.0, fwd=0, right=-127, btns=BUTTON_SPRINT, yaw_deg=0.0)

    scenarios["A1_diag_back_strafe_sprint"] = (
        "A_stamina",
        (0, 0, 25, 0),
        0,
        0,
        a1_diag_back_strafe,
    )

    def a2_exhaustion_crossing(pump, pump_ticks, cl):
        # Sprint from 300 down through <75 fatigue band all the way to 0 exhausted
        pump(5.2, fwd=127, btns=BUTTON_SPRINT, yaw_deg=0.0)
        # Keep holding sprint while exhausted + jump + land + crouch
        pump(0.04, fwd=127, up=127, btns=BUTTON_SPRINT, yaw_deg=0.0)
        pump(0.75, fwd=127, up=0, btns=BUTTON_SPRINT, yaw_deg=0.0)
        pump(0.30, fwd=127, up=-127, btns=BUTTON_SPRINT, yaw_deg=0.0)
        # Walk regen then idle regen back above 75
        pump(1.2, fwd=64, btns=BUTTON_WALKING, yaw_deg=0.0)
        pump(1.8, fwd=0, btns=0, yaw_deg=0.0)
        # Re-sprint & jump after crossing above 75
        pump(0.8, fwd=127, btns=BUTTON_SPRINT, yaw_deg=0.0)
        pump(0.04, fwd=127, up=127, btns=BUTTON_SPRINT, yaw_deg=0.0)
        pump(0.75, fwd=127, up=0, btns=BUTTON_SPRINT, yaw_deg=0.0)

    scenarios["A2_exhaustion_crossing"] = (
        "A_stamina",
        (-2800, 0, 25, 0),
        0,
        0,
        a2_exhaustion_crossing,
    )

    def a3_crouch_spam(pump, pump_ticks, cl):
        # Rapid crouch toggling every 3 ticks while running forward
        def moving_spam(i, ps):
            up = -127 if ((i // 3) % 2 == 0) else 0
            return (127, 0, up, 0, 0.0, 0.0)

        pump_ticks(120, moving_spam)

        # Rapid crouch toggling every 4 ticks while standing still
        def idle_spam(i, ps):
            up = -127 if ((i // 4) % 2 == 0) else 0
            return (0, 0, up, 0, 0.0, 0.0)

        pump_ticks(80, idle_spam)

        # Jump + mid-air crouch toggle spam
        pump_ticks(4, lambda i, ps: (127, 0, 127, 0, 0.0, 0.0))

        def air_crouch_spam(i, ps):
            up = -127 if ((i // 4) % 2 == 0) else 0
            return (127, 0, up, 0, 0.0, 0.0)

        pump_ticks(96, air_crouch_spam)

    scenarios["A3_crouch_spam_and_air"] = (
        "A_stamina",
        (-500, 0, 25, 0),
        0,
        0,
        a3_crouch_spam,
    )

    def a4_exhausted_walljump(pump, pump_ticks, cl):
        # Sprint along chimney x-axis to burn stamina down below 50, then wall-jump into exhaustion
        pump(3.6, fwd=127, btns=BUTTON_SPRINT, yaw_deg=0.0)
        # Turn toward north wall y=832
        pump(0.18, fwd=127, yaw_deg=90.0)
        pump(0.032, fwd=127, up=127, yaw_deg=90.0)
        pump(0.36, fwd=127, up=0, yaw_deg=90.0)
        # WJ #1 at low/0 stamina
        pump(0.04, fwd=127, up=127, yaw_deg=90.0)
        pump(0.45, fwd=127, up=0, yaw_deg=270.0)
        # WJ #2 at 0 stamina
        pump(0.04, fwd=127, up=127, yaw_deg=270.0)
        pump(0.50, fwd=127, up=0, yaw_deg=270.0)

    scenarios["A4_exhausted_walljump"] = (
        "A_stamina",
        (-400, 768, 25, 0),
        0,
        0,
        a4_exhausted_walljump,
    )

    def a5_sprint_recovery_rampup(pump, pump_ticks, cl):
        # Drain to 0 stamina, idle regen to ~17, then hold W+SPRINT from standstill (tests <=100 speed regen + no hysteresis)
        pump_ticks(690, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(45, lambda i, ps: (0, 0, 0, 0, 0.0, 0.0))
        pump_ticks(120, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))

    scenarios["A5_sprint_recovery_rampup"] = (
        "A_stamina",
        (-2800, 0, 25, 0),
        0,
        0,
        a5_sprint_recovery_rampup,
    )

    # =========================================================================
    # B. POWERSLIDE EDGE-CASE ATTACKS
    # =========================================================================
    def b1_flat_crouch_no_jump(pump, pump_ticks, cl):
        # Sprint to 329 QU/s on flat ground, then crouch WITHOUT jumping!
        pump(1.15, fwd=127, btns=BUTTON_SPRINT, yaw_deg=0.0)
        pump(1.0, fwd=127, up=-127, btns=BUTTON_SPRINT, yaw_deg=0.0)

    scenarios["B1_flat_crouch_no_jump"] = (
        "B_powerslide",
        (-1000, 0, 25, 0),
        9,
        2,
        b1_flat_crouch_no_jump,
    )

    def make_borderline_ps(sprint_ticks: int, air_sprint: bool):
        def _fn(pump, pump_ticks, cl):
            pump_ticks(sprint_ticks, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
            btns_air = BUTTON_SPRINT if air_sprint else 0
            pump_ticks(4, lambda i, ps: (127, 0, 127, btns_air, 0.0, 0.0))
            pump_ticks(52, lambda i, ps: (127, 0, 0, btns_air, 0.0, 0.0))
            pump_ticks(110, lambda i, ps: (127, 0, -127, btns_air, 0.0, 0.0))

        return _fn

    # Borderline landing speeds: ~260, ~295, ~310, ~340 QU/s
    scenarios["B2_ps_borderline_260"] = (
        "B_powerslide",
        (-1000, 0, 25, 0),
        9,
        2,
        make_borderline_ps(38, air_sprint=False),
    )
    scenarios["B3_ps_borderline_295"] = (
        "B_powerslide",
        (-1000, 0, 25, 0),
        9,
        2,
        make_borderline_ps(54, air_sprint=False),
    )
    scenarios["B4_ps_borderline_310"] = (
        "B_powerslide",
        (-1000, 0, 25, 0),
        9,
        2,
        make_borderline_ps(68, air_sprint=False),
    )
    scenarios["B5_ps_borderline_340"] = (
        "B_powerslide",
        (-1000, 0, 25, 0),
        9,
        2,
        make_borderline_ps(130, air_sprint=True),
    )

    def b6_ps_hard_steer(pump, pump_ticks, cl):
        pump_ticks(130, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(4, lambda i, ps: (127, 0, 127, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(52, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        # Land into powerslide, then steer aggressively right then left
        pump_ticks(40, lambda i, ps: (127, 0, -127, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(50, lambda i, ps: (127, 127, -127, 0, -2.5 * i, 0.0))
        pump_ticks(60, lambda i, ps: (127, -127, -127, 0, -125.0 + 3.0 * i, 0.0))

    scenarios["B6_ps_hard_steer"] = (
        "B_powerslide",
        (-1800, 0, 25, 0),
        9,
        2,
        b6_ps_hard_steer,
    )

    def b7_ps_early_jump_uncrouch(pump, pump_ticks, cl):
        # Part 1: Jump OUT of powerslide early (right after landing)
        pump_ticks(130, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(4, lambda i, ps: (127, 0, 127, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(52, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(42, lambda i, ps: (127, 0, -127, BUTTON_SPRINT, 0.0, 0.0))
        # Jump out mid-slide!
        pump_ticks(5, lambda i, ps: (127, 0, 127, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(95, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        # Part 2: Release crouch mid-powerslide
        pump_ticks(4, lambda i, ps: (127, 0, 127, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(52, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(42, lambda i, ps: (127, 0, -127, BUTTON_SPRINT, 0.0, 0.0))
        # Release crouch mid-slide!
        pump_ticks(75, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))

    scenarios["B7_ps_early_jump_uncrouch"] = (
        "B_powerslide",
        (-2400, 0, 25, 0),
        9,
        2,
        b7_ps_early_jump_uncrouch,
    )

    def b8_ps_uphill_ramp(pump, pump_ticks, cl):
        # Spawn (-220, -2450, 25, 0); 21.8-deg ramp starts at x=256..576
        pump_ticks(125, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(4, lambda i, ps: (127, 0, 127, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(40, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(130, lambda i, ps: (127, 0, -127, BUTTON_SPRINT, 0.0, 0.0))

    scenarios["B8_ps_uphill_ramp"] = (
        "B_powerslide",
        (-220, -2450, 25, 0),
        9,
        2,
        b8_ps_uphill_ramp,
    )

    def b9_ps_exhausted(pump, pump_ticks, cl):
        # Sprint 3.55s -> stamina drops below 50 while speed ~315 -> jump + crouch-land into exhausted powerslide!
        pump_ticks(440, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(4, lambda i, ps: (127, 0, 127, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(52, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(125, lambda i, ps: (127, 0, -127, BUTTON_SPRINT, 0.0, 0.0))

    scenarios["B9_ps_exhausted"] = (
        "B_powerslide",
        (-2800, 0, 25, 0),
        0,
        0,
        b9_ps_exhausted,
    )

    def b10_ps_no_sprint_stamina(pump, pump_ticks, cl):
        # Powerslide in normal stamina mode WITHOUT holding Sprint during the slide!
        pump_ticks(130, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(4, lambda i, ps: (127, 0, 127, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(50, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(110, lambda i, ps: (127, 0, -127, 0, 0.0, 0.0))

    scenarios["B10_ps_no_sprint_stamina"] = (
        "B_powerslide",
        (-1400, 0, 25, 0),
        0,
        0,
        b10_ps_no_sprint_stamina,
    )

    # =========================================================================
    # C. WALL-JUMP & AUTO-JUMP TORTURE
    # =========================================================================
    def c1_autojump_hold_space(pump, pump_ticks, cl):
        pump_ticks(60, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        # Hold Space (up=127) continuously for 2.2s across multiple touchdowns!
        pump_ticks(275, lambda i, ps: (127, 0, 127, BUTTON_SPRINT, 0.0, 0.0))

    scenarios["C1_autojump_hold_space"] = (
        "C_walljump",
        (-1200, 0, 25, 0),
        9,
        2,
        c1_autojump_hold_space,
    )

    def c2_walljump_hold_space(pump, pump_ticks, cl):
        # Run toward north wall y=832, press AND HOLD Space continuously!
        pump_ticks(22, lambda i, ps: (127, 0, 0, 0, 90.0, 0.0))
        pump_ticks(140, lambda i, ps: (127, 0, 127, 0, 90.0, 0.0))

    scenarios["C2_walljump_hold_space"] = (
        "C_walljump",
        (0, 768, 25, 90),
        9,
        2,
        c2_walljump_hold_space,
    )

    def c3_wj_rising_and_4th(pump, pump_ticks, cl):
        # Test pressing fresh jump against north wall while STILL RISING (vel.z > 0)
        pump_ticks(24, lambda i, ps: (127, 0, 0, 0, 90.0, 0.0))
        pump_ticks(3, lambda i, ps: (127, 0, 127, 0, 90.0, 0.0))
        pump_ticks(8, lambda i, ps: (127, 0, 0, 0, 90.0, 0.0))
        # Fresh jump while rising (tick ~11 after jump, vel.z ~ +200!)
        pump_ticks(4, lambda i, ps: (127, 0, 127, 0, 90.0, 0.0))
        pump_ticks(34, lambda i, ps: (127, 0, 0, 0, 90.0, 0.0))
        # Now falling against north wall -> WJ #1
        pump_ticks(4, lambda i, ps: (127, 0, 127, 0, 90.0, 0.0))
        pump_ticks(58, lambda i, ps: (127, 0, 0, 0, 270.0, 0.0))
        # WJ #2 off south wall
        pump_ticks(4, lambda i, ps: (127, 0, 127, 0, 270.0, 0.0))
        pump_ticks(58, lambda i, ps: (127, 0, 0, 0, 90.0, 0.0))
        # WJ #3 off north wall
        pump_ticks(4, lambda i, ps: (127, 0, 127, 0, 90.0, 0.0))
        pump_ticks(58, lambda i, ps: (127, 0, 0, 0, 270.0, 0.0))
        # Attempt WJ #4 off south wall
        pump_ticks(6, lambda i, ps: (127, 0, 127, 0, 270.0, 0.0))
        pump_ticks(50, lambda i, ps: (127, 0, 0, 0, 270.0, 0.0))

    scenarios["C3_wj_rising_and_4th"] = (
        "C_walljump",
        (0, 768, 25, 90),
        9,
        2,
        c3_wj_rising_and_4th,
    )

    def c4_wj_corner90(pump, pump_ticks, cl):
        # Spawn (2400, 1056, 25, 45) facing 45 deg into 90-deg corner (2560, 1216)
        pump_ticks(60, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 45.0, 0.0))
        pump_ticks(4, lambda i, ps: (127, 0, 127, BUTTON_SPRINT, 45.0, 0.0))
        pump_ticks(46, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 45.0, 0.0))
        # Press fresh jump right inside the 90-deg corner!
        pump_ticks(5, lambda i, ps: (127, 0, 127, 0, 45.0, 0.0))
        pump_ticks(65, lambda i, ps: (127, 0, 0, 0, 225.0, 0.0))

    scenarios["C4_wj_corner90"] = (
        "C_walljump",
        (2400, 1056, 25, 45),
        9,
        2,
        c4_wj_corner90,
    )

    def c5_wj_shallow_graze(pump, pump_ticks, cl):
        # Spawn (0, 800, 25, 15) grazing north wall at y=832 at shallow 15-deg angle
        pump_ticks(40, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 15.0, 0.0))
        pump_ticks(4, lambda i, ps: (127, 0, 127, BUTTON_SPRINT, 15.0, 0.0))
        pump_ticks(46, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 15.0, 0.0))
        pump_ticks(5, lambda i, ps: (127, 0, 127, 0, 15.0, 0.0))
        pump_ticks(75, lambda i, ps: (127, 0, 0, 0, 0.0, 0.0))

    scenarios["C5_wj_shallow_graze"] = (
        "C_walljump",
        (0, 800, 25, 15),
        9,
        2,
        c5_wj_shallow_graze,
    )

    def c6_wj_steep_ramp_55deg(pump, pump_ticks, cl):
        # Spawn (96, -2850, 25, 0) facing 55-deg steep non-walkable ramp at x=256..396
        pump_ticks(70, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(4, lambda i, ps: (127, 0, 127, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(44, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        # Press fresh jump against 55-deg slope!
        pump_ticks(5, lambda i, ps: (127, 0, 127, 0, 0.0, 0.0))
        pump_ticks(95, lambda i, ps: (127, 0, 0, 0, 0.0, 0.0))

    scenarios["C6_wj_steep_ramp_55deg"] = (
        "C_walljump",
        (96, -2850, 25, 0),
        9,
        2,
        c6_wj_steep_ramp_55deg,
    )

    # =========================================================================
    # D. STEPS, SLOPES, LOW CEILINGS, MANTLE/LEDGE-GRAB & HIGH DROPS
    # =========================================================================
    def d1_low_ceiling_44qu(pump, pump_ticks, cl):
        # Spawn (160, -1700, 25, 0) facing 44-QU crouch tunnel x=256..768
        # Crouch-walk into tunnel (past x=350), release crouch INSIDE tunnel, keep walking out past x=768!
        pump_ticks(260, lambda i, ps: (127, 0, -127, 0, 0.0, 0.0))
        # Release crouch while strictly under 44-QU ceiling -> must stay crouched until clearing x=768!
        pump_ticks(450, lambda i, ps: (127, 0, 0, 0, 0.0, 0.0))

    scenarios["D1_low_ceiling_44qu"] = (
        "D_geometry",
        (160, -1700, 25, 0),
        9,
        2,
        d1_low_ceiling_44qu,
    )

    def d1b_low_ceiling_52qu(pump, pump_ticks, cl):
        # Spawn (160, -2200, 25, 0) facing 52-QU crouch tunnel x=256..768 (fits UrT 48-QU crouch, blocks 69-QU stand)
        pump_ticks(260, lambda i, ps: (127, 0, -127, 0, 0.0, 0.0))
        pump_ticks(450, lambda i, ps: (127, 0, 0, 0, 0.0, 0.0))

    scenarios["D1b_low_ceiling_52qu"] = (
        "D_geometry",
        (160, -2200, 25, 0),
        9,
        2,
        d1b_low_ceiling_52qu,
    )

    def d2_stand_ceiling_60qu(pump, pump_ticks, cl):
        # Spawn (160, -2000, 25, 0) facing 60-QU ceiling x=256..768 -> tests standing hull maxs.z!
        pump_ticks(220, lambda i, ps: (127, 0, 0, 0, 0.0, 0.0))

    scenarios["D2_stand_ceiling_60qu"] = (
        "D_geometry",
        (160, -2000, 25, 0),
        9,
        2,
        d2_stand_ceiling_60qu,
    )

    def d3_steps_16qu(pump, pump_ticks, cl):
        # Run & sprint & crouch across 4x 16-QU steps (x=256, 512, 768, 1024)
        pump_ticks(160, lambda i, ps: (127, 0, 0, 0, 0.0, 0.0))
        pump_ticks(160, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(120, lambda i, ps: (127, 0, -127, 0, 180.0, 0.0))

    scenarios["D3_steps_16qu"] = (
        "D_geometry",
        (120, -700, 25, 0),
        9,
        2,
        d3_steps_16qu,
    )

    def d4_steps_18qu(pump, pump_ticks, cl):
        # Run, sprint, crouch across 3x 18-QU steps (exact Q3 STEPSIZE boundary)
        pump_ticks(180, lambda i, ps: (127, 0, 0, 0, 0.0, 0.0))
        pump_ticks(160, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(140, lambda i, ps: (127, 0, -127, 0, 180.0, 0.0))

    scenarios["D4_steps_18qu"] = (
        "D_geometry",
        (120, -1000, 25, 0),
        9,
        2,
        d4_steps_18qu,
    )

    def d5_steps_20qu(pump, pump_ticks, cl):
        # Sprint into 20-QU block (above 18-QU STEPSIZE), then crouch into it, then jump over
        pump_ticks(120, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(60, lambda i, ps: (127, 0, -127, 0, 0.0, 0.0))
        pump_ticks(5, lambda i, ps: (127, 0, 127, 0, 0.0, 0.0))
        pump_ticks(100, lambda i, ps: (127, 0, 0, 0, 0.0, 0.0))

    scenarios["D5_steps_20qu"] = (
        "D_geometry",
        (120, -1300, 25, 0),
        9,
        2,
        d5_steps_20qu,
    )

    def d6_ramp_jump_22deg(pump, pump_ticks, cl):
        # Sprint up 21.8-deg ramp (x=256..576) and jump mid-ramp!
        pump_ticks(115, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(5, lambda i, ps: (127, 0, 127, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(140, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))

    scenarios["D6_ramp_jump_22deg"] = (
        "D_geometry",
        (60, -2450, 25, 0),
        9,
        2,
        d6_ramp_jump_22deg,
    )

    def make_mantle_fn(sprint_approach: bool, run_ticks: int):
        def _fn(pump, pump_ticks, cl):
            b = BUTTON_SPRINT if sprint_approach else 0
            pump_ticks(run_ticks, lambda i, ps: (127, 0, 0, b, 0.0, 0.0))
            # Jump near ledge and hold forward + jump to trigger ledge-grab/mantle
            pump_ticks(140, lambda i, ps: (127, 0, 127, b, 0.0, 0.0))
            pump_ticks(80, lambda i, ps: (127, 0, 0, 0, 0.0, 0.0))

        return _fn

    scenarios["D7_mantle_48qu"] = (
        "D_geometry",
        (150, 1625, 25, 0),
        0,
        0,
        make_mantle_fn(False, 45),
    )
    scenarios["D8_mantle_64qu"] = (
        "D_geometry",
        (150, 1975, 25, 0),
        0,
        0,
        make_mantle_fn(True, 36),
    )
    scenarios["D9_mantle_80qu"] = (
        "D_geometry",
        (150, 2325, 25, 0),
        0,
        0,
        make_mantle_fn(True, 36),
    )

    def d10_high_drop_standing(pump, pump_ticks, cl):
        # Run off 320-QU platform standing, plummet onto z=0 floor, keep running 2.0s after landing
        pump_ticks(380, lambda i, ps: (127, 0, 0, 0, 0.0, 0.0))

    scenarios["D10_high_drop_standing"] = (
        "D_geometry",
        (-64, -3300, 345, 0),
        0,
        0,
        d10_high_drop_standing,
    )

    def d11_high_drop_crouched(pump, pump_ticks, cl):
        # Run off 320-QU platform, hold CROUCH during fall and impact, then stand and run
        pump_ticks(55, lambda i, ps: (127, 0, 0, 0, 0.0, 0.0))
        pump_ticks(160, lambda i, ps: (127, 0, -127, 0, 0.0, 0.0))
        pump_ticks(180, lambda i, ps: (127, 0, 0, 0, 0.0, 0.0))

    scenarios["D11_high_drop_crouched"] = (
        "D_geometry",
        (-64, -3300, 345, 0),
        0,
        0,
        d11_high_drop_crouched,
    )

    # =========================================================================
    # E. LONG-HORIZON STRAFE-JUMP & AIR-CONTROL ATTACKS
    # =========================================================================
    def e1_strafe_jump_8hop(pump, pump_ticks, cl):
        pump_ticks(100, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        yaw_state = {"yaw": 0.0}
        for j in range(8):
            sign = 1 if (j % 2 == 0) else -1
            pump_ticks(3, lambda i, ps, s=sign: (127, 127 * s, 127, BUTTON_SPRINT, yaw_state["yaw"], 0.0))

            def air_steer(i, ps, s=sign):
                if ps is not None:
                    vx, vy = ps["velocity[0]"], ps["velocity[1]"]
                    spd = math.hypot(vx, vy)
                    if spd > 10.0:
                        vel_deg = math.degrees(math.atan2(vy, vx))
                        wish_spd = 220.0
                        cos_opt = max(-1.0, min(1.0, (wish_spd - wish_spd * 0.008) / spd))
                        opt_deg = math.degrees(math.acos(cos_opt))
                        wish_target = vel_deg - s * (opt_deg + 2.0)
                        yaw_state["yaw"] = wish_target + s * 45.0
                return (127, 127 * s, 0, BUTTON_SPRINT, yaw_state["yaw"], 0.0)

            pump_ticks(89, air_steer)

    scenarios["E1_strafe_jump_8hop"] = (
        "E_aircontrol",
        (-3400, 0, 25, 0),
        9,
        2,
        e1_strafe_jump_8hop,
    )

    def e2_air_control_modes(pump, pump_ticks, cl):
        # 1. Pure A/D air-strafe (no W!) with smooth yaw sweep
        pump_ticks(80, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(3, lambda i, ps: (0, 127, 127, 0, 0.0, 0.0))
        pump_ticks(45, lambda i, ps: (0, 127, 0, 0, -1.2 * i, 0.0))
        pump_ticks(45, lambda i, ps: (0, -127, 0, 0, -54.0 + 1.2 * i, 0.0))

        # 2. W+D air-strafe with extreme pitch tilts (+45 deg and -50 deg)
        pump_ticks(30, lambda i, ps: (127, 0, 0, 0, 0.0, 45.0))
        pump_ticks(3, lambda i, ps: (127, 127, 127, 0, 0.0, 45.0))
        pump_ticks(45, lambda i, ps: (127, 127, 0, 0, -0.8 * i, 45.0))
        pump_ticks(45, lambda i, ps: (127, -127, 0, 0, -36.0 + 0.8 * i, -50.0))

        # 3. 180-deg mid-air flick holding W + mid-air crouch
        pump_ticks(50, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(3, lambda i, ps: (127, 0, 127, BUTTON_SPRINT, 0.0, 0.0))
        pump_ticks(30, lambda i, ps: (127, 0, 0, BUTTON_SPRINT, 0.0, 0.0))
        # Instant 180-deg yaw flick + crouch mid-air!
        pump_ticks(65, lambda i, ps: (127, 0, -127, 0, 180.0, 0.0))

    scenarios["E2_air_control_modes"] = (
        "E_aircontrol",
        (-2200, 0, 25, 0),
        9,
        2,
        e2_air_control_modes,
    )

    # =========================================================================
    # F. SEEDED CHAOTIC INPUT FUZZING (5 seeds x 500 ticks in Chaos Playground)
    # =========================================================================
    chaos_configs = [
        ("F1_chaos_seed1", 101, (-2000, 2000, 25, 0), 0, 0),
        ("F2_chaos_seed2", 202, (-2000, 2000, 25, 90), 0, 0),
        ("F3_chaos_seed3", 303, (-2000, 2000, 25, 225), 0, 0),
        ("F4_chaos_seed4", 404, (-2000, 2000, 25, 135), 9, 2),
        ("F5_chaos_seed5", 505, (-2100, 1800, 43, 315), 9, 2),
    ]
    for cname, seed, spawn, gt, stam in chaos_configs:
        scenarios[cname] = (
            "F_chaos",
            spawn,
            gt,
            stam,
            make_chaos_fn(seed, spawn[3]),
        )

    return scenarios


def vec_dist(a: List[float], b: List[float]) -> float:
    return math.sqrt((a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2 + (a[2] - b[2]) ** 2)


def diff_scenario(
    traj_path: Path,
    arena_json_path: Path,
    sim_runner_bin: Path,
    pos_tol: float = 1.0,
    vel_tol: float = 2.0,
    stam_tol: float = 2.0,
    vh_tol: float = 0.5,
) -> Dict:
    oracle = json.loads(traj_path.read_text())
    raw_sim = subprocess.check_output(
        [str(sim_runner_bin), str(traj_path), str(arena_json_path)], text=True
    )
    sim = json.loads(raw_sim)

    o_frames = oracle["frames"]
    s_frames = sim["frames"]
    n = min(len(o_frames), len(s_frames))

    max_pos_err = 0.0
    max_vel_err = 0.0
    max_stam_err = 0.0
    max_vh_err = 0.0
    gnd_mismatches = 0
    first_div: Optional[Dict] = None

    def pack_frame(idx: int) -> Dict:
        of = o_frames[idx]["state"]
        sf = s_frames[idx]
        return {
            "tick": idx,
            "cmd_t": o_frames[idx]["command_time_ms"],
            "dt_ms": o_frames[idx]["dt_ms"],
            "input": o_frames[idx]["input"],
            "urt": {
                "pos": [round(v, 3) for v in of["pos"]],
                "vel": [round(v, 2) for v in of["vel"]],
                "stamina": of["stamina"],
                "stamina_raw": of["stamina_raw"],
                "health": of["health"],
                "viewheight": of["viewheight"],
                "on_ground": of["on_ground"],
                "pm_flags": of["pm_flags"],
                "pm_time": of["pm_time"],
                "speed": of["speed"],
                "gnd_ent": of["ground_entity"],
            },
            "sim": {
                "pos": [round(v, 3) for v in sf["pos"]],
                "vel": [round(v, 2) for v in sf["vel"]],
                "stamina": round(sf["stamina"], 2),
                "viewheight": round(sf["viewheight"], 2),
                "on_ground": sf["on_ground"],
                "mode": sf["mode"],
                "wj_used": sf["wall_jumps_used"],
            },
        }

    for i in range(n):
        of = o_frames[i]["state"]
        sf = s_frames[i]
        pe = vec_dist(of["pos"], sf["pos"])
        ve = vec_dist(of["vel"], sf["vel"])
        se = abs(of["stamina"] - sf["stamina"])
        vhe = abs(of["viewheight"] - sf["viewheight"])
        gnd_diff = of["on_ground"] != sf["on_ground"]

        if pe > max_pos_err:
            max_pos_err = pe
        if ve > max_vel_err:
            max_vel_err = ve
        if se > max_stam_err:
            max_stam_err = se
        if vhe > max_vh_err:
            max_vh_err = vhe
        if gnd_diff:
            gnd_mismatches += 1

        reasons = []
        if pe > pos_tol:
            reasons.append(f"pos={pe:.3f}")
        if ve > vel_tol:
            reasons.append(f"vel={ve:.3f}")
        if se > stam_tol:
            reasons.append(f"stam={se:.2f}")
        if vhe > vh_tol:
            reasons.append(f"vh={vhe:.2f}")
        if gnd_diff:
            reasons.append(f"gnd({of['on_ground']}!={sf['on_ground']})")

        if first_div is None and reasons:
            window = []
            for j in range(max(0, i - 1), min(n, i + 4)):
                window.append(pack_frame(j))
            first_div = {
                "tick": i,
                "reasons": reasons,
                "pos_err_qu": round(pe, 4),
                "vel_err_ups": round(ve, 4),
                "stamina_err": round(se, 2),
                "viewheight_err": round(vhe, 2),
                "window": window,
            }

    passed = first_div is None
    return {
        "scenario": oracle["scenario"],
        "ticks": n,
        "bad_dt_count": oracle.get("bad_dt_count", 0),
        "passed": passed,
        "max_pos_err_qu": round(max_pos_err, 3),
        "max_vel_err_ups": round(max_vel_err, 3),
        "max_stamina_err": round(max_stam_err, 2),
        "max_viewheight_err": round(max_vh_err, 2),
        "gnd_mismatches": gnd_mismatches,
        "first_divergence_tick": first_div["tick"] if first_div else None,
        "first_divergence": first_div,
    }


def main():
    parser = argparse.ArgumentParser(
        description="Adversarial Red-Team Differential Physics Fuzzer (UrT 4.3.4 vs sim-core)"
    )
    parser.add_argument("--cache-dir", default=str(DEFAULT_CACHE))
    parser.add_argument("--adv-dir", default=str(DEFAULT_ADV_DIR))
    parser.add_argument("--scenarios", nargs="*", help="Subset of scenario names to run")
    parser.add_argument("--workers", type=int, default=4, help="Parallel UrT oracle servers")
    parser.add_argument("--base-port", type=int, default=28100)
    parser.add_argument("--diff-only", action="store_true", help="Skip recording; diff existing adversarial trajectories")
    parser.add_argument("--re-record", action="store_true", help="Force re-recording even if trajectory JSON exists")
    parser.add_argument("--pos-tol", type=float, default=1.0)
    parser.add_argument("--vel-tol", type=float, default=2.0)
    parser.add_argument("--stam-tol", type=float, default=2.0)
    parser.add_argument("--vh-tol", type=float, default=0.5)
    args = parser.parse_args()

    cache_dir = Path(args.cache_dir)
    adv_dir = Path(args.adv_dir)
    traj_dir = adv_dir / "trajectories"
    traj_dir.mkdir(parents=True, exist_ok=True)

    # Always write canonical adversarial_arena.json for sim-runner
    arena_json_path = adv_dir / "adversarial_arena.json"
    arena_bsp_default = adv_dir / "home/q3ut4/maps/adversarial_arena.bsp"
    adversarial_arena.write_arena(arena_bsp_default, arena_json_path)

    all_scenarios = build_adversarial_scenarios()
    selected = args.scenarios if args.scenarios else list(all_scenarios.keys())
    for s in selected:
        if s not in all_scenarios:
            raise ValueError(f"Unknown scenario '{s}'. Valid: {list(all_scenarios.keys())}")

    # 1. Record missing (or all if --re-record) ground-truth trajectories from real UrT 4.3.4
    if not args.diff_only:
        to_record = []
        for idx, name in enumerate(selected):
            out_path = traj_dir / f"{name}.json"
            if args.re_record or not out_path.exists():
                to_record.append((idx, name))

        if to_record:
            print(
                f"Recording {len(to_record)} adversarial 125Hz UrT 4.3.4 scenarios "
                f"(workers={args.workers})..."
            )

            def _worker(item):
                idx, name = item
                _cat, spawn, gt, stam, fn = all_scenarios[name]
                rec = record_single_scenario(
                    name=name,
                    cache_dir=cache_dir,
                    adv_dir=adv_dir,
                    port=args.base_port + idx,
                    spawn=spawn,
                    gametype=gt,
                    g_stamina=stam,
                    actions_fn=fn,
                )
                out_path = traj_dir / f"{name}.json"
                out_path.write_text(json.dumps(rec, indent=2) + "\n")
                return (name, rec["num_frames"], rec["bad_dt_count"])

            with concurrent.futures.ThreadPoolExecutor(max_workers=args.workers) as ex:
                for name, nf, bdt in ex.map(_worker, to_record):
                    warn = f" [WARN bad_dt={bdt}]" if bdt else ""
                    print(f"  recorded {name:28s} ({nf:4d} ticks){warn}")

    # 2. Build isolated sim-runner
    print("\nBuilding isolated urt-sim-runner...")
    sim_runner_bin = build_sim_runner(DEFAULT_TARGET_DIR)

    # 3. Diff every selected scenario tick-by-tick
    results = []
    print(
        f"\n{'Scenario':28s} {'Ticks':>5s} {'Status':>6s} {'MaxPos':>9s} {'MaxVel':>9s} "
        f"{'MaxStam':>8s} {'MaxVH':>7s} {'GndMis':>6s} {'1stDiv':>7s}"
    )
    print("-" * 96)
    for name in selected:
        tpath = traj_dir / f"{name}.json"
        if not tpath.exists():
            print(f"{name:28s} MISSING")
            continue
        res = diff_scenario(
            tpath,
            arena_json_path,
            sim_runner_bin,
            pos_tol=args.pos_tol,
            vel_tol=args.vel_tol,
            stam_tol=args.stam_tol,
            vh_tol=args.vh_tol,
        )
        results.append(res)
        status = "PASS" if res["passed"] else "FAIL"
        fdt = str(res["first_divergence_tick"]) if res["first_divergence_tick"] is not None else "-"
        print(
            f"{res['scenario']:28s} {res['ticks']:5d} {status:>6s} "
            f"{res['max_pos_err_qu']:8.2f}q {res['max_vel_err_ups']:8.2f}u "
            f"{res['max_stamina_err']:8.2f} {res['max_viewheight_err']:7.2f} "
            f"{res['gnd_mismatches']:6d} {fdt:>7s}"
        )

    passed_n = sum(1 for r in results if r["passed"])
    failed_n = len(results) - passed_n
    print("-" * 96)
    print(f"TOTAL: {passed_n}/{len(results)} PASS, {failed_n}/{len(results)} FAIL")

    print("\n=== DETAILED FIRST-DIVERGENCE TRANSITIONS ===")
    for res in results:
        fd = res["first_divergence"]
        if not fd:
            continue
        print(
            f"\n>>> {res['scenario']} — FIRST DIVERGENCE @ tick {fd['tick']} "
            f"({', '.join(fd['reasons'])})"
        )
        for wf in fd["window"]:
            marker = " <<<" if wf["tick"] == fd["tick"] else ""
            u = wf["urt"]
            s = wf["sim"]
            inp = wf["input"]
            print(
                f"  t={wf['tick']:4d} cmd(f={inp['forwardmove']:4d} r={inp['rightmove']:4d} "
                f"u={inp['upmove']:4d} b={inp['buttons']:3d} yaw={inp['yaw_deg']:6.2f} p={inp['pitch_deg']:5.1f}){marker}\n"
                f"    UrT: pos={u['pos']} vel={u['vel']} stam={u['stamina']:6.2f}(raw={u['stamina_raw']:5d}) "
                f"hp={u['health']:3d} vh={u['viewheight']:2d} gnd={str(u['on_ground']):5s} "
                f"spd={u['speed']:3d} pmf={u['pm_flags']:4d} pmt={u['pm_time']:3d}\n"
                f"    SIM: pos={s['pos']} vel={s['vel']} stam={s['stamina']:6.2f} "
                f"vh={s['viewheight']:4.1f} gnd={str(s['on_ground']):5s} mode={s['mode']} wj={s['wj_used']}"
            )

    report_path = adv_dir / "diff_report.json"
    report_path.write_text(json.dumps(results, indent=2) + "\n")
    print(f"\nWrote full adversarial diff report to {report_path}")
    sys.exit(0 if failed_n == 0 else 1)


if __name__ == "__main__":
    main()
