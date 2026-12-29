/**
 * Semantic acoustic surface categories matching UrT HD's material physics catalog.
 */
export type FootstepSurface =
  | "concrete"
  | "metal"
  | "wood"
  | "asphalt"
  | "brick"
  | "ice";

/**
 * Weapon acoustic archetypes covering Urban Terror HD's full tactical arsenal.
 */
export type WeaponAudioArchetype =
  | "rifle"
  | "rifle_heavy"
  | "smg"
  | "sniper"
  | "shotgun"
  | "lmg"
  | "pistol"
  | "deagle"
  | "launcher"
  | "knife"
  | "silenced";

/**
 * User-configurable audio mix settings.
 */
export interface AudioSettings {
  /** Master output gain in [0, 1]. */
  masterVolume: number;
  /** Sound effects bus gain in [0, 1]. */
  sfxVolume: number;
  /** Global mute toggle (silences master output without losing stored volumes). */
  muted: boolean;
}

/**
 * Right-handed 3D vector in meters (Web Audio / Three.js Y-up coordinate space).
 */
export interface AudioVec3 {
  x: number;
  y: number;
  z: number;
}

/**
 * Optional 3D world-space spatialization parameters for positional playback.
 * When omitted (or when `position` is omitted), sounds play non-spatialized (first-person).
 */
export interface SpatialSoundOptions {
  /** Emitter world position in meters (Y-up Web Audio / Three.js space). */
  position?: AudioVec3;
  /** Distance in meters below which gain stays at maximum (default depends on sound class). */
  refDistance?: number;
  /** Maximum audible distance in meters (default 120). */
  maxDistance?: number;
  /** Inverse-distance rolloff factor (default 1.0). */
  rolloffFactor?: number;
  /** Optional linear gain multiplier applied on top of the sound's base level (default 1.0). */
  gain?: number;
}

/**
 * Valid UrT wall-jump chain index (1st, 2nd, or 3rd kick in a chain).
 */
export type WallJumpChainIndex = 1 | 2 | 3;

/**
 * Lifecycle state of the underlying Web Audio context.
 */
export type AudioEngineState =
  | "uninitialized"
  | "suspended"
  | "running"
  | "closed";

/**
 * Options for constructing a `TacticalAudioEngine`.
 */
export interface TacticalAudioEngineOptions {
  /** Initial audio settings (defaults to masterVolume: 0.85, sfxVolume: 1.0, muted: false). */
  settings?: Partial<AudioSettings>;
  /**
   * Automatically attach passive one-time gesture listeners (`pointerdown`, `keydown`,
   * `touchstart`, `click`) on `window` to lazily unlock the AudioContext on mobile Safari & Chrome.
   * Defaults to `true`.
   */
  autoUnlock?: boolean;
  /** Enable subtle shared urban early-reflection slapback for gunshots & explosions (default `true`). */
  enableUrbanReverb?: boolean;
}

export const DEFAULT_AUDIO_SETTINGS: Readonly<AudioSettings> = {
  masterVolume: 0.85,
  sfxVolume: 1.0,
  muted: false,
};

/**
 * Resolves a semantic material ID (e.g. `"metal/walljump_panel"`, `"concrete/floor_grid"`,
 * `"hazard/stripe"`, `"ice/slick_pad"`) to its corresponding `FootstepSurface`.
 */
export function resolveFootstepSurface(materialId: string): FootstepSurface {
  const normalized = materialId.trim().toLowerCase();
  if (
    normalized === "concrete" ||
    normalized === "metal" ||
    normalized === "wood" ||
    normalized === "asphalt" ||
    normalized === "brick" ||
    normalized === "ice"
  ) {
    return normalized;
  }
  if (normalized.startsWith("metal/") || normalized.startsWith("hazard/")) {
    return "metal";
  }
  if (normalized.startsWith("wood/")) {
    return "wood";
  }
  if (normalized.startsWith("asphalt/")) {
    return "asphalt";
  }
  if (normalized.startsWith("brick/")) {
    return "brick";
  }
  if (normalized.startsWith("ice/")) {
    return "ice";
  }
  return "concrete";
}
