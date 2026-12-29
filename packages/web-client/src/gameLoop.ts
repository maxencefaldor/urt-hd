import * as THREE from "three";
import {
  TacticalAudioEngine,
  resolveFootstepSurface,
  simPositionToAudioVec3,
  type WallJumpChainIndex,
  type WeaponAudioArchetype,
} from "@urt-hd/audio-engine";
import {
  MaterialRegistry,
  getSurfacePhysicsMeta,
  type MaterialLayerModifiers,
  type QualityTier,
  type TexturePackManifest,
} from "@urt-hd/material-system";
import {
  RenderEngine,
  normalizeWeaponId,
  simToRenderPos,
  type ArenaDefinitionDto,
  type CameraPoseSample,
  type CharacterSnapshot,
  type ImpactSurfaceKind,
  type LoadedBspMapDto,
  type ProjectileSnapshot,
  type SmokeCloudSnapshot,
  type WeaponId,
} from "@urt-hd/renderer";
import { BUTTONS, InputController, type ControlScheme } from "./input.js";
import initWasm, { SimWorld } from "./wasm/sim_wasm.js";

export interface MapCatalogEntry {
  id: string;
  name: string;
  tagline: string;
  url: string | null;
  defaultPackId: string;
}

export const MAP_CATALOG: readonly MapCatalogEntry[] = [
  {
    id: "ut_citadel",
    name: "Citadel of Saint-Aurelian",
    tagline: "Enterable Castle FPS + 3 Hidden Easter Eggs",
    url: "/maps/ut_citadel.json",
    defaultPackId: "citadel-royal-pbr",
  },
  {
    id: "ut_calibration_yard",
    name: "Calibration Yard",
    tagline: "125Hz Movement Course + 6 Live Bots",
    url: null,
    defaultPackId: "urban-tactical-pbr",
  },
  {
    id: "ut_turnpike_mini",
    name: "Turnpike Mini",
    tagline: "TrenchBroom Urban Courtyard & Bombsite",
    url: "/maps/ut_turnpike_mini.json",
    defaultPackId: "desert-abbey-pbr",
  },
];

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
  auto_hop_on_hold: boolean;
  snap_velocity_q3: boolean;
  ledge_grab_enabled: boolean;
  [key: string]: unknown;
}

export type WeaponCategoryDto = "Primary" | "Secondary" | "Sidearm" | "Melee" | "Launcher";
export type FireModeLabel = "Auto" | "Burst" | "Semi";

export interface WeaponCatalogEntryDto {
  str_id: string;
  default_slot: number;
  id: string;
  name: string;
  category: WeaponCategoryDto;
  damage_head: number;
  damage_torso: number;
  damage_arms: number;
  damage_legs: number;
  fire_interval_ticks: number;
  mag_size: number;
  reserve_mags: number;
  reload_ticks: number;
  pellets: number;
  penetration_power: number;
  recoil_pitch: number;
  recoil_yaw: number;
  base_spread: number;
  move_spread: number;
  jump_spread: number;
  scope_levels: number[];
  supported_fire_modes: FireModeLabel[];
  silencer_compatible: boolean;
  laser_compatible: boolean;
  weight_speed_mult: number;
  is_projectile: boolean;
  max_range: number;
  bleed_power: number;
}

export interface GearCatalogEntryDto {
  id: string;
  enum_id: string;
  name: string;
  description: string;
}

export interface WeaponsCatalogDto {
  weapons: WeaponCatalogEntryDto[];
  gear: GearCatalogEntryDto[];
}

export interface LoadoutSlotDto {
  slot: number;
  weapon_id: string;
  name: string;
  mag: number;
  mag_size: number;
  reserve: number;
  fire_mode: string;
}

export interface LoadoutStateDto {
  primary: string;
  secondary: string | null;
  sidearm: string;
  grenade: "he" | "smoke";
  gear: string[];
  active_slot: number;
  slots: LoadoutSlotDto[];
  he_grenades: number;
  smoke_grenades: number;
  silencer_active: boolean;
  laser_active: boolean;
  tac_goggles_active: boolean;
}

export interface KillFeedEntryDto {
  tick: number;
  attacker: string;
  victim: string;
  weapon: string;
  headshot: boolean;
  wallbang: boolean;
}

interface SimVec3Dto {
  x: number;
  y: number;
  z: number;
}

interface BotEntityDto {
  id: number;
  name: string;
  pos: SimVec3Dto;
  vel: SimVec3Dto;
  yaw: number;
  is_crouched: boolean;
  health: number;
  max_health: number;
  alive: boolean;
  last_hit_zone: "Head" | "Torso" | "Arms" | "Legs" | null;
  last_hit_ticks_ago: number;
}

interface ProjectileDto {
  id: number;
  kind: string;
  owner_id: number;
  pos: SimVec3Dto;
  vel: SimVec3Dto;
  fuse_ticks: number;
  age_ticks: number;
  bounces: number;
  active: boolean;
}

interface SmokeCloudDto {
  id: number;
  pos: SimVec3Dto;
  radius: number;
  max_radius: number;
  age_ticks: number;
  max_ticks: number;
}

interface TracerSegmentDto {
  id: number;
  start: SimVec3Dto;
  end: SimVec3Dto;
  age_ticks: number;
  max_ticks: number;
  silenced: boolean;
  hit_target: boolean;
}

interface ImpactDecalDto {
  id: number;
  pos: SimVec3Dto;
  normal: SimVec3Dto;
  material_id: string;
  age_ticks: number;
  max_ticks: number;
  is_blood: boolean;
}

interface CombatStateDto {
  bots: BotEntityDto[];
  projectiles: ProjectileDto[];
  smoke_clouds: SmokeCloudDto[];
  tracers: TracerSegmentDto[];
  decals: ImpactDecalDto[];
  kill_feed: KillFeedEntryDto[];
}

type SimEventDto =
  | { type: "Jump" }
  | { type: "WallJump"; chain: number }
  | { type: "Land"; speed: number; material: string }
  | { type: "Footstep"; material: string; sprint: boolean }
  | { type: "PowerslideStart" }
  | { type: "LedgeGrab" }
  | { type: "WeaponFire"; weapon_id: string; silenced: boolean }
  | { type: "Reload" }
  | { type: "HitMarker"; headshot: boolean; kill: boolean }
  | { type: "Explosion"; pos: SimVec3Dto }
  | { type: "SmokeDeploy"; pos: SimVec3Dto }
  | { type: "BandageComplete" }
  | { type: "BleedTick" };

export interface HudTelemetry {
  // World & Sandbox
  activeMapId: string;
  activeMapName: string;
  godMode: boolean;
  noclip: boolean;
  posX: number;
  posY: number;
  posZ: number;

  // Movement & Strafe
  horizontalSpeed: number;
  takeoffSpeed: number;
  peakSpeed: number;
  lastJumpDistance: number;
  stamina: number;
  maxStamina: number;
  infiniteStamina: boolean;
  isExhausted: boolean;
  wallJumpsUsed: number;
  wallJumpMax: number;
  mode: number; // 0=Grounded, 1=Airborne, 2=Powersliding, 3=LedgeGrab, 4=Ladder
  onGround: boolean;
  isCrouched: boolean;
  isSprinting: boolean;
  optimalStrafeDeg: number;
  actualStrafeDeg: number;
  strafeEfficiency: number;
  groundMaterial: string;
  jumpTimerSecs: number;
  hasCheckpoint: boolean;

  // Health & Medical
  health: number;
  bleedStacks: number;
  limpTicks: number;
  isBandaging: boolean;
  bandageProgress: number;

  // Weapon & Combat
  activeSlot: number;
  activeWeaponId: string;
  activeWeaponName: string;
  activeFireMode: string;
  magAmmo: number;
  magSize: number;
  reserveAmmo: number;
  isReloading: boolean;
  reloadProgress: number;
  adsStage: number;
  zoomFactor: number;
  currentSpread: number;
  heGrenades: number;
  smokeGrenades: number;
  tacGogglesActive: boolean;
  silencerActive: boolean;
  laserActive: boolean;
  hitMarkerTicks: number;
  hitMarkerHeadshot: boolean;
  hitMarkerKill: boolean;
  playerKills: number;
  slots: LoadoutSlotDto[];
  killFeed: KillFeedEntryDto[];

  // System
  fps: number;
  tickRate: number;
  backendLabel: string;
  audioMuted: boolean;
}

export interface GameSessionCallbacks {
  onHudUpdate: (hud: HudTelemetry) => void;
  onPointerLockChange: (locked: boolean) => void;
  onToggleDrawer: () => void;
  onToggleArmory: () => void;
  onEscapeModal?: () => void;
  onPackChanged: (pack: TexturePackManifest, modifiers: MaterialLayerModifiers) => void;
  onModifiersChanged?: (modifiers: MaterialLayerModifiers) => void;
  onConfigChanged: (cfg: PhysicsConfigDto) => void;
  onLoadoutChanged?: (loadout: LoadoutStateDto) => void;
  onControlSchemeChanged?: (scheme: ControlScheme) => void;
  onAudioMuteChanged?: (muted: boolean) => void;
  onMapChanged?: (mapId: string, mapName: string) => void;
  onSandboxFlagsChanged?: (godMode: boolean, noclip: boolean) => void;
}

const BOT_WEAPON_SILHOUETTES: readonly WeaponId[] = [
  "lr300",
  "ak103",
  "spas12",
  "sr8",
  "g36",
  "mp5k",
];

function weaponToAudioArchetype(id: WeaponId): WeaponAudioArchetype {
  switch (id) {
    case "ak103":
      return "rifle_heavy";
    case "mp5k":
    case "ump45":
    case "p90":
    case "mac11":
      return "smg";
    case "sr8":
    case "psg1":
      return "sniper";
    case "spas12":
      return "shotgun";
    case "negev":
      return "lmg";
    case "deagle":
      return "deagle";
    case "beretta":
    case "glock18":
      return "pistol";
    case "hk69":
      return "launcher";
    case "knife":
      return "knife";
    default:
      return "rifle";
  }
}

function weaponRecoilVisualScale(id: WeaponId): number {
  switch (id) {
    case "sr8":
    case "spas12":
    case "hk69":
      return 1.65;
    case "psg1":
    case "deagle":
      return 1.4;
    case "ak103":
    case "negev":
      return 1.15;
    case "mp5k":
    case "p90":
    case "mac11":
    case "beretta":
    case "glock18":
      return 0.78;
    default:
      return 1.0;
  }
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
 * live multi-map loading (Citadel of Saint-Aurelian hero castle map, Calibration Yard,
 * Turnpike Mini & custom BSP JSON), WebGPU/TSL rendering with 5 PBR texture packs,
 * 3D weapon viewmodels, articulated bots, pooled combat VFX, 3D HRTF spatial audio,
 * God Mode, Free-Fly Noclip, and authentic UrT Classic controls.
 */
export class GameSession {
  readonly registry: MaterialRegistry;
  readonly engine: RenderEngine;
  readonly input: InputController;
  readonly audio: TacticalAudioEngine;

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
  private weaponsCatalog: WeaponsCatalogDto | null = null;
  private currentLoadout: LoadoutStateDto | null = null;
  private weaponMetaById = new Map<string, WeaponCatalogEntryDto>();

  // Multi-map & Sandbox state
  private calibrationArenaJson = "";
  private activeMapId = "ut_citadel";
  private activeMapName = "Citadel of Saint-Aurelian";
  private godMode = false;
  private noclip = false;
  private flyX = 0;
  private flyY = 0;
  private flyZ = 28;
  private flySpeed = 0;

  // Smooth zoom & combat VFX tracking
  private currentZoom = 1.0;
  private lastSeenTracerId = 0;
  private lastSeenDecalId = 0;
  private lastSimTacActive = false;
  private lastBotHitTicks = new Map<number, number>();
  private latestKillFeed: KillFeedEntryDto[] = [];

  // Scratch vectors (zero hot-path allocations)
  private readonly tmpMuzzle = new THREE.Vector3();
  private readonly tmpEnd = new THREE.Vector3();

  constructor(canvas: HTMLCanvasElement, callbacks: GameSessionCallbacks) {
    this.callbacks = callbacks;
    this.registry = new MaterialRegistry("citadel-royal-pbr", "high");
    this.engine = new RenderEngine({
      canvas,
      registry: this.registry,
      baseFov: 100,
    });
    this.audio = new TacticalAudioEngine({
      autoUnlock: true,
      enableUrbanReverb: true,
    });
    this.input = new InputController(canvas, {
      onPointerLockChange: callbacks.onPointerLockChange,
      onToggleDrawer: callbacks.onToggleDrawer,
      onToggleArmory: callbacks.onToggleArmory,
      onEscapeModal: callbacks.onEscapeModal,
      onRespawn: () => this.respawn(),
      onCyclePack: () => this.cycleTexturePack(),
      onSelectSlot: (slot) => this.selectWeaponSlot(slot),
      onReload: () => this.startReload(),
      onBandage: () => this.startBandage(),
      onToggleFireMode: () => this.toggleFireMode(),
      onThrowGrenade: () => this.throwGrenade(),
      onToggleTacGoggles: () => this.toggleTacGoggles(),
      onToggleNoclip: () => this.toggleNoclip(),
      onToggleGodMode: () => this.toggleGodMode(),
      onSaveCheckpoint: () => this.saveCheckpoint(),
      onLoadCheckpoint: () => this.loadCheckpoint(),
      onUserGesture: () => {
        void this.audio.unlock();
      },
    });
  }

  async start(): Promise<{
    backend: string;
    packs: TexturePackManifest[];
    activePack: TexturePackManifest;
    modifiers: MaterialLayerModifiers;
    config: PhysicsConfigDto;
    catalog: WeaponsCatalogDto;
    loadout: LoadoutStateDto;
    activeMapId: string;
    activeMapName: string;
  }> {
    const [, backend] = await Promise.all([initWasm(), this.engine.init()]);

    this.sim = new SimWorld();
    this.tickRate = this.sim.tick_rate();
    this.fixedDt = this.sim.tick_dt();
    this.calibrationArenaJson = this.sim.arena_json();

    const cfg = JSON.parse(this.sim.config_json()) as PhysicsConfigDto;
    this.currentConfig = cfg;
    // Start in Jump/Sandbox infinite stamina mode by default (user can tap ∞ STAM off anytime)
    this.patchPhysicsConfig({ infinite_stamina: true });

    const catalog = JSON.parse(this.sim.weapons_catalog_json()) as WeaponsCatalogDto;
    this.weaponsCatalog = catalog;
    this.weaponMetaById.clear();
    for (const w of catalog.weapons) {
      this.weaponMetaById.set(w.str_id, w);
    }

    const loadout = JSON.parse(this.sim.loadout_json()) as LoadoutStateDto;
    this.currentLoadout = loadout;
    this.engine.viewmodel.setWeapon(this.sim.active_weapon_id());

    // Boot directly into Citadel of Saint-Aurelian (fallback cleanly to Calibration Yard if offline)
    try {
      await this.loadMap("ut_citadel");
    } catch {
      await this.loadMap("ut_calibration_yard");
    }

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
      config: this.currentConfig,
      catalog,
      loadout: this.getLoadout() ?? loadout,
      activeMapId: this.activeMapId,
      activeMapName: this.activeMapName,
    };
  }

  // ───────────────────────────────────────────────────────────────────────────
  // Live Map Switcher & Custom BSP / Arena Loader
  // ───────────────────────────────────────────────────────────────────────────

  getActiveMap(): { id: string; name: string } {
    return { id: this.activeMapId, name: this.activeMapName };
  }

  async loadMap(mapId: string): Promise<void> {
    if (!this.sim) return;
    const entry = MAP_CATALOG.find((m) => m.id === mapId);
    if (!entry) {
      throw new Error(`Unknown map id: ${mapId}`);
    }

    let rawJson: string;
    if (entry.url) {
      const res = await fetch(entry.url);
      if (!res.ok) {
        throw new Error(`Failed to fetch map ${entry.url} (${res.status})`);
      }
      rawJson = await res.text();
    } else {
      rawJson = this.calibrationArenaJson;
    }

    const arena = JSON.parse(rawJson) as ArenaDefinitionDto;
    this.selectTexturePack(entry.defaultPackId);

    this.sim.load_arena_json(rawJson);
    this.engine.loadArena(arena);
    this.engine.vfx.clearAll();
    this.resetTrackingAfterMapChange(arena.spawn_pos.x, arena.spawn_pos.y, arena.spawn_pos.z, arena.spawn_yaw);

    this.activeMapId = entry.id;
    this.activeMapName = entry.name;
    this.callbacks.onMapChanged?.(entry.id, entry.name);
    this.publishLoadoutChange();
  }

  /**
   * Loads an exported `crates/bsp-loader` JSON map (e.g. `ut42_bstjumps_u2.json`) or any
   * standalone `ArenaDefinition` JSON directly into the renderer and 125Hz simulation!
   */
  loadCustomBspJson(rawJson: string): void {
    if (!this.sim) return;
    const parsed = JSON.parse(rawJson) as Partial<LoadedBspMapDto & ArenaDefinitionDto>;

    if (Array.isArray(parsed.render_meshes)) {
      const bsp = parsed as LoadedBspMapDto;
      const arenaBridge = {
        name: bsp.map_name || "custom_bsp",
        spawn_pos: bsp.spawn_pos ?? { x: 0, y: 0, z: 28 },
        spawn_yaw: bsp.spawn_yaw ?? 0,
        brushes: Array.isArray(bsp.collision_brushes) ? bsp.collision_brushes : [],
      };
      this.sim.load_arena_json(JSON.stringify(arenaBridge));
      this.engine.loadBspMap(bsp);
      this.engine.vfx.clearAll();
      this.resetTrackingAfterMapChange(
        arenaBridge.spawn_pos.x,
        arenaBridge.spawn_pos.y,
        arenaBridge.spawn_pos.z,
        arenaBridge.spawn_yaw,
      );
      this.activeMapId = "custom_bsp";
      this.activeMapName = bsp.map_name || "Custom BSP Map";
      this.callbacks.onMapChanged?.(this.activeMapId, this.activeMapName);
      this.publishLoadoutChange();
      return;
    }

    if (Array.isArray(parsed.brushes)) {
      const arena = parsed as ArenaDefinitionDto;
      this.sim.load_arena_json(rawJson);
      this.engine.loadArena(arena);
      this.engine.vfx.clearAll();
      const sp = arena.spawn_pos ?? { x: 0, y: 0, z: 28 };
      this.resetTrackingAfterMapChange(sp.x, sp.y, sp.z, arena.spawn_yaw ?? 0);
      this.activeMapId = arena.name || "custom_arena";
      this.activeMapName = arena.name || "Custom Arena Map";
      this.callbacks.onMapChanged?.(this.activeMapId, this.activeMapName);
      this.publishLoadoutChange();
      return;
    }

    throw new Error("Unrecognized JSON format: expected `render_meshes` (BSP) or `brushes` (Arena).");
  }

  private resetTrackingAfterMapChange(
    spawnX: number,
    spawnY: number,
    spawnZ: number,
    spawnYaw: number,
  ): void {
    if (!this.sim) return;
    this.lastSeenTracerId = 0;
    this.lastSeenDecalId = 0;
    this.lastBotHitTicks.clear();
    this.latestKillFeed = [];
    this.accumulator = 0;

    if (this.noclip) {
      this.noclip = false;
      this.callbacks.onSandboxFlagsChanged?.(this.godMode, this.noclip);
    }

    this.input.setLookAngles(spawnYaw, 0);
    this.sim.step(0, 0, spawnYaw, 0, 0);
    this.sim.take_events_json();
    const snap = this.sim.snapshot_f32();
    copyPoseFromSnapshot(snap, 0, this.prevPose);
    copyPoseFromSnapshot(snap, 0, this.currPose);

    this.flyX = snap[0] ?? spawnX;
    this.flyY = snap[1] ?? spawnY;
    this.flyZ = snap[2] ?? spawnZ;
    this.flySpeed = 0;

    this.currentZoom = 1.0;
    this.engine.cameraRig.camera.zoom = 1.0;
    this.engine.cameraRig.camera.updateProjectionMatrix();
    this.input.setZoomFactor(1.0);

    this.syncCombatState(snap, 1 / 60, false);
  }

  // ───────────────────────────────────────────────────────────────────────────
  // Sandbox God Mode & Free-Fly Noclip
  // ───────────────────────────────────────────────────────────────────────────

  isGodMode(): boolean {
    return this.godMode;
  }

  setGodMode(enabled: boolean): void {
    this.godMode = enabled;
    if (enabled) {
      this.patchPhysicsConfig({ infinite_stamina: true });
      this.ensureGodModeSupplies();
    }
    this.audio.playWeaponSwitch();
    this.callbacks.onSandboxFlagsChanged?.(this.godMode, this.noclip);
  }

  toggleGodMode(): boolean {
    this.setGodMode(!this.godMode);
    return this.godMode;
  }

  isNoclip(): boolean {
    return this.noclip;
  }

  setNoclip(enabled: boolean): void {
    if (this.noclip === enabled) return;
    this.noclip = enabled;
    this.accumulator = 0;

    if (enabled) {
      this.flyX = this.currPose.x;
      this.flyY = this.currPose.y;
      this.flyZ = this.currPose.z;
      this.flySpeed = 0;
    } else if (this.sim) {
      const snap = this.sim.snapshot_f32();
      copyPoseFromSnapshot(snap, 0, this.prevPose);
      copyPoseFromSnapshot(snap, 0, this.currPose);
    }

    this.audio.playWeaponSwitch();
    this.callbacks.onSandboxFlagsChanged?.(this.godMode, this.noclip);
  }

  toggleNoclip(): boolean {
    this.setNoclip(!this.noclip);
    return this.noclip;
  }

  private ensureGodModeSupplies(): void {
    if (!this.sim || !this.godMode) return;
    const snap = this.sim.snapshot_f32();
    const magAmmo = Math.round(snap[33] ?? 0);
    const reserveAmmo = Math.round(snap[34] ?? 0);
    const isReloading = (snap[35] ?? 0) > 0.5;
    const heGrenades = Math.round(snap[44] ?? 0);
    const smokeGrenades = Math.round(snap[45] ?? 0);
    const activeWeaponId = this.sim.active_weapon_id();
    const meta = this.weaponMetaById.get(activeWeaponId);
    const magSize = meta?.mag_size ?? 30;

    let refreshed = false;
    if ((magAmmo === 0 && !isReloading) || (activeWeaponId !== "knife" && reserveAmmo < magSize)) {
      this.sim.equip_weapon(activeWeaponId);
      refreshed = true;
    }
    if (heGrenades === 0 || smokeGrenades === 0) {
      const isSmoke = this.currentLoadout?.grenade === "smoke";
      this.sim.set_grenade_type(isSmoke);
      refreshed = true;
    }
    if (refreshed) {
      this.publishLoadoutChange();
    }
  }

  unlockAudio(): void {
    void this.audio.unlock();
  }

  requestPointerLock(): void {
    void this.audio.unlock();
    this.input.requestPointerLock();
  }

  exitPointerLock(): void {
    this.input.exitPointerLock();
  }

  setUiModalOpen(open: boolean): void {
    this.input.setUiModalOpen(open);
  }

  // ───────────────────────────────────────────────────────────────────────────
  // Armory, Weapons & Combat Controls
  // ───────────────────────────────────────────────────────────────────────────

  getWeaponsCatalog(): WeaponsCatalogDto | null {
    return this.weaponsCatalog;
  }

  getLoadout(): LoadoutStateDto | null {
    if (!this.sim) return this.currentLoadout;
    this.currentLoadout = JSON.parse(this.sim.loadout_json()) as LoadoutStateDto;
    return this.currentLoadout;
  }

  selectWeaponSlot(slot: number): boolean {
    if (!this.sim) return false;
    const prevWeapon = this.sim.active_weapon_id();
    const ok = this.sim.select_weapon_slot(slot);
    if (ok) {
      const nextWeapon = this.sim.active_weapon_id();
      if (nextWeapon !== prevWeapon) {
        this.audio.playWeaponSwitch();
      }
      this.engine.viewmodel.setWeapon(nextWeapon);
      this.publishLoadoutChange();
    }
    return ok;
  }

  equipWeapon(weaponId: string): boolean {
    if (!this.sim) return false;
    const ok = this.sim.equip_weapon(weaponId);
    if (ok) {
      this.audio.playWeaponSwitch();
      this.engine.viewmodel.setWeapon(this.sim.active_weapon_id());
      this.publishLoadoutChange();
    }
    return ok;
  }

  setGear(gearIds: string[]): void {
    if (!this.sim) return;
    this.sim.set_gear_json(JSON.stringify(gearIds));
    const snap = this.sim.snapshot_f32();
    const simTac = (snap[46] ?? 0) > 0.5;
    if (!gearIds.includes("tac_goggles") && this.lastSimTacActive) {
      this.lastSimTacActive = false;
      this.applyTacGoggles(0);
    } else if (simTac !== this.lastSimTacActive) {
      this.lastSimTacActive = simTac;
      this.applyTacGoggles(simTac ? 1 : 0);
    }
    this.publishLoadoutChange();
  }

  setGrenadeType(isSmoke: boolean): void {
    if (!this.sim) return;
    this.sim.set_grenade_type(isSmoke);
    this.publishLoadoutChange();
  }

  toggleFireMode(): string {
    if (!this.sim) return "auto";
    const mode = this.sim.toggle_fire_mode();
    this.audio.playWeaponSwitch();
    this.publishLoadoutChange();
    return mode;
  }

  toggleAds(): number {
    if (!this.sim) return 0;
    const activeId = this.sim.active_weapon_id();
    if (activeId === "knife") {
      this.input.triggerAltFirePulse();
      return 0;
    }
    return this.sim.toggle_ads();
  }

  startReload(): boolean {
    if (!this.sim) return false;
    return this.sim.start_reload();
  }

  startBandage(): boolean {
    if (!this.sim) return false;
    const started = this.sim.start_bandage();
    if (started) {
      this.audio.playBandage();
    }
    return started;
  }

  throwGrenade(isSmoke?: boolean): boolean {
    if (!this.sim) return false;
    const loadout = this.getLoadout();
    let smoke = isSmoke ?? loadout?.grenade === "smoke";
    if (isSmoke === undefined && loadout) {
      if (smoke && loadout.smoke_grenades === 0 && loadout.he_grenades > 0) {
        smoke = false;
      } else if (!smoke && loadout.he_grenades === 0 && loadout.smoke_grenades > 0) {
        smoke = true;
      }
    }
    const ok = this.sim.throw_grenade(smoke);
    if (ok) {
      this.audio.playWeaponSwitch();
      if (this.godMode) {
        this.ensureGodModeSupplies();
      } else {
        this.publishLoadoutChange();
      }
    }
    return ok;
  }

  toggleTacGoggles(): boolean {
    if (!this.sim) return false;
    const loadout = this.getLoadout();
    let nextActive: boolean;
    if (loadout?.gear.includes("tac_goggles")) {
      nextActive = this.sim.toggle_tac_goggles();
      this.lastSimTacActive = nextActive;
    } else {
      nextActive = this.registry.getModifiers().tacGoggles < 0.5;
    }
    this.applyTacGoggles(nextActive ? 1 : 0);
    this.audio.playWeaponSwitch();
    this.publishLoadoutChange();
    return nextActive;
  }

  // ───────────────────────────────────────────────────────────────────────────
  // Movement, Jump Mode, Controls, Audio & PBR Materials
  // ───────────────────────────────────────────────────────────────────────────

  toggleInfiniteStamina(): boolean {
    if (!this.sim || !this.currentConfig) return false;
    const next = !this.currentConfig.infinite_stamina;
    this.patchPhysicsConfig({ infinite_stamina: next });
    return next;
  }

  saveCheckpoint(): void {
    if (!this.sim) return;
    this.sim.save_checkpoint();
    this.audio.playWeaponSwitch();
  }

  loadCheckpoint(): boolean {
    if (!this.sim) return false;
    const ok = this.sim.load_checkpoint();
    if (ok) {
      const snap = this.sim.snapshot_f32();
      this.input.setLookAngles(snap[6] ?? 0, snap[7] ?? 0);
      copyPoseFromSnapshot(snap, 0, this.prevPose);
      copyPoseFromSnapshot(snap, 0, this.currPose);
      this.flyX = snap[0] ?? 0;
      this.flyY = snap[1] ?? 0;
      this.flyZ = snap[2] ?? 28;
      this.audio.playWeaponSwitch();
    }
    return ok;
  }

  respawn(): void {
    if (!this.sim) return;
    this.sim.respawn();
    this.lastSeenTracerId = 0;
    this.lastSeenDecalId = 0;
    this.engine.vfx.clearAll();
    const snap = this.sim.snapshot_f32();
    this.input.setLookAngles(snap[6] ?? 0, snap[7] ?? 0);
    copyPoseFromSnapshot(snap, 0, this.prevPose);
    copyPoseFromSnapshot(snap, 0, this.currPose);
    this.flyX = snap[0] ?? 0;
    this.flyY = snap[1] ?? 0;
    this.flyZ = snap[2] ?? 28;
    this.flySpeed = 0;
    if (this.noclip) {
      this.noclip = false;
      this.callbacks.onSandboxFlagsChanged?.(this.godMode, this.noclip);
    }
    this.currentZoom = 1.0;
    this.engine.cameraRig.camera.zoom = 1.0;
    this.engine.cameraRig.camera.updateProjectionMatrix();
    this.input.setZoomFactor(1.0);
    this.publishLoadoutChange();
  }

  resetPeakSpeed(): void {
    this.sim?.reset_peak_speed();
  }

  setControlScheme(scheme: ControlScheme): void {
    this.input.setControlScheme(scheme);
    this.callbacks.onControlSchemeChanged?.(scheme);
  }

  getControlScheme(): ControlScheme {
    return this.input.getControlScheme();
  }

  setAudioMuted(muted: boolean): void {
    this.audio.setMuted(muted);
    this.callbacks.onAudioMuteChanged?.(muted);
  }

  toggleAudioMuted(): boolean {
    const next = this.audio.toggleMute();
    this.callbacks.onAudioMuteChanged?.(next);
    return next;
  }

  selectTexturePack(packId: string): void {
    const currentTac = this.registry.getModifiers().tacGoggles;
    const pack = this.registry.applyPack(packId, true);
    if (currentTac > 0.01) {
      this.engine.setTacGoggles(currentTac);
    }
    this.callbacks.onPackChanged(pack, this.registry.getModifiers());
  }

  cycleTexturePack(): void {
    const packs = this.registry.listPacks();
    const cur = this.registry.getActivePack();
    if (!packs.length) return;
    const idx = packs.findIndex((p) => p.id === cur.id);
    const next = packs[(idx + 1) % packs.length];
    if (next) this.selectTexturePack(next.id);
  }

  setQualityTier(tier: QualityTier): void {
    this.registry.setQualityTier(tier);
  }

  setMaterialModifiers(partial: Partial<MaterialLayerModifiers>): MaterialLayerModifiers {
    const updated = this.registry.setModifiers(partial);
    if (partial.tacGoggles !== undefined) {
      this.engine.setTacGoggles(partial.tacGoggles);
    }
    this.callbacks.onModifiersChanged?.(updated);
    return updated;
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
    this.audio.dispose();
    this.sim?.free();
    this.sim = null;
    this.engine.dispose();
    this.registry.dispose();
  }

  // ───────────────────────────────────────────────────────────────────────────
  // Internal Loop, Event Dispatch & Combat Sync
  // ───────────────────────────────────────────────────────────────────────────

  private applyTacGoggles(amount: number): void {
    this.registry.setTacGoggles(amount);
    this.engine.setTacGoggles(amount);
    this.callbacks.onModifiersChanged?.(this.registry.getModifiers());
  }

  private publishLoadoutChange(): void {
    if (!this.sim) return;
    this.currentLoadout = JSON.parse(this.sim.loadout_json()) as LoadoutStateDto;
    this.callbacks.onLoadoutChanged?.(this.currentLoadout);
  }

  private onResize = (): void => {
    this.engine.resize(window.innerWidth, window.innerHeight);
  };

  private dispatchEvents(events: readonly SimEventDto[], snap: Float32Array): void {
    const px = this.noclip ? this.flyX : (snap[0] ?? 0);
    const py = this.noclip ? this.flyY : (snap[1] ?? 0);
    const pz = (this.noclip ? this.flyZ : (snap[2] ?? 0)) + (snap[8] ?? 26);

    for (const ev of events) {
      switch (ev.type) {
        case "Jump":
          this.audio.playJump();
          break;
        case "WallJump": {
          const chain = Math.max(1, Math.min(3, Math.round(ev.chain))) as WallJumpChainIndex;
          this.audio.playWallJump(chain);
          break;
        }
        case "Land":
          this.audio.playLand(ev.speed, resolveFootstepSurface(ev.material));
          break;
        case "Footstep":
          this.audio.playFootstep(
            resolveFootstepSurface(ev.material),
            ev.sprint ? 1.0 : 0.65,
          );
          break;
        case "LedgeGrab":
          this.audio.playLedgeGrab();
          break;
        case "PowerslideStart":
          break;
        case "WeaponFire": {
          const normId = normalizeWeaponId(ev.weapon_id);
          this.audio.playWeaponFire(weaponToAudioArchetype(normId), ev.silenced);
          this.engine.viewmodel.triggerFire(weaponRecoilVisualScale(normId));
          break;
        }
        case "Reload":
          this.audio.playReload();
          break;
        case "HitMarker":
          this.audio.playHitMarker(ev.headshot, ev.kill);
          break;
        case "Explosion": {
          this.engine.vfx.spawnExplosionSim(ev.pos, 150);
          const distM =
            Math.hypot(ev.pos.x - px, ev.pos.y - py, ev.pos.z - pz) / 32.0;
          const posAudio = simPositionToAudioVec3(ev.pos.x, ev.pos.y, ev.pos.z);
          this.audio.playExplosion(distM, { position: posAudio });
          break;
        }
        case "SmokeDeploy": {
          const distM =
            Math.hypot(ev.pos.x - px, ev.pos.y - py, ev.pos.z - pz) / 32.0;
          const posAudio = simPositionToAudioVec3(ev.pos.x, ev.pos.y, ev.pos.z);
          this.audio.playSmokeHiss(distM, { position: posAudio });
          break;
        }
        case "BandageComplete":
          this.audio.playBandage();
          break;
        case "BleedTick":
          this.audio.playDamageHurt(true);
          break;
      }
    }
  }

  private syncCombatState(
    snap: Float32Array,
    frameDt: number,
    isScoped: boolean,
  ): void {
    if (!this.sim) return;

    const rawCombat = this.sim.combat_state_json();
    const combat = JSON.parse(rawCombat) as CombatStateDto;
    this.latestKillFeed = combat.kill_feed;

    // 1. Sync articulated PBR bots
    const charSnaps: CharacterSnapshot[] = combat.bots.map((bot) => {
      const prevHitTicks = this.lastBotHitTicks.get(bot.id) ?? 9999;
      const justHit =
        bot.last_hit_ticks_ago <= 4 && bot.last_hit_ticks_ago < prevHitTicks;
      this.lastBotHitTicks.set(bot.id, bot.last_hit_ticks_ago);

      const weaponId =
        BOT_WEAPON_SILHOUETTES[(Math.max(1, bot.id) - 1) % BOT_WEAPON_SILHOUETTES.length] ??
        "lr300";

      return {
        id: `bot_${bot.id}`,
        x: bot.pos.x,
        y: bot.pos.y,
        z: bot.pos.z,
        vx: bot.vel.x,
        vy: bot.vel.y,
        vz: bot.vel.z,
        yaw: bot.yaw,
        pitch: 0,
        health: bot.health,
        maxHealth: bot.max_health,
        alive: bot.alive,
        isCrouched: bot.is_crouched,
        weaponId,
        team: "bot",
        name: bot.name,
        justHit,
        justHeadshot: justHit && bot.last_hit_zone === "Head",
        isEnemy: true,
        showHealthBar: true,
      };
    });
    this.engine.characters.sync(charSnaps, frameDt, this.engine.cameraRig.camera);

    // 2. Sync live projectiles (HE, Smoke, HK69 40mm, spinning Thrown Knife)
    const projSnaps: ProjectileSnapshot[] = combat.projectiles
      .filter((p) => p.active)
      .map((p) => ({
        id: p.id,
        kind: p.kind,
        x: p.pos.x,
        y: p.pos.y,
        z: p.pos.z,
        vx: p.vel.x,
        vy: p.vel.y,
        vz: p.vel.z,
      }));
    this.engine.vfx.syncProjectiles(projSnaps, frameDt);

    // 3. Sync volumetric tactical smoke clouds
    const smokeSnaps: SmokeCloudSnapshot[] = combat.smoke_clouds.map((c) => {
      const ageSec = c.age_ticks / this.tickRate;
      const remainSec = Math.max(0, c.max_ticks - c.age_ticks) / this.tickRate;
      const opacity = Math.min(1.0, ageSec / 1.15, remainSec / 2.4);
      return {
        id: c.id,
        x: c.pos.x,
        y: c.pos.y,
        z: c.pos.z,
        radiusQu: c.radius,
        opacity,
        ageSec,
      };
    });
    this.engine.vfx.syncSmokeClouds(smokeSnaps, frameDt);

    // 4. Spawn newly emitted bullet tracers
    for (const tracer of combat.tracers) {
      if (tracer.id <= this.lastSeenTracerId) continue;
      this.lastSeenTracerId = tracer.id;

      const tracerOpts = {
        color: tracer.silenced ? 0x99d6ff : tracer.hit_target ? 0xffd078 : 0xffe8a8,
        durationSec: tracer.silenced ? 0.06 : 0.085,
        thicknessMeters: tracer.silenced ? 0.011 : 0.017,
      };

      if (!isScoped) {
        this.engine.viewmodel.getMuzzleWorldPosition(this.tmpMuzzle);
        simToRenderPos(tracer.end.x, tracer.end.y, tracer.end.z, this.tmpEnd);
        this.engine.vfx.spawnTracer(this.tmpMuzzle, this.tmpEnd, tracerOpts);
      } else {
        this.engine.vfx.spawnTracerSim(tracer.start, tracer.end, tracerOpts);
      }
    }

    // 5. Spawn newly emitted surface impacts & persistent bullet decals
    for (const decal of combat.decals) {
      if (decal.id <= this.lastSeenDecalId) continue;
      this.lastSeenDecalId = decal.id;

      const surface: ImpactSurfaceKind = decal.is_blood
        ? "flesh"
        : getSurfacePhysicsMeta(decal.material_id).decalType;
      this.engine.vfx.spawnImpactSim(decal.pos, decal.normal, surface, {
        createDecal: !decal.is_blood,
        intensity: decal.is_blood ? 1.25 : 1.0,
      });
    }

    void snap;
  }

  private frame = (now: number): void => {
    if (!this.running || !this.sim) return;
    this.rafId = requestAnimationFrame(this.frame);

    const frameDt = Math.min(0.05, Math.max(0.001, (now - this.lastFrameTime) / 1000));
    this.lastFrameTime = now;

    // Measure smoothed render FPS
    this.fpsAccumTime += frameDt;
    this.fpsFrames += 1;
    if (this.fpsAccumTime >= 0.4) {
      this.measuredFps = Math.round(this.fpsFrames / this.fpsAccumTime);
      this.fpsAccumTime = 0;
      this.fpsFrames = 0;
    }

    let latestSnap: Float32Array | null = null;
    let stepped = false;

    if (this.noclip) {
      // Free-Fly Noclip mode: skip collision physics and glide smoothly in 3D look-vector space!
      this.accumulator = 0;
      const sampled = this.input.sampleTick();
      const yaw = this.input.yaw;
      const pitch = this.input.pitch;
      const cy = Math.cos(yaw);
      const sy = Math.sin(yaw);
      const cp = Math.cos(pitch);
      const sp = Math.sin(pitch);

      // Quake Z-up convention: +X fwd (yaw=0), +Y left, +Z up
      const fwdX = cp * cy;
      const fwdY = cp * sy;
      const fwdZ = sp;
      const rightX = sy;
      const rightY = -cy;

      let vert = 0;
      if ((sampled.buttons & BUTTONS.JUMP) !== 0) vert += 1;
      if ((sampled.buttons & BUTTONS.CROUCH) !== 0) vert -= 1;

      let mx = fwdX * sampled.forward + rightX * sampled.right;
      let my = fwdY * sampled.forward + rightY * sampled.right;
      let mz = fwdZ * sampled.forward + vert;
      const len = Math.hypot(mx, my, mz);
      const targetSpeed = (sampled.buttons & BUTTONS.SPRINT) !== 0 ? 640 : 320;

      if (len > 1e-4) {
        const scale = len > 1 ? 1 / len : 1;
        mx *= scale;
        my *= scale;
        mz *= scale;
        this.flyX += mx * targetSpeed * frameDt;
        this.flyY += my * targetSpeed * frameDt;
        this.flyZ += mz * targetSpeed * frameDt;
        this.flySpeed = Math.hypot(mx, my, mz) * targetSpeed;
      } else {
        this.flySpeed = 0;
      }

      this.prevPose.x = this.flyX;
      this.prevPose.y = this.flyY;
      this.prevPose.z = this.flyZ;
      this.prevPose.viewHeight = 26;
      this.prevPose.yaw = yaw;
      this.prevPose.pitch = pitch;
      this.prevPose.horizontalSpeed = this.flySpeed;
      this.prevPose.mode = 1;
      this.prevPose.justWallJumped = false;
      this.prevPose.justLandedSpeed = 0;
      this.prevPose.strafeInput = sampled.right;
      Object.assign(this.currPose, this.prevPose);

      latestSnap = this.sim.snapshot_f32();
      stepped = true;
    } else {
      // Fixed 125Hz deterministic simulation stepping
      this.accumulator += frameDt;
      let latestStrafe = 0;

      while (this.accumulator >= this.fixedDt) {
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
    }

    if (this.godMode && stepped) {
      this.ensureGodModeSupplies();
    }

    const snap = latestSnap ?? this.sim.snapshot_f32();

    // Unpack key combat & movement snapshot scalars (55 floats)
    const horizontalSpeed = this.noclip ? this.flySpeed : (snap[9] ?? 0);
    const mode = this.noclip ? 1 : Math.round(snap[15] ?? 0);
    const onGround = this.noclip ? false : (snap[16] ?? 0) > 0.5;
    const isCrouched = this.noclip ? false : (snap[17] ?? 0) > 0.5;
    const isSprinting = this.noclip ? this.flySpeed > 400 : (snap[18] ?? 0) > 0.5;
    const isReloading = (snap[35] ?? 0) > 0.5;
    const reloadProgress = snap[36] ?? 0;
    const isBandaging = (snap[37] ?? 0) > 0.5;
    const bandageProgress = snap[38] ?? 0;
    const adsStage = Math.round(snap[39] ?? 0);
    const zoomFactor = Math.max(1.0, snap[40] ?? 1.0);
    const recoilPitch = snap[42] ?? 0;
    const recoilYaw = snap[43] ?? 0;
    const simTacActive = (snap[46] ?? 0) > 0.5;
    const silencerActive = (snap[53] ?? 0) > 0.5;
    const laserActive = (snap[54] ?? 0) > 0.5;

    // Keep look rotation ultra-responsive every display frame + subtle visual recoil kick
    this.currPose.yaw = this.input.yaw + (this.noclip ? 0 : recoilYaw * 0.55);
    this.currPose.pitch = Math.max(
      -1.54,
      Math.min(1.54, this.input.pitch + (this.noclip ? 0 : recoilPitch * 0.72)),
    );

    const alpha = this.noclip ? 1 : this.accumulator / this.fixedDt;
    this.engine.cameraRig.update(this.prevPose, this.currPose, alpha, frameDt);

    // Smooth optical ADS / Sniper zoom magnification via camera.zoom
    this.currentZoom += (zoomFactor - this.currentZoom) * Math.min(1, 18 * frameDt);
    if (Math.abs(this.engine.cameraRig.camera.zoom - this.currentZoom) > 0.002) {
      this.engine.cameraRig.camera.zoom = this.currentZoom;
      this.engine.cameraRig.camera.updateProjectionMatrix();
    }
    this.input.setZoomFactor(this.currentZoom);

    // Sync Tac Goggles edge-triggered from simulation
    if (simTacActive !== this.lastSimTacActive) {
      this.lastSimTacActive = simTacActive;
      this.applyTacGoggles(simTacActive ? 1 : 0);
    }

    // Update 3D PBR First-Person Weapon Viewmodel
    const activeWeaponId = this.sim.active_weapon_id();
    const isScoped = zoomFactor > 1.5;
    const isAds = adsStage > 0 && !isScoped;
    const { yawDelta, pitchDelta } = this.input.consumeLookDeltas();

    this.engine.viewmodel.setWeapon(activeWeaponId);
    this.engine.viewmodel.update(
      {
        weaponId: activeWeaponId,
        isAds,
        isScoped,
        isReloading,
        reloadProgress,
        isBandaging,
        bandageProgress,
        hasSilencer: silencerActive,
        hasLaserSight: laserActive,
        horizontalSpeed,
        mode,
        isSprinting,
        isCrouched,
        yawDelta,
        pitchDelta,
      },
      frameDt,
    );

    // Drain discrete simulation events -> spatial audio, viewmodel recoil & explosion VFX
    const eventsRaw = this.sim.take_events_json();
    if (eventsRaw && eventsRaw !== "[]") {
      const events = JSON.parse(eventsRaw) as SimEventDto[];
      this.dispatchEvents(events, snap);
    }

    // Sync 3D audio listener pose & continuous zero-GC movement foley loops
    this.audio.updateListenerFromSimPose(
      this.currPose.x,
      this.currPose.y,
      this.currPose.z + this.currPose.viewHeight,
      this.currPose.yaw,
      this.currPose.pitch,
      0,
    );
    this.audio.updatePowerslide(!this.noclip && mode === 2, horizontalSpeed);
    this.audio.updateWindRush(horizontalSpeed);

    // Sync bots, projectiles, smoke clouds, bullet tracers & decals only on stepped ticks (zero redundant JSON parsing)
    if (stepped) {
      this.syncCombatState(snap, frameDt, isScoped);
    }
    this.engine.vfx.update(frameDt, this.engine.cameraRig.camera);

    // Render full scene
    this.engine.render();

    // Publish HUD telemetry at ~30Hz to keep DOM overhead negligible
    if ((stepped || now - this.lastHudPublish > 60) && now - this.lastHudPublish >= 30) {
      this.lastHudPublish = now;
      const loadout = JSON.parse(this.sim.loadout_json()) as LoadoutStateDto;
      this.currentLoadout = loadout;
      const meta = this.weaponMetaById.get(activeWeaponId);
      const tacOverlayActive =
        simTacActive || this.registry.getModifiers().tacGoggles >= 0.45;

      this.callbacks.onHudUpdate({
        activeMapId: this.activeMapId,
        activeMapName: this.activeMapName,
        godMode: this.godMode,
        noclip: this.noclip,
        posX: this.currPose.x,
        posY: this.currPose.y,
        posZ: this.currPose.z,

        horizontalSpeed,
        takeoffSpeed: snap[31] ?? 0,
        peakSpeed: snap[10] ?? 0,
        lastJumpDistance: snap[20] ?? 0,
        stamina: snap[11] ?? 0,
        maxStamina: Math.max(1, snap[12] ?? 300),
        infiniteStamina: this.godMode || (this.currentConfig?.infinite_stamina ?? false),
        isExhausted: this.godMode ? false : (snap[19] ?? 0) > 0.5,
        wallJumpsUsed: Math.round(snap[13] ?? 0),
        wallJumpMax: Math.round(snap[14] ?? 3),
        mode,
        onGround,
        isCrouched,
        isSprinting,
        optimalStrafeDeg: snap[21] ?? 0,
        actualStrafeDeg: snap[22] ?? 0,
        strafeEfficiency: snap[23] ?? 0,
        groundMaterial: this.noclip ? "noclip/fly" : this.sim.ground_material_id() || "air",
        jumpTimerSecs: snap[51] ?? 0,
        hasCheckpoint: (snap[52] ?? 0) > 0.5,

        health: this.godMode ? 100 : (snap[28] ?? 100),
        bleedStacks: this.godMode ? 0 : Math.round(snap[29] ?? 0),
        limpTicks: this.godMode ? 0 : Math.round(snap[30] ?? 0),
        isBandaging,
        bandageProgress,

        activeSlot: Math.round(snap[32] ?? 0),
        activeWeaponId,
        activeWeaponName: meta?.name ?? activeWeaponId.toUpperCase(),
        activeFireMode: this.sim.active_fire_mode().toUpperCase(),
        magAmmo: Math.round(snap[33] ?? 0),
        magSize: meta?.mag_size ?? 30,
        reserveAmmo: Math.round(snap[34] ?? 0),
        isReloading,
        reloadProgress,
        adsStage,
        zoomFactor,
        currentSpread: snap[41] ?? 0,
        heGrenades: Math.round(snap[44] ?? 0),
        smokeGrenades: Math.round(snap[45] ?? 0),
        tacGogglesActive: tacOverlayActive,
        silencerActive,
        laserActive,
        hitMarkerTicks: Math.round(snap[47] ?? 0),
        hitMarkerHeadshot: (snap[48] ?? 0) > 0.5,
        hitMarkerKill: (snap[49] ?? 0) > 0.5,
        playerKills: Math.round(snap[50] ?? 0),
        slots: loadout.slots,
        killFeed: this.latestKillFeed,

        fps: this.measuredFps,
        tickRate: this.tickRate,
        backendLabel: this.engine.getBackendLabel(),
        audioMuted: this.audio.getSettings().muted,
      });
    }
  };
}
