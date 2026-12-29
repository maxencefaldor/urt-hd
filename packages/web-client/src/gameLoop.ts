import {
  MaterialRegistry,
  type MaterialLayerModifiers,
  type QualityTier,
  type TexturePackManifest,
} from "@urt-hd/material-system";
import {
  RenderEngine,
  type ArenaDefinitionDto,
  type CameraPoseSample,
} from "@urt-hd/renderer";
import { InputController } from "./input.js";
import initWasm, { SimWorld } from "./wasm/sim_wasm.js";

export interface PhysicsConfigDto {
  preset_name: string;
  gravity: number;
  friction: number;
  stop_speed: number;
  ground_accelerate: number;
  air_accelerate: number;
  run_speed: number;
  sprint_speed: number;
  walk_speed: number;
  crouch_speed: number;
  jump_velocity: number;
  wall_jump_max_chain: number;
  wall_jump_up_velocity: number;
  wall_jump_normal_push: number;
  wall_jump_look_influence: number;
  powerslide_min_speed: number;
  powerslide_stop_speed: number;
  powerslide_friction: number;
  infinite_stamina: boolean;
  snap_velocity_q3: boolean;
  ledge_grab_enabled: boolean;
  [key: string]: unknown;
}

export interface HudTelemetry {
  horizontalSpeed: number;
  peakSpeed: number;
  lastJumpDistance: number;
  stamina: number;
  maxStamina: number;
  infiniteStamina: boolean;
  isExhausted: boolean;
  wallJumpsUsed: number;
  wallJumpMax: number;
  mode: number; // 0=Grounded, 1=Airborne, 2=Powersliding, 3=LedgeGrab
  onGround: boolean;
  isCrouched: boolean;
  isSprinting: boolean;
  optimalStrafeDeg: number;
  actualStrafeDeg: number;
  strafeEfficiency: number;
  groundMaterial: string;
  fps: number;
  tickRate: number;
  backendLabel: string;
}

export interface GameSessionCallbacks {
  onHudUpdate: (hud: HudTelemetry) => void;
  onPointerLockChange: (locked: boolean) => void;
  onToggleDrawer: () => void;
  onPackChanged: (pack: TexturePackManifest, modifiers: MaterialLayerModifiers) => void;
  onConfigChanged: (cfg: PhysicsConfigDto) => void;
}

function emptyPose(): CameraPoseSample {
  return {
    x: 0,
    y: 0,
    z: 28,
    viewHeight: 26,
    yaw: 0,
    pitch: 0,
    horizontalSpeed: 0,
    mode: 0,
    justWallJumped: false,
    justLandedSpeed: 0,
    strafeInput: 0,
  };
}

function copyPoseFromSnapshot(
  snap: Float32Array,
  strafeInput: number,
  out: CameraPoseSample,
): void {
  out.x = snap[0] ?? 0;
  out.y = snap[1] ?? 0;
  out.z = snap[2] ?? 0;
  out.yaw = snap[6] ?? 0;
  out.pitch = snap[7] ?? 0;
  out.viewHeight = snap[8] ?? 26;
  out.horizontalSpeed = snap[9] ?? 0;
  out.mode = snap[15] ?? 0;
  out.justWallJumped = (snap[25] ?? 0) > 0.5;
  out.justLandedSpeed = snap[26] ?? 0;
  out.strafeInput = strafeInput;
}

/**
 * Orchestrates the 125Hz deterministic Rust/WASM simulation accumulator,
 * WebGPU/TSL rendering loop with alpha-interpolation, raw pointer-lock input,
 * and live Texture Pack + Physics hot-reloading.
 */
export class GameSession {
  readonly registry: MaterialRegistry;
  readonly engine: RenderEngine;
  readonly input: InputController;

  private sim: SimWorld | null = null;
  private callbacks: GameSessionCallbacks;
  private rafId = 0;
  private running = false;

  private fixedDt = 1 / 125;
  private tickRate = 125;
  private accumulator = 0;
  private lastFrameTime = 0;
  private lastHudPublish = 0;
  private fpsAccumTime = 0;
  private fpsFrames = 0;
  private measuredFps = 60;

  private prevPose = emptyPose();
  private currPose = emptyPose();
  private currentConfig: PhysicsConfigDto | null = null;

  constructor(canvas: HTMLCanvasElement, callbacks: GameSessionCallbacks) {
    this.callbacks = callbacks;
    this.registry = new MaterialRegistry("urban-tactical-pbr", "high");
    this.engine = new RenderEngine({
      canvas,
      registry: this.registry,
      baseFov: 100,
    });
    this.input = new InputController(canvas, {
      onPointerLockChange: callbacks.onPointerLockChange,
      onToggleDrawer: callbacks.onToggleDrawer,
      onRespawn: () => this.respawn(),
      onQuickPackIndex: (idx) => {
        const packs = this.registry.listPacks();
        const target = packs[idx];
        if (target) this.selectTexturePack(target.id);
      },
    });
  }

  async start(): Promise<{
    backend: string;
    packs: TexturePackManifest[];
    activePack: TexturePackManifest;
    modifiers: MaterialLayerModifiers;
    config: PhysicsConfigDto;
  }> {
    const [, backend] = await Promise.all([initWasm(), this.engine.init()]);

    this.sim = new SimWorld();
    this.tickRate = this.sim.tick_rate();
    this.fixedDt = this.sim.tick_dt();

    const arena = JSON.parse(this.sim.arena_json()) as ArenaDefinitionDto;
    this.engine.loadArena(arena);
    this.input.setLookAngles(arena.spawn_yaw, 0);

    const cfg = JSON.parse(this.sim.config_json()) as PhysicsConfigDto;
    this.currentConfig = cfg;

    // Run one initial zero-input tick so spawn settles cleanly on frame 0
    this.sim.step(0, 0, arena.spawn_yaw, 0, 0);
    const snap = this.sim.snapshot_f32();
    copyPoseFromSnapshot(snap, 0, this.prevPose);
    copyPoseFromSnapshot(snap, 0, this.currPose);

    window.addEventListener("resize", this.onResize);
    this.onResize();

    this.running = true;
    this.lastFrameTime = performance.now();
    this.rafId = requestAnimationFrame(this.frame);

    return {
      backend,
      packs: this.registry.listPacks(),
      activePack: this.registry.getActivePack(),
      modifiers: this.registry.getModifiers(),
      config: cfg,
    };
  }

  requestPointerLock(): void {
    this.input.requestPointerLock();
  }

  exitPointerLock(): void {
    this.input.exitPointerLock();
  }

  respawn(): void {
    if (!this.sim) return;
    this.sim.respawn();
    this.input.setLookAngles(0, 0);
    const snap = this.sim.snapshot_f32();
    copyPoseFromSnapshot(snap, 0, this.prevPose);
    copyPoseFromSnapshot(snap, 0, this.currPose);
  }

  resetPeakSpeed(): void {
    this.sim?.reset_peak_speed();
  }

  selectTexturePack(packId: string): void {
    const pack = this.registry.applyPack(packId, true);
    this.callbacks.onPackChanged(pack, this.registry.getModifiers());
  }

  setQualityTier(tier: QualityTier): void {
    this.registry.setQualityTier(tier);
  }

  setMaterialModifiers(partial: Partial<MaterialLayerModifiers>): MaterialLayerModifiers {
    return this.registry.setModifiers(partial);
  }

  applyPhysicsPreset(presetId: "urt_authentic" | "urt_jump_mode" | "quake3_classic"): void {
    if (!this.sim) return;
    const json = this.sim.apply_preset(presetId);
    const cfg = JSON.parse(json) as PhysicsConfigDto;
    this.currentConfig = cfg;
    this.callbacks.onConfigChanged(cfg);
  }

  patchPhysicsConfig(partial: Partial<PhysicsConfigDto>): void {
    if (!this.sim || !this.currentConfig) return;
    const next: PhysicsConfigDto = { ...this.currentConfig, ...partial };
    this.sim.set_config_json(JSON.stringify(next));
    this.currentConfig = next;
    this.callbacks.onConfigChanged(next);
  }

  setFov(fov: number): void {
    this.engine.cameraRig.setBaseFov(fov);
  }

  setSensitivity(sens: number): void {
    this.input.sensitivity = sens;
  }

  dispose(): void {
    this.running = false;
    cancelAnimationFrame(this.rafId);
    window.removeEventListener("resize", this.onResize);
    this.input.dispose();
    this.sim?.free();
    this.sim = null;
    this.engine.dispose();
    this.registry.dispose();
  }

  private onResize = (): void => {
    this.engine.resize(window.innerWidth, window.innerHeight);
  };

  private frame = (now: number): void => {
    if (!this.running || !this.sim) return;
    this.rafId = requestAnimationFrame(this.frame);

    const frameDt = Math.min(0.05, Math.max(0, (now - this.lastFrameTime) / 1000));
    this.lastFrameTime = now;

    // Measure smoothed render FPS
    this.fpsAccumTime += frameDt;
    this.fpsFrames += 1;
    if (this.fpsAccumTime >= 0.4) {
      this.measuredFps = Math.round(this.fpsFrames / this.fpsAccumTime);
      this.fpsAccumTime = 0;
      this.fpsFrames = 0;
    }

    // Fixed 125Hz deterministic simulation stepping
    this.accumulator += frameDt;
    let latestSnap: Float32Array | null = null;
    let latestStrafe = 0;
    let stepped = false;

    while (this.accumulator >= this.fixedDt) {
      // Shift current pose to previous pose before stepping
      Object.assign(this.prevPose, this.currPose);

      const sampled = this.input.sampleTick();
      latestStrafe = sampled.right;
      this.sim.step(
        sampled.forward,
        sampled.right,
        sampled.yaw,
        sampled.pitch,
        sampled.buttons,
      );
      latestSnap = this.sim.snapshot_f32();
      copyPoseFromSnapshot(latestSnap, latestStrafe, this.currPose);

      this.accumulator -= this.fixedDt;
      stepped = true;
    }

    // Keep look rotation ultra-responsive every display frame even between 125Hz ticks
    this.currPose.yaw = this.input.yaw;
    this.currPose.pitch = this.input.pitch;

    const alpha = this.accumulator / this.fixedDt;
    this.engine.cameraRig.update(this.prevPose, this.currPose, alpha, frameDt);
    this.engine.render();

    // Publish HUD telemetry at ~30Hz to keep DOM overhead negligible
    if ((stepped || now - this.lastHudPublish > 60) && now - this.lastHudPublish >= 30) {
      const snap = latestSnap ?? this.sim.snapshot_f32();
      this.lastHudPublish = now;
      this.callbacks.onHudUpdate({
        horizontalSpeed: snap[9] ?? 0,
        peakSpeed: snap[10] ?? 0,
        lastJumpDistance: snap[20] ?? 0,
        stamina: snap[11] ?? 0,
        maxStamina: Math.max(1, snap[12] ?? 300),
        infiniteStamina: this.currentConfig?.infinite_stamina ?? false,
        isExhausted: (snap[19] ?? 0) > 0.5,
        wallJumpsUsed: Math.round(snap[13] ?? 0),
        wallJumpMax: Math.round(snap[14] ?? 3),
        mode: Math.round(snap[15] ?? 0),
        onGround: (snap[16] ?? 0) > 0.5,
        isCrouched: (snap[17] ?? 0) > 0.5,
        isSprinting: (snap[18] ?? 0) > 0.5,
        optimalStrafeDeg: snap[21] ?? 0,
        actualStrafeDeg: snap[22] ?? 0,
        strafeEfficiency: snap[23] ?? 0,
        groundMaterial: this.sim.ground_material_id() || "air",
        fps: this.measuredFps,
        tickRate: this.tickRate,
        backendLabel: this.engine.getBackendLabel(),
      });
    }
  };
}
