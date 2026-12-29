# UrT HD

A browser-first, high-framerate competitive tactical movement FPS built to faithfully replicate **Urban Terror’s** legendary id Tech 3 movement physics while massively upgrading visuals, texture modularity, and modern web networking.

## Architecture Highlights

- **Exact 125Hz UrT Physics (`crates/sim-core` + `crates/sim-wasm`)**
  - Clean-room Rust implementation compiled both to **WebAssembly** (browser client prediction) and **native Linux** (authoritative dedicated server).
  - **Swept-AABB Convex Brush Tracer (`box_trace`)** over a BVH — never generic rigidbody physics for players.
  - Locked **125Hz (`8ms`)** fixed-timestep simulation for hardware-independent strafe-jumping, circle-jumping, 3-chain wall-jumping, powersliding, ledge-grabbing/mantling, 18-unit step-ups, and stamina coupling.
- **Modular PBR Texture & Material System (`packages/material-system`)**
  - Maps reference **Semantic Material IDs** (e.g., `concrete/urban_wall`, `metal/walljump_panel`) completely decoupled from visual assets.
  - **Three.js `WebGPURenderer` + TSL (Three Shading Language)** with automatic WebGL2 fallback, world-space/triplanar UVs, anti-tiling macro/micro detail blending, dynamic surface modifiers (wetness, grime), and **runtime Texture Pack hot-swapping** + KTX2/Basis Universal support.
- **Authoritative Server & Protocol (`crates/net-protocol` + `crates/game-server`)**
  - Shared binary protocol types and fixed 125Hz authoritative simulation loop ready for WebTransport (HTTP/3 QUIC datagrams).

## Repository Layout

```text
├── crates/
│   ├── sim-core/           # Pure Rust: UrT PMove, Swept-AABB BVH, calibration arena
│   ├── sim-wasm/           # wasm-bindgen bridge for browser execution
│   ├── net-protocol/       # Shared binary input/snapshot wire structs
│   └── game-server/        # Authoritative 125Hz dedicated server scaffold
├── packages/
│   ├── material-system/    # Modular PBR registry, TSL node factory, hot-swappable packs
│   ├── renderer/           # Three.js WebGPU/TSL renderer, coordinate bridge, FPS camera rig
│   └── web-client/         # Vite + SolidJS client, pointer-lock input, telemetry HUD & tuner
└── docs/
    └── ARCHITECTURE.md     # Full technical design & physics reference
```

## Quick Start

### Prerequisites
- Rust stable (`rustc` / `cargo`) + `wasm32-unknown-unknown` target
- `wasm-pack`
- Node.js 22+ & `pnpm`

### Build & Run Locally

```bash
# 1. Install JS workspace dependencies
pnpm install

# 2. Run Rust physics & protocol unit tests
pnpm run test:rust

# 3. Compile Rust simulation core to WebAssembly
pnpm run build:wasm

# 4. Build workspace packages & start the browser sandbox
pnpm --filter @urt-hd/material-system build
pnpm --filter @urt-hd/renderer build
pnpm run dev
```

Open the local URL printed by Vite, click the viewport to lock the pointer, and test:
- **WASD** — Move (strafe-jump & circle-jump using smooth mouse sweeps)
- **Space / Mouse Wheel** — Jump & **Wall-Jump** (up to 3× chained off vertical surfaces)
- **Shift** — Sprint (drains stamina; toggle **Jump Mode** for infinite stamina)
- **Ctrl / C** — Crouch & **Powerslide** (hold crouch at speed or on landing)
- **Alt** — Walk (quiet + fast stamina regeneration)
- **F1 / Tab** — Toggle live **Texture Pack Hot-Swapper & Physics Tuner Drawer**
- **R** — Instant respawn at arena start
