# Urban Terror 4.3.4 Black-Box Differential Parity Oracle

Clean-room black-box differential testing harness comparing real official **Urban Terror 4.3.4** (`q3urt43`, `Jun 18 2018`, `zUrT43_qvm.pk3 / vm/qagame.qvm`) against `urt-hd`'s `crates/sim-core` tick-by-tick at exact **125Hz (`pmove_fixed 1`, `pmove_msec 8`)**.

- **100% clean-room**: never inspects any leaked UrT game source; treats official freeware `vm/qagame.qvm` strictly as a black-box oracle driven over the open-source id Tech 3 Protocol 68 UDP protocol (`FrozenSand/ioq3-for-UrbanTerror-4`).
- **Zero repo bloat**: all downloaded UrT 4.3.4 binaries, `.pk3` archives, `ioq3-urt4` build files, and recorded trajectory JSONs live strictly outside git in `~/.cache/urt-oracle/`.

## Files

- `setup_oracle.py` — Downloads only the minimal official UrT 4.3.4 files (~300 MB via HTTP Range requests from `cdn.urbanterror.info` instead of the full 1.47 GB archive), builds native Apple Silicon `Quake3-UrT-Ded.arm64` from official `FrozenSand/ioq3-for-UrbanTerror-4` (`release-4.3.4`) with an opt-in read-only `URT_ORACLE_TRACE` 125Hz observer in `sv_client.c`, and generates `oracle_arena.bsp`.
- `bsp_gen.py` + `oracle_arena.json` — Clean-room Quake III IBSP v46 test-arena generator emitting identical brush geometry to both UrT 4.3.4 (`oracle_arena.bsp`) and `sim-core` (`oracle_arena.json`): open flat runway (`z=0`), 128-QU wall-jump chimney, 18.435° downhill powerslide ramp, and 16-QU step-up block.
- `q3_proto.py` — Clean-room Python id Tech 3 Protocol 68 UDP client (`getchallenge` → Huffman-compressed `connect` → Netchan XOR + fragment reassembly → `svc_gamestate` → `clc_clientCommand` → `clc_move` / `MSG_WriteDeltaUsercmdKey` → `svc_snapshot` / `MSG_ReadDeltaPlayerstate`). Works against both unmodified stock `Quake3-UrT.x86_64` (20Hz UDP snapshots) and `Quake3-UrT-Ded.arm64` (125Hz per-tick trace + 20Hz UDP snapshots).
- `record_trajectories.py` — Launches UrT 4.3.4 locally (`pmove_fixed 1`, `pmove_msec 8`, `g_gravity 800`, `sv_pure 0`) and records 11 deterministic 125Hz ground-truth trajectories into `~/.cache/urt-oracle/trajectories/`.
- `sim-runner/` — Standalone Cargo package (with isolated `[workspace]` so root `Cargo.toml` is untouched) that replays any recorded UrT trajectory's exact input stream and `oracle_arena.json` brushes through `crates/sim-core::pmove_step`.
- `diff_trajectories.py` — Runs `sim-runner` across recorded UrT 4.3.4 trajectories and reports `max_pos_err_qu`, `max_vel_err_ups`, `max_stamina_err`, `max_viewheight_err`, and exact `first_divergence_tick` with side-by-side state dumps.
- `ground_truth_summary.json` — Verified UrT 4.3.4 ground-truth movement constants measured directly from live `qagame.qvm`.

## Quick Start

```bash
# 1. Install minimal official UrT 4.3.4 oracle into ~/.cache/urt-oracle/
python3 tools/urt-oracle/setup_oracle.py

# 2. Record all 11 ground-truth 125Hz trajectories from real UrT 4.3.4
python3 tools/urt-oracle/record_trajectories.py
# Or record a subset / use stock x86_64 binary over Rosetta 2:
python3 tools/urt-oracle/record_trajectories.py --scenarios sprint_straight jump_apex powerslide_flat wall_jump_3x

# 3. Compare urt-hd sim-core tick-by-tick against recorded UrT 4.3.4 ground truth
python3 tools/urt-oracle/diff_trajectories.py
# Optionally test a candidate PhysicsConfig JSON override:
python3 tools/urt-oracle/diff_trajectories.py --config /path/to/tuned_config.json
```

## Measured UrT 4.3.4 Ground-Truth Physics (125Hz, `g_gravity 800`)

| Parameter | Live UrT 4.3.4 (`qagame.qvm`) | Current `sim-core` | Notes |
|---|---:|---:|---|
| Ground friction (`pm_friction`) | **4.0** | 6.0 | Exact from `220 → 213 → 206 → 199` decel |
| Stop speed (`pm_stopspeed`) | **100.0 QU/s** | 100.0 | Exact transition at `v = 105` |
| Ground acceleration (`pm_accelerate`) | **5.0** | 10.0 | Exact from `0 → 9 → 15 → 21 → 27` (`220 × 5 × 0.008 = 8.8 → 9`) |
| Air acceleration (`pm_airaccelerate`) | **1.0** | 1.0 | 3x strafe-jump reaches **510.55 QU/s** |
| Q3 `SnapVector(velocity)` | **Enabled** | `false` | Rounds velocity to integer QU/s every 8ms tick |
| Always-run speed | **220.0 QU/s** | 210.0 | `ps.speed = 220` |
| Sprint speed (ground 125Hz / air fwd) | **329.0 / 340.0 QU/s** | 280.0 | `dv_accel = 11.016/tick`; `SnapVector` fixes ground cap at `329.0` (`329.488 → 329`) |
| Walk speed (`BUTTON_WALKING`) | **111.0 QU/s** | 110.0 | `~0.505×` run |
| Crouch speed | **99.0 QU/s** | 105.0 | Exact `0.45 × 220 = 99.0` |
| Backpedal speed | **220.0 QU/s (1.0×)** | 176.4 (`0.84×`) | No backpedal speed penalty while running |
| Exhausted speed (`stamina ≤ 0`) | **165.0 QU/s** | 155.0 | Exact `0.75 × 220 = 165.0`; tapers smoothly below 20% stamina (`60.0`) |
| Viewheight (stand / crouch) | **38 / 20 QU (instant)** | 26 / 12 QU (smoothed) | Snaps instantaneously on crouch/stand |
| Jump velocity & 125Hz apex rise | **270.0 QU/s → 48.528 QU** | 270.0 → 45.56 QU | `SnapVector` snaps `-6.4 → -6.0`/tick (`apex_tick = 44`, `land_tick = 89`) |
| Exhausted jump velocity & scale | **202.5 QU/s (0.75×) → 27.15 QU** | 183.6 (`0.68×`) | Also halves horizontal velocity on takeoff |
| Stamina max / jump / WJ / crouch cost | **300 / 36 / 36 / ~30** | 300 / 34 / 42 / 0 | Raw `stats[0]` is `0..30000` (`stamina × 100`) |
| Stamina sprint drain | **68.75 / s** | 42.0 / s | `-55` raw per 8ms tick at full sprint |
| Stamina regen (idle / walk / crouch / run) | **54.5 / 48.1 / 37.4 / 10.6 / s** | 58 / 36 / 36 / 8 / s | Measured at 125Hz after exhaustion |
| Wall-jump (chain / up / push / look / decay) | **3 / 270 / 200 / 0.0 / [1,1,1]** | 3 / 270 / 240 / 0.42 / [1,0.96,0.92] | Requires `vel.z ≤ 0` & facing/pressing into wall; preserves 100% tangential velocity |
| Powerslide trigger & threshold | **Crouch-landing at ≥ 300 QU/s** | Ground crouch ≥ 230 | Does NOT trigger from flat grounded crouch alone |
| Powerslide decel & exit | **Constant -150 QU/s² (-1/tick snapped) to 300 QU/s** | Friction 1.55 to 125 QU/s | Downhill 18.4° ramp landing hits **489 QU/s** via `PM_ClipVelocity` (no extra slope gravity) |
