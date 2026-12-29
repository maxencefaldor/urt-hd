# UrT HD

A browser-first competitive tactical movement FPS recreating **Urban Terror 4.3.4** physics in Rust/WebAssembly with a modern Three.js WebGPU renderer and hot-swappable modular PBR textures.

## Highlights

- **Exact 125Hz UrT 4.3.4 Physics (`crates/sim-core`, `crates/sim-wasm`)** — Clean-room Rust `PMove` and swept-AABB convex brush collision (`box_trace`), differentially verified against real Urban Terror 4.3.4 125Hz traces (strafe-jumping, circle-jumping, 3-chain wall-jumping, powersliding, mantling, stamina fatigue).
- **Native Quake III IBSP v46 Map Loader (`crates/bsp-loader`)** — Loads official `.bsp` / `.pk3` maps with exact brush collision, Bezier patches, baked lightmaps, and teleporter volumes.
- **Modular PBR Renderer (`packages/material-system`, `packages/renderer`)** — Three.js `WebGPURenderer` + TSL (with WebGL2 fallback) decoupling map geometry from runtime-swappable texture packs.
- **Full Arsenal, Audio & Dedicated Server** — All 17 UrT weapons, locational hitboxes, bleeding/bandaging, 3D HRTF Web Audio (`packages/audio-engine`), and an authoritative 125Hz server with 200ms antilag (`crates/game-server`, `crates/net-protocol`).

## Quick Start

Requires Rust (`wasm32-unknown-unknown` + `wasm-pack`), Node.js 22+, and `pnpm`.

```bash
pnpm install
pnpm run build
pnpm run dev
```

Run tests:

```bash
pnpm run test:rust
pnpm run typecheck
```

## Controls (UrT Classic)

- **WASD** — Move · **Space / Wheel** — Jump & Wall-Jump (3× chain)
- **E** — Sprint · **Shift** — Walk · **C / Ctrl** — Crouch & Powerslide
- **LMB / RMB** — Fire / ADS & Scope · **R** — Reload · **Q** — Bandage
- **B** — Armory · **Tab** — Maps, Texture Packs & Settings
