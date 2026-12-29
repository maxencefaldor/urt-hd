# UrT HD — Technical Architecture

## 1. Coordinate System & Scale

`sim-core` operates strictly in **Quake III / Urban Terror coordinates** (right-handed, **Z-up**, Quake Units):
- `+X`: Forward (at `yaw = 0`)
- `+Y`: Left (`yaw` increases counter-clockwise around `+Z`)
- `+Z`: Up
- Scale: `32 QU = 1.0 meter` (standing player height = `56 QU` = `1.75 m`, step height = `18 QU`).

The renderer (`packages/renderer/src/coords.ts`) converts simulation space to Three.js right-handed **Y-up meters** using an exact orientation-preserving transform ($\det = +1$, zero mirrored faces):
- `(x_sim, y_sim, z_sim) -> (x_sim / 32, z_sim / 32, -y_sim / 32)`.

## 2. Exact 125Hz Urban Terror Movement (`crates/sim-core`)

### Deterministic Collision (`collision.rs`)
- World geometry is represented as **convex brushes** (sets of outward-facing half-space planes) organized in an **AABB BVH**.
- `box_trace(start, end, mins, maxs)` implements Quake III `CM_BoxTrace` semantics using per-sign corner plane offsets (`DIST_EPSILON = 0.03125`) to support asymmetric player hulls (`mins = [-15, -15, -24]`, standing `maxs = [15, 15, 32]`, crouching `maxs = [15, 15, 16]`).

### Movement Pipeline (`pmove.rs`)
Each fixed `8 ms` (`125 Hz`) tick executes:
1. **Stance & Crouch / Powerslide State Evaluation:** Checks ceiling clearance on uncrouch; initiates powerslide when crouching above threshold velocity on ground (or upon landing while holding crouch).
2. **Stamina Update:** Manages UrT's `0..300` stamina pool (sprint drain, jump/wall-jump cost, exhaustion slowdown, regeneration while standing/walking, plus authentic UrT powerslide continuation at 0 stamina).
3. **Ground Check (`ground_trace`):** Classifies walkable floors (`normal.z >= 0.7`), steep ramps, and airborne state; resets the 3-wall-jump chain on landing.
4. **Ledge-Grab / Mantle Probe:** Detects waist-blocked, chest-clear ledges while airborne and smoothly vaults the player onto the surface.
5. **Wall-Jump Solver:** On fresh airborne jump input, probes horizontally around the hull for steep wall normals (`|normal.z| < 0.25`, not `SURF_NOWALLJUMP`). Enforces the 3-jump chain limit and computes an authentic normal + look-influenced exit boost.
6. **Friction & Acceleration:**
   - Ground friction (`PM_Friction`, reduced during powerslide or on `SURF_SLICK`).
   - Exact Quake dot-product projection clamping (`PM_Accelerate`) enabling authentic circle-jumping and strafe-jumping speed gain past base caps.
7. **Swept Step-Slide Integration (`PM_StepSlideMove`):** Clips velocity across up to 5 planes per tick and attempts an `18 QU` stair step-up when grounded, selecting whichever path covers greater horizontal distance.

## 3. Modular PBR Texture & Material Pipeline (`packages/material-system`)

Maps never hardcode textures. Every brush surface references a **Semantic Material ID** (e.g., `concrete/urban_wall`, `metal/walljump_panel`, `asphalt/slide_lane`).

- **Physics Metadata** (surface flags, footstep audio class, penetration multiplier) is owned by the semantic material contract and never changes when a player swaps visual packs.
- **Texture Pack Manifests** bind each semantic ID to PBR channels (`albedo`, `normal`, packed `ORM` = AO/Roughness/Metallic, optional `emissive`) via either **KTX2/Basis Universal** external URLs or procedural high-res PBR generators.
- **TSL Node Material Factory** builds WebGPU/WebGL2-compatible node materials supporting:
  - World-space UV scaling (zero brush stretching),
  - Anti-tiling macro variation noise,
  - Live uniform modifiers (wetness/roughness attenuation, grime weathering, detail contrast),
  - Instant zero-reload Texture Pack hot-swapping across the live scene.

## 4. Network & Dedicated Server Roadmap (`crates/net-protocol`, `crates/game-server`)

1. **Milestone 1 (Current):** Playable browser 125Hz UrT physics sandbox, Calibration Arena, automated physics benchmark tests, modular WebGPU/TSL PBR texture system with 3 hot-swappable packs.
2. **Milestone 2:** Live WebTransport (`wtransport` HTTP/3 QUIC datagrams) client-server sync with client-side prediction, server reconciliation, and entity interpolation.
3. **Milestone 3:** Hitscan + projectile ballistics, locational hitboxes (head/vest/limbs), server-side antilag hitbox rewind buffer, bleeding + bandaging, and core weapons.
4. **Milestone 4:** TrenchBroom `.map` compiler (`.col` + `.glb`), Jump Mode timers/checkpoints, Bomb/CTF rules, and Agones/Kubernetes regional server orchestration.
