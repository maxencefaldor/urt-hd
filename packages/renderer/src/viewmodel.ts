import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";

export type WeaponId =
  | "lr300"
  | "m4a1"
  | "g36"
  | "ak103"
  | "hk69"
  | "mp5k"
  | "ump45"
  | "p90"
  | "mac11"
  | "sr8"
  | "psg1"
  | "spas12"
  | "negev"
  | "beretta"
  | "deagle"
  | "glock18"
  | "knife"
  | "he_grenade"
  | "smoke_grenade";

export interface ViewmodelUpdateState {
  /** Active weapon ID (all 17 UrT weapons + he_grenade / smoke_grenade). */
  weaponId: WeaponId | string;
  /** Explicit 0..1 ADS interpolation amount (overrides `isAds` if provided). */
  adsProgress?: number;
  /** Convenience boolean for ADS iron-sight alignment. */
  isAds?: boolean;
  /** True when a 2D full-screen sniper scope overlay is active — hides viewmodel cleanly. */
  isScoped?: boolean;
  /** True while reloading — drives drop-and-tilt + magazine pull animation. */
  isReloading?: boolean;
  /** Optional 0..1 normalized reload progress from simulation. */
  reloadProgress?: number;
  /** True while bandaging — tucks weapon and raises tactical gauze wrap animation. */
  isBandaging?: boolean;
  /** Optional 0..1 normalized bandage progress. */
  bandageProgress?: number;
  /** Attaches suppressor cylinder at barrel muzzle and dims muzzle flash. */
  hasSilencer?: boolean;
  /** Attaches side rail laser box + visible red laser beam & dot. */
  hasLaserSight?: boolean;
  /** Distance in meters to impact surface for laser beam termination (default: 14m). */
  laserDistanceMeters?: number;
  /** Player horizontal speed in QU/s for procedural walk/run bob. */
  horizontalSpeed?: number;
  /** Movement mode: 0=Grounded, 1=Airborne, 2=Powersliding, 3=LedgeGrab. */
  mode?: number;
  isSprinting?: boolean;
  isCrouched?: boolean;
  /** Per-frame look yaw delta (rad) for tactile inertia sway. */
  yawDelta?: number;
  /** Per-frame look pitch delta (rad) for tactile inertia sway. */
  pitchDelta?: number;
  /** Optional Tac Goggles intensifier state (0..1). */
  tacGoggles?: number;
}

interface WeaponModelParts {
  group: THREE.Group;
  magazineGroup?: THREE.Object3D;
  magazineRestY?: number;
  magazineRestRotX?: number;
  magazineDropScale?: number;
  glbLoaded?: boolean;
  glbTintedMaterials?: Array<{
    mat: THREE.MeshStandardMaterial;
    baseColor: THREE.Color;
    baseEmissive: THREE.Color;
  }>;
  hipPos: THREE.Vector3;
  hipRot: THREE.Euler;
  adsPos: THREE.Vector3;
  adsRot: THREE.Euler;
  muzzlePos: THREE.Vector3;
  laserPos: THREE.Vector3;
  supportsSilencer: boolean;
  supportsLaser: boolean;
  category: "firearm" | "knife" | "grenade";
  recoilScale: number;
}

interface GlbMaterialFinish {
  color: number;
  roughness: number;
  metalness: number;
  envMapIntensity?: number;
  emissive?: number;
}

interface WeaponGlbSpec {
  url: string;
  /** Desired length along primary weapon axis in meters (barrel -Z for guns, blade +Y for knife/grenades). */
  targetSpanMeters: number;
  /** Orientation Euler applied before computing normalized bounds (+X muzzle -> -Z forward via +PI/2 Y). */
  rotation: [number, number, number];
  /** Optional non-uniform proportion scale applied on top of uniform span scaling (in post-rotation local space). */
  aspectScale?: [number, number, number];
  /** Desired Z center offset in meters (positions receiver cleanly in foreground with stock exiting bottom-right). */
  zCenterOffset: number;
  /** Normalized barrel height inside [box.min.y, box.max.y] for exact muzzle flash & silencer placement (0..1). */
  muzzleHeightFrac: number;
  /** Calibrated CS2 / UrT hip-fire camera-space offset (meters). */
  hipPos: [number, number, number];
  /** Calibrated hip-fire Euler rotation (radians; +Y tilts barrel subtly inward toward crosshair). */
  hipRot: [number, number, number];
  /** Calibrated ADS camera-space Z depth (meters; guarantees zero near-plane clipping even at peak recoil). */
  adsPosZ: number;
  /** Vertical sight clearance from top rail/sights to crosshair center in ADS (meters). */
  adsTopClearance: number;
  /** Calibrated ADS Euler rotation (radians). */
  adsRot?: [number, number, number];
  /** Tactical military PBR re-finish per embedded GLB material slot name. */
  finishes: Record<string, GlbMaterialFinish>;
}

const WEAPON_MODELS_BASE_URL = "/models/weapons";

const WEAPON_GLB_SPECS: Record<WeaponId, WeaponGlbSpec> = {
  lr300: {
    url: `${WEAPON_MODELS_BASE_URL}/ar_lr300.glb`,
    targetSpanMeters: 0.78,
    rotation: [0, Math.PI / 2, 0],
    zCenterOffset: -0.235,
    muzzleHeightFrac: 0.68,
    hipPos: [0.21, -0.195, -0.25],
    hipRot: [0.015, 0.095, -0.02],
    adsPosZ: -0.36,
    adsTopClearance: 0.016,
    finishes: {
      MainLight: { color: 0x2e343d, roughness: 0.3, metalness: 0.88, envMapIntensity: 1.5 },
      Main: { color: 0x22262b, roughness: 0.34, metalness: 0.85, envMapIntensity: 1.45 },
      MainDark: { color: 0x17191d, roughness: 0.68, metalness: 0.08, envMapIntensity: 1.05 },
    },
  },
  m4a1: {
    url: `${WEAPON_MODELS_BASE_URL}/ar_m4a1.glb`,
    targetSpanMeters: 0.8,
    rotation: [0, Math.PI / 2, 0],
    zCenterOffset: -0.245,
    muzzleHeightFrac: 0.68,
    hipPos: [0.21, -0.195, -0.25],
    hipRot: [0.015, 0.095, -0.02],
    adsPosZ: -0.36,
    adsTopClearance: 0.016,
    finishes: {
      MainLight: { color: 0x2b3038, roughness: 0.32, metalness: 0.86, envMapIntensity: 1.45 },
      Main: { color: 0x1f2328, roughness: 0.36, metalness: 0.84, envMapIntensity: 1.4 },
      MainDark: { color: 0x15171b, roughness: 0.68, metalness: 0.08, envMapIntensity: 1.05 },
    },
  },
  g36: {
    url: `${WEAPON_MODELS_BASE_URL}/ar_g36.glb`,
    targetSpanMeters: 0.76,
    rotation: [0, Math.PI / 2, 0],
    zCenterOffset: -0.225,
    muzzleHeightFrac: 0.66,
    hipPos: [0.21, -0.2, -0.25],
    hipRot: [0.015, 0.095, -0.02],
    adsPosZ: -0.36,
    adsTopClearance: 0.014,
    finishes: {
      Metal: { color: 0x2c323a, roughness: 0.32, metalness: 0.86, envMapIntensity: 1.48 },
      DarkMetal: { color: 0x20242a, roughness: 0.36, metalness: 0.85, envMapIntensity: 1.42 },
      Grey: { color: 0x262b32, roughness: 0.56, metalness: 0.16, envMapIntensity: 1.1 },
      Black: { color: 0x17191d, roughness: 0.68, metalness: 0.08, envMapIntensity: 1.05 },
    },
  },
  ak103: {
    url: `${WEAPON_MODELS_BASE_URL}/ar_ak103.glb`,
    targetSpanMeters: 0.82,
    rotation: [0, Math.PI / 2, 0],
    zCenterOffset: -0.255,
    muzzleHeightFrac: 0.68,
    hipPos: [0.21, -0.195, -0.25],
    hipRot: [0.015, 0.095, -0.02],
    adsPosZ: -0.37,
    adsTopClearance: 0.014,
    finishes: {
      Metal: { color: 0x2c323a, roughness: 0.32, metalness: 0.88, envMapIntensity: 1.5 },
      DarkMetal: { color: 0x20242a, roughness: 0.36, metalness: 0.85, envMapIntensity: 1.42 },
      Black: { color: 0x17191d, roughness: 0.68, metalness: 0.08, envMapIntensity: 1.05 },
      Wood: { color: 0x59341b, roughness: 0.55, metalness: 0.04, envMapIntensity: 1.05 },
      DarkWood: { color: 0x422512, roughness: 0.58, metalness: 0.04, envMapIntensity: 1.0 },
    },
  },
  hk69: {
    url: `${WEAPON_MODELS_BASE_URL}/launcher_hk69.glb`,
    targetSpanMeters: 0.58,
    rotation: [0, Math.PI / 2, 0],
    zCenterOffset: -0.125,
    muzzleHeightFrac: 0.72,
    hipPos: [0.195, -0.19, -0.27],
    hipRot: [0.018, 0.085, -0.02],
    adsPosZ: -0.34,
    adsTopClearance: 0.012,
    finishes: {
      Metal: { color: 0x2f3734, roughness: 0.34, metalness: 0.84, envMapIntensity: 1.45 },
      DarkMetal: { color: 0x212628, roughness: 0.36, metalness: 0.86, envMapIntensity: 1.42 },
      Black: { color: 0x17191d, roughness: 0.68, metalness: 0.08, envMapIntensity: 1.05 },
      Wood: { color: 0x2a2f29, roughness: 0.64, metalness: 0.1, envMapIntensity: 1.05 },
      DarkWood: { color: 0x1d201d, roughness: 0.68, metalness: 0.08, envMapIntensity: 1.0 },
    },
  },
  mp5k: {
    url: `${WEAPON_MODELS_BASE_URL}/smg_mp5k.glb`,
    targetSpanMeters: 0.44,
    rotation: [0, Math.PI / 2, 0],
    zCenterOffset: -0.08,
    muzzleHeightFrac: 0.72,
    hipPos: [0.185, -0.185, -0.27],
    hipRot: [0.015, 0.09, -0.02],
    adsPosZ: -0.3,
    adsTopClearance: 0.012,
    finishes: {
      Metal: { color: 0x2b3139, roughness: 0.32, metalness: 0.86, envMapIntensity: 1.48 },
      DarkMetal: { color: 0x1f2329, roughness: 0.36, metalness: 0.85, envMapIntensity: 1.42 },
      Grey: { color: 0x262b32, roughness: 0.52, metalness: 0.24, envMapIntensity: 1.15 },
      Black: { color: 0x16181c, roughness: 0.68, metalness: 0.08, envMapIntensity: 1.05 },
    },
  },
  ump45: {
    url: `${WEAPON_MODELS_BASE_URL}/smg_ump45.glb`,
    targetSpanMeters: 0.68,
    rotation: [0, Math.PI / 2, 0],
    zCenterOffset: -0.185,
    muzzleHeightFrac: 0.72,
    hipPos: [0.205, -0.2, -0.25],
    hipRot: [0.015, 0.095, -0.02],
    adsPosZ: -0.35,
    adsTopClearance: 0.014,
    finishes: {
      Metal: { color: 0x2b3139, roughness: 0.32, metalness: 0.86, envMapIntensity: 1.48 },
      DarkMetal: { color: 0x20242a, roughness: 0.36, metalness: 0.84, envMapIntensity: 1.42 },
      Grey: { color: 0x282d35, roughness: 0.58, metalness: 0.16, envMapIntensity: 1.1 },
      Black: { color: 0x17191d, roughness: 0.68, metalness: 0.08, envMapIntensity: 1.05 },
    },
  },
  p90: {
    url: `${WEAPON_MODELS_BASE_URL}/smg_p90.glb`,
    targetSpanMeters: 0.58,
    rotation: [0, Math.PI / 2, 0],
    zCenterOffset: -0.135,
    muzzleHeightFrac: 0.7,
    hipPos: [0.195, -0.195, -0.25],
    hipRot: [0.015, 0.09, -0.02],
    adsPosZ: -0.34,
    adsTopClearance: 0.014,
    finishes: {
      MainLight: { color: 0x353b42, roughness: 0.34, metalness: 0.82, envMapIntensity: 1.45 },
      Main: { color: 0x242930, roughness: 0.54, metalness: 0.2, envMapIntensity: 1.15 },
      MainDark: { color: 0x17191d, roughness: 0.68, metalness: 0.08, envMapIntensity: 1.05 },
    },
  },
  mac11: {
    url: `${WEAPON_MODELS_BASE_URL}/smg_mac11.glb`,
    targetSpanMeters: 0.42,
    rotation: [0, Math.PI / 2, 0],
    zCenterOffset: -0.07,
    muzzleHeightFrac: 0.72,
    hipPos: [0.18, -0.18, -0.27],
    hipRot: [0.018, 0.095, -0.02],
    adsPosZ: -0.29,
    adsTopClearance: 0.012,
    finishes: {
      Metal: { color: 0x2e343c, roughness: 0.34, metalness: 0.86, envMapIntensity: 1.48 },
      DarkMetal: { color: 0x21252b, roughness: 0.38, metalness: 0.85, envMapIntensity: 1.42 },
      Grey: { color: 0x272c34, roughness: 0.5, metalness: 0.3, envMapIntensity: 1.2 },
      Black: { color: 0x16181c, roughness: 0.68, metalness: 0.08, envMapIntensity: 1.05 },
    },
  },
  sr8: {
    url: `${WEAPON_MODELS_BASE_URL}/sniper_sr8.glb`,
    targetSpanMeters: 0.98,
    rotation: [0, Math.PI / 2, 0],
    zCenterOffset: -0.335,
    muzzleHeightFrac: 0.64,
    hipPos: [0.21, -0.195, -0.25],
    hipRot: [0.015, 0.085, -0.018],
    adsPosZ: -0.37,
    adsTopClearance: 0.014,
    finishes: {
      Green: { color: 0x354230, roughness: 0.62, metalness: 0.08, envMapIntensity: 1.05 },
      DarkMetal: { color: 0x20242a, roughness: 0.32, metalness: 0.88, envMapIntensity: 1.5 },
      Grey: { color: 0x2d333b, roughness: 0.3, metalness: 0.88, envMapIntensity: 1.5 },
      Black: { color: 0x16181c, roughness: 0.68, metalness: 0.08, envMapIntensity: 1.05 },
      Glass: { color: 0x10383a, roughness: 0.08, metalness: 0.25, envMapIntensity: 1.75, emissive: 0x082426 },
    },
  },
  psg1: {
    url: `${WEAPON_MODELS_BASE_URL}/sniper_psg1.glb`,
    targetSpanMeters: 0.98,
    rotation: [0, Math.PI / 2, 0],
    zCenterOffset: -0.335,
    muzzleHeightFrac: 0.64,
    hipPos: [0.21, -0.195, -0.25],
    hipRot: [0.015, 0.085, -0.018],
    adsPosZ: -0.37,
    adsTopClearance: 0.014,
    finishes: {
      LightMetal: { color: 0x3a4049, roughness: 0.28, metalness: 0.9, envMapIntensity: 1.55 },
      DarkMetal: { color: 0x20242a, roughness: 0.34, metalness: 0.86, envMapIntensity: 1.45 },
      Grey: { color: 0x2b3038, roughness: 0.34, metalness: 0.84, envMapIntensity: 1.45 },
      Black: { color: 0x16181c, roughness: 0.68, metalness: 0.08, envMapIntensity: 1.05 },
      Glass: { color: 0x10383a, roughness: 0.08, metalness: 0.25, envMapIntensity: 1.75, emissive: 0x082426 },
    },
  },
  spas12: {
    url: `${WEAPON_MODELS_BASE_URL}/shotgun_spas12.glb`,
    targetSpanMeters: 0.88,
    rotation: [0, Math.PI / 2, 0],
    zCenterOffset: -0.285,
    muzzleHeightFrac: 0.72,
    hipPos: [0.21, -0.185, -0.25],
    hipRot: [0.015, 0.09, -0.02],
    adsPosZ: -0.35,
    adsTopClearance: 0.012,
    finishes: {
      LightMetal: { color: 0x3b424c, roughness: 0.28, metalness: 0.9, envMapIntensity: 1.55 },
      Metal: { color: 0x2a3038, roughness: 0.32, metalness: 0.88, envMapIntensity: 1.48 },
      DarkMetal: { color: 0x1e2228, roughness: 0.36, metalness: 0.86, envMapIntensity: 1.42 },
      Black: { color: 0x16181c, roughness: 0.68, metalness: 0.08, envMapIntensity: 1.05 },
    },
  },
  negev: {
    url: `${WEAPON_MODELS_BASE_URL}/lmg_negev.glb`,
    targetSpanMeters: 0.84,
    rotation: [0, Math.PI / 2, 0],
    zCenterOffset: -0.265,
    muzzleHeightFrac: 0.68,
    hipPos: [0.22, -0.205, -0.25],
    hipRot: [0.015, 0.09, -0.02],
    adsPosZ: -0.38,
    adsTopClearance: 0.014,
    finishes: {
      Metal: { color: 0x2d333b, roughness: 0.32, metalness: 0.88, envMapIntensity: 1.5 },
      DarkMetal: { color: 0x22262b, roughness: 0.36, metalness: 0.85, envMapIntensity: 1.42 },
      Black: { color: 0x17191d, roughness: 0.68, metalness: 0.08, envMapIntensity: 1.05 },
    },
  },
  beretta: {
    url: `${WEAPON_MODELS_BASE_URL}/pistol_beretta.glb`,
    targetSpanMeters: 0.27,
    rotation: [0, Math.PI / 2, 0],
    zCenterOffset: -0.05,
    muzzleHeightFrac: 0.76,
    hipPos: [0.17, -0.155, -0.26],
    hipRot: [0.02, 0.1, -0.025],
    adsPosZ: -0.25,
    adsTopClearance: 0.008,
    finishes: {
      Metal: { color: 0x2b3139, roughness: 0.3, metalness: 0.88, envMapIntensity: 1.5 },
      DarkMetal: { color: 0x20242a, roughness: 0.34, metalness: 0.86, envMapIntensity: 1.45 },
      Black: { color: 0x181b20, roughness: 0.66, metalness: 0.1, envMapIntensity: 1.05 },
      Black2: { color: 0x14161a, roughness: 0.7, metalness: 0.08, envMapIntensity: 1.0 },
      DarkWood: { color: 0x1c1f24, roughness: 0.7, metalness: 0.08, envMapIntensity: 1.0 },
    },
  },
  deagle: {
    url: `${WEAPON_MODELS_BASE_URL}/pistol_deagle.glb`,
    targetSpanMeters: 0.32,
    rotation: [0, Math.PI / 2, 0],
    zCenterOffset: -0.07,
    muzzleHeightFrac: 0.76,
    hipPos: [0.175, -0.16, -0.27],
    hipRot: [0.02, 0.1, -0.025],
    adsPosZ: -0.26,
    adsTopClearance: 0.008,
    finishes: {
      LightMetal: { color: 0x6a727c, roughness: 0.24, metalness: 0.9, envMapIntensity: 1.6 },
      Metal: { color: 0x525a64, roughness: 0.28, metalness: 0.88, envMapIntensity: 1.52 },
      Black: { color: 0x17191d, roughness: 0.68, metalness: 0.08, envMapIntensity: 1.05 },
    },
  },
  glock18: {
    url: `${WEAPON_MODELS_BASE_URL}/pistol_glock18.glb`,
    targetSpanMeters: 0.26,
    rotation: [0, Math.PI / 2, 0],
    zCenterOffset: -0.05,
    muzzleHeightFrac: 0.76,
    hipPos: [0.17, -0.155, -0.26],
    hipRot: [0.02, 0.1, -0.025],
    adsPosZ: -0.25,
    adsTopClearance: 0.008,
    finishes: {
      LightMetal: { color: 0x2e343c, roughness: 0.32, metalness: 0.86, envMapIntensity: 1.48 },
      Metal: { color: 0x22262b, roughness: 0.36, metalness: 0.84, envMapIntensity: 1.42 },
      Black: { color: 0x16181c, roughness: 0.68, metalness: 0.08, envMapIntensity: 1.05 },
    },
  },
  knife: {
    url: `${WEAPON_MODELS_BASE_URL}/knife_tactical.glb`,
    targetSpanMeters: 0.34,
    rotation: [-0.28, -0.35, 1.82],
    zCenterOffset: 0.0,
    muzzleHeightFrac: 0.9,
    hipPos: [0.195, -0.155, -0.25],
    hipRot: [0.04, -0.06, 0.04],
    adsPosZ: -0.23,
    adsTopClearance: 0.0,
    adsRot: [0.04, -0.06, 0.04],
    finishes: {
      LightMetal2: { color: 0x767f8a, roughness: 0.22, metalness: 0.92, envMapIntensity: 1.65 },
      LightMetal: { color: 0x454d57, roughness: 0.28, metalness: 0.88, envMapIntensity: 1.5 },
      Black: { color: 0x17191d, roughness: 0.68, metalness: 0.08, envMapIntensity: 1.05 },
      Green: { color: 0x2f3b2a, roughness: 0.66, metalness: 0.06, envMapIntensity: 1.0 },
    },
  },
  he_grenade: {
    url: `${WEAPON_MODELS_BASE_URL}/grenade_frag.glb`,
    targetSpanMeters: 0.145,
    rotation: [0.18, -0.55, 0.14],
    zCenterOffset: 0.0,
    muzzleHeightFrac: 0.5,
    hipPos: [0.18, -0.155, -0.22],
    hipRot: [0.05, -0.1, 0.05],
    adsPosZ: -0.2,
    adsTopClearance: 0.0,
    adsRot: [0.05, -0.08, 0.04],
    finishes: {
      green: { color: 0x3b4933, roughness: 0.58, metalness: 0.18, envMapIntensity: 1.15 },
      gold: { color: 0xb8943a, roughness: 0.34, metalness: 0.82, envMapIntensity: 1.45 },
      grey: { color: 0x464e58, roughness: 0.34, metalness: 0.85, envMapIntensity: 1.45 },
      dark: { color: 0x1c2026, roughness: 0.52, metalness: 0.55, envMapIntensity: 1.25 },
    },
  },
  smoke_grenade: {
    url: `${WEAPON_MODELS_BASE_URL}/grenade_smoke.glb`,
    targetSpanMeters: 0.16,
    rotation: [0.18, -0.55, 0.14],
    zCenterOffset: 0.0,
    muzzleHeightFrac: 0.5,
    hipPos: [0.18, -0.16, -0.22],
    hipRot: [0.05, -0.1, 0.05],
    adsPosZ: -0.2,
    adsTopClearance: 0.0,
    adsRot: [0.05, -0.08, 0.04],
    finishes: {
      green: { color: 0x36424a, roughness: 0.5, metalness: 0.36, envMapIntensity: 1.25 },
      grey: { color: 0x5c6670, roughness: 0.32, metalness: 0.86, envMapIntensity: 1.48 },
      dark: { color: 0x1c2026, roughness: 0.54, metalness: 0.5, envMapIntensity: 1.25 },
    },
  },
};

interface SharedMaterials {
  gunmetal: THREE.MeshStandardMaterial;
  darkSteel: THREE.MeshStandardMaterial;
  brushedSteel: THREE.MeshStandardMaterial;
  chrome: THREE.MeshStandardMaterial;
  polymer: THREE.MeshStandardMaterial;
  polymerLight: THREE.MeshStandardMaterial;
  olive: THREE.MeshStandardMaterial;
  wood: THREE.MeshStandardMaterial;
  brass: THREE.MeshStandardMaterial;
  amberMag: THREE.MeshStandardMaterial;
  opticGlass: THREE.MeshStandardMaterial;
  tritium: THREE.MeshStandardMaterial;
  glove: THREE.MeshStandardMaterial;
  sleeve: THREE.MeshStandardMaterial;
  heStripe: THREE.MeshStandardMaterial;
  smokeStripe: THREE.MeshStandardMaterial;
  bandage: THREE.MeshStandardMaterial;
  bandageCore: THREE.MeshStandardMaterial;
  allTinted: Array<{ mat: THREE.MeshStandardMaterial; baseColor: THREE.Color; baseEmissive: THREE.Color }>;
}

const KNOWN_WEAPONS: Record<string, WeaponId> = {
  lr300: "lr300",
  "lr-300": "lr300",
  m4a1: "m4a1",
  m4: "m4a1",
  g36: "g36",
  ak103: "ak103",
  "ak-103": "ak103",
  hk69: "hk69",
  mp5k: "mp5k",
  ump45: "ump45",
  p90: "p90",
  mac11: "mac11",
  "mac-11": "mac11",
  sr8: "sr8",
  "sr-8": "sr8",
  psg1: "psg1",
  "psg-1": "psg1",
  spas12: "spas12",
  "spas-12": "spas12",
  negev: "negev",
  beretta: "beretta",
  beretta92g: "beretta",
  deagle: "deagle",
  deserteagle: "deagle",
  glock18: "glock18",
  glock: "glock18",
  knife: "knife",
  he: "he_grenade",
  he_grenade: "he_grenade",
  frag: "he_grenade",
  grenade: "he_grenade",
  smoke: "smoke_grenade",
  smoke_grenade: "smoke_grenade",
};

export function normalizeWeaponId(id: string): WeaponId {
  const key = id.trim().toLowerCase().replace(/\s+/g, "_");
  return KNOWN_WEAPONS[key] ?? "lr300";
}

function addBox(
  parent: THREE.Object3D,
  w: number,
  h: number,
  d: number,
  x: number,
  y: number,
  z: number,
  mat: THREE.Material,
  rx = 0,
  ry = 0,
  rz = 0,
): THREE.Mesh {
  const mesh = new THREE.Mesh(new THREE.BoxGeometry(w, h, d), mat);
  mesh.position.set(x, y, z);
  mesh.rotation.set(rx, ry, rz);
  mesh.castShadow = false;
  mesh.receiveShadow = false;
  mesh.frustumCulled = false;
  parent.add(mesh);
  return mesh;
}

function addCyl(
  parent: THREE.Object3D,
  rTop: number,
  rBot: number,
  len: number,
  x: number,
  y: number,
  z: number,
  mat: THREE.Material,
  rx = Math.PI / 2,
  ry = 0,
  rz = 0,
  segs = 12,
): THREE.Mesh {
  const mesh = new THREE.Mesh(new THREE.CylinderGeometry(rTop, rBot, len, segs), mat);
  mesh.position.set(x, y, z);
  mesh.rotation.set(rx, ry, rz);
  mesh.castShadow = false;
  mesh.receiveShadow = false;
  mesh.frustumCulled = false;
  parent.add(mesh);
  return mesh;
}

/**
 * High-craftsmanship procedural PBR First-Person Weapon Viewmodel Rig for all 17 UrT
 * weapons plus HE/Smoke grenades. Mounts directly to `FpsCameraRig.camera` and drives
 * spring recoil, movement sway/powerslide cant, iron-sight ADS lerp, reload drop-tilt,
 * bandage wrap pose, live silencer & laser sight attachments, and dynamic muzzle flash.
 */
export class WeaponViewmodelRig {
  readonly root = new THREE.Group();

  private readonly motionPivot = new THREE.Group();
  private readonly recoilPivot = new THREE.Group();
  private readonly weaponSlot = new THREE.Group();
  private readonly silencerGroup = new THREE.Group();
  private readonly laserGroup = new THREE.Group();
  private readonly laserBeamMesh: THREE.Mesh;
  private readonly laserDotMesh: THREE.Mesh;
  private readonly muzzleFlashGroup = new THREE.Group();
  private readonly muzzleFlashLight: THREE.PointLight;
  private readonly muzzleFlashMat: THREE.MeshBasicMaterial;
  private readonly bandageRig = new THREE.Group();

  private readonly mats: SharedMaterials;
  private readonly weaponCache = new Map<WeaponId, WeaponModelParts>();
  private readonly gltfLoader = new GLTFLoader();
  private readonly glbTemplatePromises = new Map<string, Promise<THREE.Group | null>>();
  private readonly glbTemplates = new Set<THREE.Group>();
  private readonly glbPendingWeapons = new Set<WeaponId>();
  private disposed = false;
  private activeWeaponId: WeaponId = "lr300";
  private activeParts: WeaponModelParts;

  // Dynamic procedural animation state
  private recoilZ = 0;
  private recoilZVel = 0;
  private recoilPitch = 0;
  private recoilPitchVel = 0;
  private recoilYaw = 0;
  private recoilRoll = 0;

  private adsLerp = 0;
  private sprintLerp = 0;
  private slideLerp = 0;
  private reloadLerp = 0;
  private reloadInternalPhase = 0;
  private bandageLerp = 0;
  private bandagePhase = 0;
  private equipLerp = 0;
  private bobPhase = 0;
  private swayX = 0;
  private swayY = 0;
  private meleeTimer = 0;
  private throwTimer = 0;

  private muzzleFlashTimer = 0;
  private muzzleFlashDuration = 0.045;
  private muzzleSilenced = false;
  private hasSilencer = false;
  private tacGoggles = 0;
  private envMap: THREE.Texture | null = null;

  private readonly tmpPos = new THREE.Vector3();
  private readonly tmpVec = new THREE.Vector3();

  constructor(camera: THREE.Camera, initialWeapon: WeaponId = "lr300") {
    this.root.name = "WeaponViewmodelRoot";
    this.mats = this.createSharedMaterials();

    this.root.add(this.motionPivot);
    this.motionPivot.add(this.recoilPivot);
    this.recoilPivot.add(this.weaponSlot);
    this.recoilPivot.add(this.silencerGroup);
    this.recoilPivot.add(this.laserGroup);
    this.recoilPivot.add(this.muzzleFlashGroup);
    this.root.add(this.bandageRig);

    // Build reusable Silencer cylinder attachment
    this.buildSilencerMesh();
    this.silencerGroup.visible = false;

    // Build reusable Laser Sight rail unit + red beam + dot
    const laser = this.buildLaserSightMesh();
    this.laserBeamMesh = laser.beam;
    this.laserDotMesh = laser.dot;
    this.laserGroup.visible = false;

    // Build crossed-star Muzzle Flash + dynamic PointLight
    this.muzzleFlashMat = new THREE.MeshBasicMaterial({
      color: 0xffd27a,
      transparent: true,
      opacity: 0.95,
      blending: THREE.AdditiveBlending,
      depthWrite: false,
      side: THREE.DoubleSide,
    });
    this.buildMuzzleFlashMesh();
    // Mount PointLight permanently visible on camera (NEVER inside a toggled-visibility group)
    // so Three.js WebGPU keeps a constant scene light count and NEVER recompiles WGSL shaders on fire/scope!
    this.muzzleFlashLight = new THREE.PointLight(0xffb85c, 0, 7.5, 2.0);
    this.muzzleFlashLight.position.set(0.12, -0.06, -0.58);
    this.muzzleFlashLight.visible = true;
    this.muzzleFlashGroup.visible = false;

    // Build dedicated procedural Bandage Wrap rig
    this.buildBandageRig();
    this.bandageRig.visible = false;

    // Load initial weapon
    this.activeWeaponId = initialWeapon;
    this.activeParts = this.getOrBuildWeapon(initialWeapon);
    this.weaponSlot.add(this.activeParts.group);
    this.syncAttachmentAnchors();

    camera.add(this.root);
    camera.add(this.muzzleFlashLight);
  }

  getActiveWeaponId(): WeaponId {
    return this.activeWeaponId;
  }

  /** Switches active weapon immediately (with crisp bottom-up draw raise animation). */
  setWeapon(weaponId: WeaponId | string): void {
    const normalized = normalizeWeaponId(weaponId);
    if (normalized === this.activeWeaponId && this.weaponSlot.children.length > 0) {
      return;
    }
    this.weaponSlot.clear();
    this.activeWeaponId = normalized;
    this.activeParts = this.getOrBuildWeapon(normalized);
    this.weaponSlot.add(this.activeParts.group);
    this.syncAttachmentAnchors();
    this.equipLerp = 1.0;
    this.recoilZ = 0;
    this.recoilZVel = 0;
    this.recoilPitch = 0;
    this.recoilPitchVel = 0;
    this.meleeTimer = 0;
    this.throwTimer = 0;
  }

  /**
   * Fires a single shot / slash / grenade throw impulse:
   * drives recoil spring kickback, pitch rise, and dynamic muzzle flash.
   */
  triggerFire(recoilStrength = 1.0): void {
    if (this.activeParts.category === "knife") {
      this.meleeTimer = 0.24;
      return;
    }
    if (this.activeParts.category === "grenade") {
      this.throwTimer = 0.3;
      return;
    }

    const scale = this.activeParts.recoilScale * Math.max(0.3, Math.min(2.5, recoilStrength));
    const adsDamp = 1.0 - this.adsLerp * 0.35;
    this.recoilZVel += 0.52 * scale * adsDamp;
    this.recoilPitchVel += 2.35 * scale * adsDamp;
    this.recoilYaw = (Math.random() - 0.5) * 0.045 * scale * adsDamp;
    this.recoilRoll = (Math.random() - 0.5) * 0.09 * scale * adsDamp;

    // Trigger muzzle flash (reduced & subtle if suppressor is active)
    this.muzzleSilenced = this.hasSilencer && this.activeParts.supportsSilencer;
    this.muzzleFlashDuration = this.muzzleSilenced ? 0.028 : 0.048;
    this.muzzleFlashTimer = this.muzzleFlashDuration;
    this.muzzleFlashGroup.rotation.z = Math.random() * Math.PI * 2;
    const baseScale = this.muzzleSilenced ? 0.38 : 0.85 + Math.random() * 0.35;
    this.muzzleFlashGroup.scale.setScalar(baseScale);
    this.muzzleFlashMat.color.setHex(this.muzzleSilenced ? 0x99bbcc : 0xffd27a);
  }

  /** Updates subtle night-vision green tint on viewmodel materials (procedural + loaded GLBs) when Tac Goggles are active. */
  setTacGoggles(amount: number): void {
    const clamped = Math.max(0, Math.min(1, amount));
    if (Math.abs(clamped - this.tacGoggles) < 1e-4) return;
    this.tacGoggles = clamped;
    this.applyTacGogglesTint(clamped);
  }

  /**
   * Binds the active HDRI / PMREM environment map directly to every viewmodel PBR material so
   * metallic receivers, slides, optics, and barrels gleam at `envMapIntensity = 1.4..1.65` in
   * Three.js WebGPU independently of damped `scene.environmentIntensity` on lightmapped BSP maps.
   */
  setEnvironmentMap(envMap: THREE.Texture | null): void {
    if (this.envMap === envMap) return;
    this.envMap = envMap;
    for (const entry of this.mats.allTinted) {
      entry.mat.envMap = envMap;
      entry.mat.needsUpdate = true;
    }
    for (const parts of this.weaponCache.values()) {
      if (!parts.glbTintedMaterials) continue;
      for (const entry of parts.glbTintedMaterials) {
        entry.mat.envMap = envMap;
        entry.mat.needsUpdate = true;
      }
    }
  }

  private applyTacGogglesTint(clamped: number): void {
    const nvgTint = new THREE.Color(0x28c982);
    for (const entry of this.mats.allTinted) {
      entry.mat.color.copy(entry.baseColor).lerp(nvgTint, clamped * 0.42);
      entry.mat.emissive.copy(entry.baseEmissive).lerp(nvgTint, clamped * 0.12);
    }
    for (const parts of this.weaponCache.values()) {
      if (!parts.glbTintedMaterials) continue;
      for (const entry of parts.glbTintedMaterials) {
        entry.mat.color.copy(entry.baseColor).lerp(nvgTint, clamped * 0.42);
        entry.mat.emissive.copy(entry.baseEmissive).lerp(nvgTint, clamped * 0.12);
      }
    }
  }

  /** Computes the exact world-space barrel muzzle tip (for originating bullet tracers). */
  getMuzzleWorldPosition(target = new THREE.Vector3()): THREE.Vector3 {
    this.root.updateWorldMatrix(true, false);
    this.recoilPivot.updateWorldMatrix(true, false);
    this.tmpPos.copy(this.activeParts.muzzlePos);
    if (this.hasSilencer && this.activeParts.supportsSilencer) {
      this.tmpPos.z -= 0.145;
    }
    return target.copy(this.tmpPos).applyMatrix4(this.recoilPivot.matrixWorld);
  }

  /** Per-frame update for smooth 240Hz procedural weapon animations and attachments. */
  update(state: ViewmodelUpdateState, frameDt: number): void {
    const dt = Math.min(0.05, Math.max(0.001, frameDt));

    if (state.weaponId) {
      this.setWeapon(state.weaponId);
    }

    if (state.tacGoggles !== undefined) {
      this.setTacGoggles(state.tacGoggles);
    }

    // Cleanly hide viewmodel when sniper scope 2D overlay is active
    this.root.visible = !state.isScoped;

    this.hasSilencer = Boolean(state.hasSilencer);
    const showSilencer = this.hasSilencer && this.activeParts.supportsSilencer;
    this.silencerGroup.visible = showSilencer;

    const showLaser = Boolean(state.hasLaserSight) && this.activeParts.supportsLaser && !state.isBandaging;
    this.laserGroup.visible = showLaser;
    if (showLaser) {
      const dist = Math.max(0.35, Math.min(60, state.laserDistanceMeters ?? 14));
      this.laserBeamMesh.scale.set(1, dist, 1);
      this.laserBeamMesh.position.set(0, 0, -dist * 0.5);
      this.laserDotMesh.position.set(0, 0, -dist + 0.02);
    }

    // Keep muzzle flash positioned beyond silencer if attached
    this.muzzleFlashGroup.position.copy(this.activeParts.muzzlePos);
    if (showSilencer) {
      this.muzzleFlashGroup.position.z -= 0.15;
    }

    // 1. ADS, sprint, powerslide, reload, bandage & equip interpolation
    const targetAds =
      state.isReloading || state.isBandaging || this.activeParts.category !== "firearm"
        ? 0
        : state.adsProgress !== undefined
          ? Math.max(0, Math.min(1, state.adsProgress))
          : state.isAds
            ? 1
            : 0;
    this.adsLerp += (targetAds - this.adsLerp) * Math.min(1, 16 * dt);

    const speed = state.horizontalSpeed ?? 0;
    const mode = state.mode ?? 0;
    const targetSprint =
      state.isSprinting && speed > 140 && targetAds < 0.1 && !state.isReloading && !state.isBandaging && mode === 0
        ? 1
        : 0;
    this.sprintLerp += (targetSprint - this.sprintLerp) * Math.min(1, 10 * dt);

    const targetSlide = mode === 2 && !state.isBandaging ? 1 : 0;
    this.slideLerp += (targetSlide - this.slideLerp) * Math.min(1, 12 * dt);

    const targetReload = state.isReloading ? 1 : 0;
    this.reloadLerp += (targetReload - this.reloadLerp) * Math.min(1, 11 * dt);
    if (state.isReloading) {
      this.reloadInternalPhase =
        state.reloadProgress !== undefined
          ? Math.max(0, Math.min(1, state.reloadProgress))
          : (this.reloadInternalPhase + dt * 0.58) % 1;
    } else {
      this.reloadInternalPhase = 0;
    }

    const targetBandage = state.isBandaging ? 1 : 0;
    this.bandageLerp += (targetBandage - this.bandageLerp) * Math.min(1, 9 * dt);
    if (state.isBandaging) {
      this.bandagePhase =
        state.bandageProgress !== undefined ? state.bandageProgress * Math.PI * 6 : this.bandagePhase + dt * 6.5;
    }

    this.equipLerp = Math.max(0, this.equipLerp - dt * 5.2);

    // 2. Movement bob & mouse look inertia sway
    const grounded = mode === 0;
    const speedNorm = Math.min(1.35, speed / 260);
    if (grounded && speed > 20) {
      this.bobPhase += dt * (7.2 + speedNorm * 4.4);
    } else {
      this.bobPhase += dt * 1.4; // subtle idle breathing
    }

    const bobScale = (1 - this.adsLerp * 0.82) * (1 - this.slideLerp * 0.7);
    const bobX = Math.cos(this.bobPhase) * 0.0085 * speedNorm * bobScale;
    const bobY =
      (Math.abs(Math.sin(this.bobPhase)) * 0.0095 * speedNorm + Math.sin(this.bobPhase * 0.5) * 0.0018) * bobScale;

    const rawYawD = state.yawDelta ?? 0;
    const rawPitchD = state.pitchDelta ?? 0;
    const swayMult = 1 - this.adsLerp * 0.75;
    this.swayX += (Math.max(-0.028, Math.min(0.028, -rawYawD * 0.28)) * swayMult - this.swayX) * Math.min(1, 14 * dt);
    this.swayY += (Math.max(-0.022, Math.min(0.022, -rawPitchD * 0.24)) * swayMult - this.swayY) * Math.min(1, 14 * dt);

    // 3. Critically damped recoil spring (capped at 4.8cm kickback so rear stock never clips near=0.03)
    const zStiff = 280;
    const zDamp = 27;
    this.recoilZVel += (-zStiff * this.recoilZ - zDamp * this.recoilZVel) * dt;
    this.recoilZ = Math.max(-0.012, Math.min(0.048, this.recoilZ + this.recoilZVel * dt));

    const pStiff = 220;
    const pDamp = 22;
    this.recoilPitchVel += (-pStiff * this.recoilPitch - pDamp * this.recoilPitchVel) * dt;
    this.recoilPitch = Math.max(-0.08, Math.min(0.32, this.recoilPitch + this.recoilPitchVel * dt));

    this.recoilYaw *= Math.exp(-16 * dt);
    this.recoilRoll *= Math.exp(-16 * dt);

    // 4. Compose weapon hip <-> ADS transform + procedural overlays
    this.tmpVec.lerpVectors(this.activeParts.hipPos, this.activeParts.adsPos, this.adsLerp);
    const baseRx = THREE.MathUtils.lerp(this.activeParts.hipRot.x, this.activeParts.adsRot.x, this.adsLerp);
    const baseRy = THREE.MathUtils.lerp(this.activeParts.hipRot.y, this.activeParts.adsRot.y, this.adsLerp);
    const baseRz = THREE.MathUtils.lerp(this.activeParts.hipRot.z, this.activeParts.adsRot.z, this.adsLerp);

    // Airborne float offset
    const airDropY = mode === 1 ? -0.016 : 0;
    // Equip raise curve
    const equipDrop = this.equipLerp * this.equipLerp;
    // Reload dip & roll
    const reloadWave = Math.sin(this.reloadInternalPhase * Math.PI);
    const reloadDropY = -0.11 * this.reloadLerp * (0.45 + 0.55 * reloadWave);
    const reloadRoll = 0.52 * this.reloadLerp;
    const reloadPitch = -0.26 * this.reloadLerp;

    // Bandage lowers weapon cleanly out of sight
    const bandageDropY = -0.34 * this.bandageLerp;

    // Knife slash & grenade throw arcs
    let meleeX = 0;
    let meleeY = 0;
    let meleeZ = 0;
    let meleeRx = 0;
    let meleeRy = 0;
    let meleeRz = 0;
    if (this.meleeTimer > 0) {
      this.meleeTimer = Math.max(0, this.meleeTimer - dt);
      const t = 1 - this.meleeTimer / 0.24;
      const swing = Math.sin(t * Math.PI);
      meleeX = -0.22 * swing;
      meleeY = -0.06 * swing;
      meleeZ = -0.18 * swing;
      meleeRx = -0.55 * swing;
      meleeRy = 0.95 * swing;
      meleeRz = 0.85 * swing;
    }

    let throwZ = 0;
    let throwY = 0;
    let throwRx = 0;
    if (this.throwTimer > 0) {
      this.throwTimer = Math.max(0, this.throwTimer - dt);
      const t = 1 - this.throwTimer / 0.3;
      const arc = Math.sin(t * Math.PI);
      throwZ = -0.18 * arc;
      throwY = 0.09 * arc;
      throwRx = -0.65 * arc;
    }

    this.motionPivot.position.set(
      this.tmpVec.x + bobX + this.swayX - 0.045 * this.sprintLerp - 0.03 * this.slideLerp + meleeX,
      this.tmpVec.y - bobY + this.swayY + airDropY - 0.042 * this.sprintLerp - 0.048 * this.slideLerp + reloadDropY + bandageDropY - 0.24 * equipDrop + meleeY + throwY,
      this.tmpVec.z + 0.035 * this.sprintLerp + meleeZ + throwZ,
    );

    this.motionPivot.rotation.set(
      baseRx + this.swayY * 1.4 - 0.14 * this.sprintLerp + reloadPitch - 0.55 * equipDrop + meleeRx + throwRx,
      baseRy + this.swayX * 1.8 + 0.42 * this.sprintLerp + 0.14 * this.slideLerp + meleeRy,
      baseRz - this.swayX * 1.6 + 0.26 * this.sprintLerp + 0.34 * this.slideLerp + reloadRoll + meleeRz,
    );

    this.recoilPivot.position.set(0, 0, this.recoilZ);
    this.recoilPivot.rotation.set(this.recoilPitch, this.recoilYaw, this.recoilRoll);

    // Animate magazine drop-and-insert during reload (works on both real GLB magazine nodes & fallback)
    if (this.activeParts.magazineGroup) {
      const restY = this.activeParts.magazineRestY ?? 0;
      const restRx = this.activeParts.magazineRestRotX ?? 0;
      const dropScale = this.activeParts.magazineDropScale ?? 0.14;
      if (this.reloadLerp > 0.02) {
        // Pull down cleanly between 0.15..0.55, snap back in 0.55..0.85
        const p = this.reloadInternalPhase;
        let drop = 0;
        if (p > 0.12 && p < 0.85) {
          const mid = (p - 0.12) / 0.73;
          drop = Math.sin(mid * Math.PI);
        }
        this.activeParts.magazineGroup.position.y = restY - dropScale * drop * this.reloadLerp;
        this.activeParts.magazineGroup.rotation.x = restRx + 0.25 * drop * this.reloadLerp;
      } else {
        this.activeParts.magazineGroup.position.y = restY;
        this.activeParts.magazineGroup.rotation.x = restRx;
      }
    }

    // 5. Update Bandage Wrap rig pose
    this.bandageRig.visible = this.bandageLerp > 0.02;
    if (this.bandageRig.visible) {
      const wrapOrbitX = Math.cos(this.bandagePhase) * 0.052;
      const wrapOrbitY = Math.sin(this.bandagePhase) * 0.032;
      this.bandageRig.position.set(
        wrapOrbitX * 0.5,
        -0.38 + this.bandageLerp * 0.23 + wrapOrbitY * 0.4,
        -0.32,
      );
      this.bandageRig.rotation.set(0.18 + wrapOrbitY * 1.5, 0, -0.22 + wrapOrbitX * 2.2);
    }

    // 6. Update Muzzle Flash decay
    if (this.muzzleFlashTimer > 0) {
      this.muzzleFlashTimer = Math.max(0, this.muzzleFlashTimer - dt);
      const frac = this.muzzleFlashTimer / Math.max(0.001, this.muzzleFlashDuration);
      this.muzzleFlashGroup.visible = true;
      this.muzzleFlashMat.opacity = frac * (this.muzzleSilenced ? 0.4 : 0.95);
      this.muzzleFlashLight.intensity = frac * (this.muzzleSilenced ? 1.2 : 7.5);
    } else {
      this.muzzleFlashGroup.visible = false;
      this.muzzleFlashLight.intensity = 0;
    }
  }

  dispose(): void {
    this.disposed = true;
    this.root.removeFromParent();
    this.muzzleFlashLight.removeFromParent();
    const disposedGeometries = new Set<THREE.BufferGeometry>();
    const disposeGeos = (obj: THREE.Object3D) => {
      obj.traverse((child) => {
        if (child instanceof THREE.Mesh && !disposedGeometries.has(child.geometry)) {
          disposedGeometries.add(child.geometry);
          child.geometry.dispose();
        }
      });
    };
    for (const parts of this.weaponCache.values()) {
      disposeGeos(parts.group);
      if (parts.glbTintedMaterials) {
        for (const entry of parts.glbTintedMaterials) {
          entry.mat.dispose();
        }
      }
    }
    for (const tpl of this.glbTemplates) {
      disposeGeos(tpl);
      tpl.traverse((child) => {
        if (child instanceof THREE.Mesh) {
          const mats = Array.isArray(child.material) ? child.material : [child.material];
          for (const mat of mats) mat.dispose();
        }
      });
    }
    this.glbTemplates.clear();
    this.glbTemplatePromises.clear();
    this.glbPendingWeapons.clear();
    this.weaponCache.clear();
    disposeGeos(this.silencerGroup);
    disposeGeos(this.laserGroup);
    disposeGeos(this.muzzleFlashGroup);
    disposeGeos(this.bandageRig);

    for (const entry of this.mats.allTinted) {
      entry.mat.dispose();
    }
    this.mats.opticGlass.dispose();
    this.mats.tritium.dispose();
    this.mats.amberMag.dispose();
    this.muzzleFlashMat.dispose();
    (this.laserBeamMesh.material as THREE.Material).dispose();
    (this.laserDotMesh.material as THREE.Material).dispose();
  }

  private syncAttachmentAnchors(): void {
    this.silencerGroup.position.copy(this.activeParts.muzzlePos);
    this.laserGroup.position.copy(this.activeParts.laserPos);
    this.muzzleFlashGroup.position.copy(this.activeParts.muzzlePos);
  }

  private createSharedMaterials(): SharedMaterials {
    const allTinted: SharedMaterials["allTinted"] = [];
    const makePbr = (
      hex: number,
      roughness: number,
      metalness: number,
      emissiveHex = 0x000000,
    ): THREE.MeshStandardMaterial => {
      const mat = new THREE.MeshStandardMaterial({
        color: hex,
        roughness,
        metalness,
        emissive: emissiveHex,
        envMap: this.envMap,
        envMapIntensity: metalness >= 0.5 ? 1.45 : 1.05,
      });
      allTinted.push({
        mat,
        baseColor: new THREE.Color(hex),
        baseEmissive: new THREE.Color(emissiveHex),
      });
      return mat;
    };

    const gunmetal = makePbr(0x3a4048, 0.42, 0.78);
    const darkSteel = makePbr(0x23272d, 0.36, 0.85);
    const brushedSteel = makePbr(0x7c8590, 0.24, 0.92);
    const chrome = makePbr(0xcfd6de, 0.16, 0.96);
    const polymer = makePbr(0x222529, 0.72, 0.08);
    const polymerLight = makePbr(0x464b52, 0.65, 0.12);
    const olive = makePbr(0x4b5742, 0.66, 0.08);
    const wood = makePbr(0x6e4629, 0.58, 0.05);
    const brass = makePbr(0xc99c42, 0.28, 0.88);
    const glove = makePbr(0x1c1e22, 0.84, 0.04);
    const sleeve = makePbr(0x2a313a, 0.88, 0.02);
    const heStripe = makePbr(0xe5b82e, 0.45, 0.15);
    const smokeStripe = makePbr(0x42c2e8, 0.45, 0.15);
    const bandage = makePbr(0xebe8df, 0.9, 0.0);
    const bandageCore = makePbr(0xd6d1c4, 0.92, 0.0);

    const amberMag = new THREE.MeshStandardMaterial({
      color: 0x8f6232,
      roughness: 0.28,
      metalness: 0.1,
      transparent: true,
      opacity: 0.72,
    });

    const opticGlass = new THREE.MeshStandardMaterial({
      color: 0x164a46,
      roughness: 0.08,
      metalness: 0.25,
      emissive: 0x0d5c50,
      emissiveIntensity: 0.55,
    });

    const tritium = new THREE.MeshStandardMaterial({
      color: 0x4bff9c,
      roughness: 0.2,
      metalness: 0.1,
      emissive: 0x2cff88,
      emissiveIntensity: 1.6,
    });

    return {
      gunmetal,
      darkSteel,
      brushedSteel,
      chrome,
      polymer,
      polymerLight,
      olive,
      wood,
      brass,
      amberMag,
      opticGlass,
      tritium,
      glove,
      sleeve,
      heStripe,
      smokeStripe,
      bandage,
      bandageCore,
      allTinted,
    };
  }

  private buildSilencerMesh(): void {
    // Sleek ribbed tactical suppressor extending forward along -Z
    addCyl(this.silencerGroup, 0.0155, 0.0155, 0.145, 0, 0, -0.072, this.mats.darkSteel, Math.PI / 2, 0, 0, 14);
    addCyl(this.silencerGroup, 0.017, 0.017, 0.018, 0, 0, -0.012, this.mats.gunmetal, Math.PI / 2, 0, 0, 14);
    addCyl(this.silencerGroup, 0.0165, 0.0165, 0.012, 0, 0, -0.135, this.mats.gunmetal, Math.PI / 2, 0, 0, 14);
  }

  private buildLaserSightMesh(): { beam: THREE.Mesh; dot: THREE.Mesh } {
    // Compact tactical PEQ laser box mounted on rail
    addBox(this.laserGroup, 0.022, 0.02, 0.052, 0.0, 0.0, 0.022, this.mats.darkSteel);
    addCyl(this.laserGroup, 0.0055, 0.0055, 0.012, 0.0, 0.0, -0.005, this.mats.brushedSteel, Math.PI / 2, 0, 0, 10);

    const beamMat = new THREE.MeshBasicMaterial({
      color: 0xff2233,
      transparent: true,
      opacity: 0.42,
      blending: THREE.AdditiveBlending,
      depthWrite: false,
    });
    const beamGeo = new THREE.CylinderGeometry(0.0014, 0.0018, 1.0, 6, 1, true);
    beamGeo.rotateX(Math.PI / 2);
    const beam = new THREE.Mesh(beamGeo, beamMat);
    beam.position.set(0, 0, -0.5);
    beam.castShadow = false;
    beam.receiveShadow = false;
    beam.frustumCulled = false;
    this.laserGroup.add(beam);

    const dotMat = new THREE.MeshBasicMaterial({
      color: 0xff4455,
      transparent: true,
      opacity: 0.95,
      blending: THREE.AdditiveBlending,
      depthWrite: false,
    });
    const dot = new THREE.Mesh(new THREE.SphereGeometry(0.012, 8, 8), dotMat);
    dot.position.set(0, 0, -10);
    dot.castShadow = false;
    dot.receiveShadow = false;
    dot.frustumCulled = false;
    this.laserGroup.add(dot);

    return { beam, dot };
  }

  private buildMuzzleFlashMesh(): void {
    // Crossed glowing flash fins + forward flame cone for snappy volumetric muzzle flash
    const finGeo = new THREE.PlaneGeometry(0.11, 0.032);
    for (let i = 0; i < 3; i++) {
      const fin = new THREE.Mesh(finGeo, this.muzzleFlashMat);
      fin.rotation.z = (i * Math.PI) / 3;
      fin.position.z = -0.025;
      fin.castShadow = false;
      fin.receiveShadow = false;
      fin.frustumCulled = false;
      this.muzzleFlashGroup.add(fin);
    }
    const core = new THREE.Mesh(new THREE.ConeGeometry(0.024, 0.13, 6), this.muzzleFlashMat);
    core.rotation.x = -Math.PI / 2;
    core.position.z = -0.065;
    core.castShadow = false;
    core.receiveShadow = false;
    core.frustumCulled = false;
    this.muzzleFlashGroup.add(core);
  }

  private buildBandageRig(): void {
    // Left forearm being wrapped + right gloved hand unrolling sterile field gauze
    addCyl(this.bandageRig, 0.034, 0.04, 0.24, -0.08, -0.04, 0.06, this.mats.sleeve, 0.25, 0.3, -1.15, 10);
    addCyl(this.bandageRig, 0.037, 0.037, 0.095, -0.01, -0.01, 0.01, this.mats.bandage, 0.25, 0.3, -1.15, 12);
    // Gauze roll in right hand
    addCyl(this.bandageRig, 0.024, 0.024, 0.056, 0.065, 0.02, -0.01, this.mats.bandage, 0, 0, 0.3, 12);
    addCyl(this.bandageRig, 0.012, 0.012, 0.058, 0.065, 0.02, -0.01, this.mats.bandageCore, 0, 0, 0.3, 10);
    addBox(this.bandageRig, 0.055, 0.008, 0.048, 0.03, 0.012, 0.0, this.mats.bandage, 0, 0.2, 0.18);
    addBox(this.bandageRig, 0.048, 0.052, 0.058, 0.092, -0.015, 0.02, this.mats.glove, 0.15, -0.2, 0.15);
  }

  private getOrBuildWeapon(id: WeaponId): WeaponModelParts {
    const cached = this.weaponCache.get(id);
    if (cached) {
      if (!cached.glbLoaded && !this.glbPendingWeapons.has(id)) {
        void this.upgradeWeaponWithGlb(id, cached);
      }
      return cached;
    }
    // Instant 0ms fallback while the real sculpted CC0 .glb streams in (<15ms from /models/weapons/)
    const built = this.buildWeaponBlueprint(id);
    this.weaponCache.set(id, built);
    void this.upgradeWeaponWithGlb(id, built);
    return built;
  }

  private loadGlbTemplate(url: string): Promise<THREE.Group | null> {
    const existing = this.glbTemplatePromises.get(url);
    if (existing) return existing;

    // Skip network load cleanly in non-browser headless environments
    if (typeof window === "undefined" || typeof fetch === "undefined") {
      const resolved = Promise.resolve(null);
      this.glbTemplatePromises.set(url, resolved);
      return resolved;
    }

    const promise = this.gltfLoader
      .loadAsync(url)
      .then((gltf) => {
        if (this.disposed) {
          gltf.scene.traverse((child) => {
            if (child instanceof THREE.Mesh) {
              child.geometry.dispose();
              const mats = Array.isArray(child.material) ? child.material : [child.material];
              for (const m of mats) m.dispose();
            }
          });
          return null;
        }
        this.glbTemplates.add(gltf.scene);
        return gltf.scene;
      })
      .catch(() => null);

    this.glbTemplatePromises.set(url, promise);
    return promise;
  }

  private async upgradeWeaponWithGlb(id: WeaponId, parts: WeaponModelParts): Promise<void> {
    if (parts.glbLoaded || this.glbPendingWeapons.has(id)) return;
    const spec = WEAPON_GLB_SPECS[id];
    if (!spec) return;

    this.glbPendingWeapons.add(id);
    try {
      const template = await this.loadGlbTemplate(spec.url);
      if (!template || this.disposed) return;

      const modelClone = template.clone(true);
      const glbTinted: NonNullable<WeaponModelParts["glbTintedMaterials"]> = [];
      let foundMagazineNode: THREE.Object3D | undefined;

      // Apply realistic brushed gunmetal/steel & polymer PBR finishes (reacting crisply to HDRI IBL)
      modelClone.traverse((child) => {
        if (!foundMagazineNode && /mag/i.test(child.name)) {
          foundMagazineNode = child;
        }
        if (!(child instanceof THREE.Mesh)) return;
        child.castShadow = false;
        child.receiveShadow = false;
        child.frustumCulled = false;

        const applyFinish = (orig: THREE.Material): THREE.Material => {
          const clonedMat = orig.clone();
          if (clonedMat instanceof THREE.MeshStandardMaterial) {
            // Support both named glTF materials (Kenney) and named mesh nodes (Quaternius q-guns50)
            const finish =
              (orig.name ? spec.finishes[orig.name] : undefined) ??
              spec.finishes[child.name] ??
              spec.finishes[child.parent?.name ?? ""];
            if (finish) {
              clonedMat.color.setHex(finish.color);
              clonedMat.roughness = finish.roughness;
              clonedMat.metalness = finish.metalness;
              clonedMat.envMapIntensity = finish.envMapIntensity ?? 1.45;
              if (finish.emissive !== undefined) {
                clonedMat.emissive.setHex(finish.emissive);
              }
            } else {
              // Ensure even unmapped sub-materials stay dark parkerized gunmetal (never raw white)
              clonedMat.color.setHex(0x22262b);
              clonedMat.roughness = 0.36;
              clonedMat.metalness = 0.84;
              clonedMat.envMapIntensity = 1.4;
            }
            clonedMat.envMap = this.envMap;
            clonedMat.needsUpdate = true;
            glbTinted.push({
              mat: clonedMat,
              baseColor: clonedMat.color.clone(),
              baseEmissive: clonedMat.emissive.clone(),
            });
          }
          return clonedMat;
        };

        child.material = Array.isArray(child.material)
          ? child.material.map(applyFinish)
          : applyFinish(child.material);
      });

      // Orient model (+X muzzle -> -Z forward, +Y top rail -> +Y up) and compute exact bounding box
      const orientPivot = new THREE.Group();
      orientPivot.name = `GlbWeapon_${id}`;
      const inner = new THREE.Group();
      inner.rotation.set(spec.rotation[0], spec.rotation[1], spec.rotation[2]);
      inner.add(modelClone);
      orientPivot.add(inner);
      orientPivot.updateMatrixWorld(true);

      const rawBox = new THREE.Box3().setFromObject(orientPivot);
      const rawSize = rawBox.getSize(new THREE.Vector3());
      const primarySpan =
        parts.category === "firearm"
          ? Math.max(1e-4, rawSize.z)
          : Math.max(1e-4, Math.max(rawSize.x, rawSize.y, rawSize.z));
      const uniformScale = spec.targetSpanMeters / primarySpan;
      const sx = uniformScale * (spec.aspectScale?.[0] ?? 1);
      const sy = uniformScale * (spec.aspectScale?.[1] ?? 1);
      const sz = uniformScale * (spec.aspectScale?.[2] ?? 1);
      orientPivot.scale.set(sx, sy, sz);
      orientPivot.updateMatrixWorld(true);

      // Center cleanly in X/Y and shift Z so receiver & barrel sit cleanly in lower-right foreground
      // with stock exiting off the bottom-right shoulder and zero camera near-plane clipping!
      const scaledBox = new THREE.Box3().setFromObject(orientPivot);
      const scaledCenter = scaledBox.getCenter(new THREE.Vector3());
      orientPivot.position.set(
        -scaledCenter.x,
        -scaledCenter.y + (parts.category === "firearm" ? 0.015 : 0.02),
        -scaledCenter.z + spec.zCenterOffset,
      );
      orientPivot.updateMatrixWorld(true);

      const finalBox = new THREE.Box3().setFromObject(orientPivot);
      const finalSize = finalBox.getSize(new THREE.Vector3());

      // Dispose temporary procedural fallback geometries before mounting the real sculpted GLB
      const fallbackGeos = new Set<THREE.BufferGeometry>();
      parts.group.traverse((child) => {
        if (child instanceof THREE.Mesh) {
          fallbackGeos.add(child.geometry);
        }
      });
      parts.group.clear();
      for (const g of fallbackGeos) g.dispose();

      parts.group.add(orientPivot);

      // Apply mathematically & visually calibrated hip/ADS poses for this GLB weapon
      parts.hipPos.set(spec.hipPos[0], spec.hipPos[1], spec.hipPos[2]);
      parts.hipRot.set(spec.hipRot[0], spec.hipRot[1], spec.hipRot[2]);
      if (spec.adsRot) {
        parts.adsRot.set(spec.adsRot[0], spec.adsRot[1], spec.adsRot[2]);
      } else {
        parts.adsRot.set(0, 0, 0);
      }

      // Compute exact muzzle flash, silencer, laser rail, and ADS iron-sight alignment from real GLB bounds
      if (parts.category === "firearm") {
        const muzzleY = THREE.MathUtils.lerp(finalBox.min.y, finalBox.max.y, spec.muzzleHeightFrac);
        parts.muzzlePos.set(0, muzzleY, finalBox.min.z - 0.008);
        parts.laserPos.set(
          Math.max(0.022, finalSize.x * 0.52 + 0.008),
          muzzleY - 0.006,
          finalBox.min.z + finalSize.z * 0.32,
        );
        // Align top rail/sights dead-center on camera crosshair during ADS with zero near-plane clip
        parts.adsPos.set(0, -(finalBox.max.y - spec.adsTopClearance), spec.adsPosZ);
      } else {
        parts.adsPos.set(spec.hipPos[0] - 0.03, spec.hipPos[1] + 0.015, spec.adsPosZ);
      }

      // Hook up real sculpted GLB magazine mesh for reload drop-and-insert animation!
      if (foundMagazineNode) {
        parts.magazineGroup = foundMagazineNode;
        parts.magazineRestY = foundMagazineNode.position.y;
        parts.magazineRestRotX = foundMagazineNode.rotation.x;
        parts.magazineDropScale = 0.14 / Math.max(0.01, sy);
      } else {
        parts.magazineGroup = undefined;
      }

      parts.glbTintedMaterials = glbTinted;
      parts.glbLoaded = true;

      if (this.tacGoggles > 1e-4) {
        this.applyTacGogglesTint(this.tacGoggles);
      }
      if (this.activeWeaponId === id) {
        this.syncAttachmentAnchors();
      }
    } finally {
      this.glbPendingWeapons.delete(id);
    }
  }

  private buildWeaponBlueprint(id: WeaponId): WeaponModelParts {
    const m = this.mats;
    const g = new THREE.Group();
    g.name = `Weapon_${id}`;
    const mag = new THREE.Group();
    g.add(mag);

    switch (id) {
      case "lr300": {
        // Z-M Weapons LR-300 ML: folding stock, ventilated handguard, raised AR rail + sights
        addBox(g, 0.04, 0.062, 0.22, 0, 0.006, 0.02, m.gunmetal);
        addBox(g, 0.036, 0.028, 0.09, 0, 0.022, 0.15, m.darkSteel); // folding hinge
        addBox(g, 0.026, 0.072, 0.034, 0, -0.055, 0.088, m.polymer, 0.24); // grip
        // Perforated ventilated aluminum handguard
        addBox(g, 0.044, 0.05, 0.21, 0, 0.012, -0.185, m.darkSteel);
        for (let i = 0; i < 4; i++) {
          addBox(g, 0.047, 0.012, 0.024, 0, 0.014, -0.12 - i * 0.042, m.brushedSteel);
        }
        // Top picatinny rail & compact holo/iron sight bridge
        addBox(g, 0.024, 0.014, 0.34, 0, 0.044, -0.08, m.darkSteel);
        addBox(g, 0.026, 0.034, 0.028, 0, 0.064, 0.06, m.darkSteel); // rear sight hood
        addBox(g, 0.005, 0.005, 0.005, -0.008, 0.068, 0.074, m.tritium);
        addBox(g, 0.005, 0.005, 0.005, 0.008, 0.068, 0.074, m.tritium);
        addBox(g, 0.008, 0.038, 0.018, 0, 0.062, -0.27, m.darkSteel); // triangular front post
        addBox(g, 0.004, 0.005, 0.004, 0, 0.078, -0.27, m.tritium);
        // Barrel + flash hider
        addCyl(g, 0.0095, 0.0105, 0.2, 0, 0.016, -0.34, m.brushedSteel);
        addCyl(g, 0.013, 0.012, 0.036, 0, 0.016, -0.44, m.darkSteel);
        // Curved STANAG 5.56 mag
        addBox(mag, 0.024, 0.115, 0.056, 0, -0.078, -0.035, m.gunmetal, -0.14);
        return {
          group: g,
          magazineGroup: mag,
          hipPos: new THREE.Vector3(0.2, -0.215, -0.27),
          hipRot: new THREE.Euler(0.015, 0.072, -0.02),
          adsPos: new THREE.Vector3(0.0, -0.074, -0.36),
          adsRot: new THREE.Euler(0, 0, 0),
          muzzlePos: new THREE.Vector3(0, 0.016, -0.46),
          laserPos: new THREE.Vector3(0.032, 0.014, -0.22),
          supportsSilencer: true,
          supportsLaser: true,
          category: "firearm",
          recoilScale: 1.0,
        };
      }

      case "m4a1": {
        // Colt M4A1 Carbine: circular ribbed handguard + iconic carry handle
        addBox(g, 0.038, 0.06, 0.21, 0, 0.006, 0.02, m.darkSteel);
        addCyl(g, 0.016, 0.016, 0.13, 0, 0.012, 0.17, m.polymer); // buffer tube
        addBox(g, 0.026, 0.072, 0.034, 0, -0.055, 0.088, m.polymer, 0.24);
        // Classic ribbed circular M4 carbine handguard
        addCyl(g, 0.026, 0.026, 0.2, 0, 0.012, -0.18, m.polymer, Math.PI / 2, 0, 0, 12);
        for (let i = 0; i < 6; i++) {
          addCyl(g, 0.0285, 0.0285, 0.009, 0, 0.012, -0.105 - i * 0.03, m.polymerLight, Math.PI / 2, 0, 0, 12);
        }
        // Iconic detachable M4 carry handle
        addBox(g, 0.022, 0.014, 0.16, 0, 0.068, 0.01, m.darkSteel);
        addBox(g, 0.022, 0.032, 0.024, 0, 0.052, 0.078, m.darkSteel);
        addBox(g, 0.022, 0.032, 0.024, 0, 0.052, -0.058, m.darkSteel);
        addBox(g, 0.005, 0.005, 0.005, -0.007, 0.068, 0.092, m.tritium);
        addBox(g, 0.005, 0.005, 0.005, 0.007, 0.068, 0.092, m.tritium);
        // Classic A2 front sight tower & stepped barrel
        addBox(g, 0.01, 0.044, 0.024, 0, 0.048, -0.295, m.darkSteel);
        addBox(g, 0.004, 0.005, 0.004, 0, 0.071, -0.295, m.tritium);
        addCyl(g, 0.009, 0.01, 0.22, 0, 0.014, -0.35, m.darkSteel);
        addCyl(g, 0.0125, 0.0125, 0.038, 0, 0.014, -0.455, m.gunmetal);
        addBox(mag, 0.024, 0.115, 0.055, 0, -0.078, -0.035, m.gunmetal, -0.14);
        return {
          group: g,
          magazineGroup: mag,
          hipPos: new THREE.Vector3(0.2, -0.21, -0.27),
          hipRot: new THREE.Euler(0.015, 0.072, -0.02),
          adsPos: new THREE.Vector3(0.0, -0.074, -0.36),
          adsRot: new THREE.Euler(0, 0, 0),
          muzzlePos: new THREE.Vector3(0, 0.014, -0.475),
          laserPos: new THREE.Vector3(0.032, 0.012, -0.21),
          supportsSilencer: true,
          supportsLaser: true,
          category: "firearm",
          recoilScale: 0.96,
        };
      }

      case "g36": {
        // H&K G36: full-length raised carry-handle optic bridge with integrated scope
        addBox(g, 0.044, 0.068, 0.26, 0, 0.004, -0.01, m.polymer);
        addBox(g, 0.046, 0.058, 0.22, 0, 0.008, -0.23, m.polymer);
        for (let i = 0; i < 3; i++) {
          addBox(g, 0.049, 0.01, 0.036, 0, 0.012, -0.17 - i * 0.055, m.darkSteel);
        }
        addBox(g, 0.028, 0.074, 0.036, 0, -0.058, 0.088, m.polymer, 0.22);
        // Iconic elevated full-length carry-handle + built-in scope tube
        addBox(g, 0.024, 0.015, 0.34, 0, 0.078, -0.06, m.polymerLight);
        addBox(g, 0.024, 0.04, 0.028, 0, 0.056, 0.095, m.polymerLight);
        addBox(g, 0.024, 0.04, 0.028, 0, 0.056, -0.21, m.polymerLight);
        addCyl(g, 0.018, 0.016, 0.14, 0, 0.064, 0.02, m.darkSteel);
        addCyl(g, 0.014, 0.014, 0.006, 0, 0.064, 0.091, m.opticGlass);
        // Barrel + prong hider
        addCyl(g, 0.0095, 0.01, 0.16, 0, 0.014, -0.39, m.darkSteel);
        addCyl(g, 0.013, 0.012, 0.035, 0, 0.014, -0.47, m.gunmetal);
        // Smoked translucent G36 mag
        addBox(mag, 0.028, 0.12, 0.06, 0, -0.082, -0.045, m.polymerLight, -0.1);
        addBox(mag, 0.022, 0.07, 0.042, 0, -0.075, -0.045, m.brass, -0.1);
        return {
          group: g,
          magazineGroup: mag,
          hipPos: new THREE.Vector3(0.21, -0.24, -0.27),
          hipRot: new THREE.Euler(0.015, 0.072, -0.02),
          adsPos: new THREE.Vector3(0.0, -0.072, -0.38),
          adsRot: new THREE.Euler(0, 0, 0),
          muzzlePos: new THREE.Vector3(0, 0.014, -0.49),
          laserPos: new THREE.Vector3(0.032, 0.01, -0.25),
          supportsSilencer: true,
          supportsLaser: true,
          category: "firearm",
          recoilScale: 0.92,
        };
      }

      case "ak103": {
        // Kalashnikov AK-103: banana mag, upper gas tube, slanted brake, classic wood/polymer forend
        addBox(g, 0.04, 0.062, 0.24, 0, 0.004, 0.02, m.darkSteel);
        addBox(g, 0.036, 0.018, 0.21, 0, 0.038, 0.025, m.gunmetal); // dust cover
        addBox(g, 0.026, 0.075, 0.034, 0, -0.056, 0.1, m.polymer, 0.26);
        // Classic AK handguard (dark plum/walnut tactical furniture)
        addBox(g, 0.042, 0.046, 0.17, 0, 0.006, -0.175, m.wood);
        addCyl(g, 0.012, 0.012, 0.16, 0, 0.036, -0.19, m.darkSteel); // iconic upper gas tube
        addBox(g, 0.016, 0.036, 0.022, 0, 0.024, -0.275, m.darkSteel); // gas block
        // Exposed AK barrel + hooded front sight + slanted muzzle brake
        addCyl(g, 0.0095, 0.01, 0.24, 0, 0.01, -0.34, m.darkSteel);
        addCyl(g, 0.012, 0.012, 0.038, 0, 0.01, -0.455, m.gunmetal, Math.PI / 2, 0, 0.18);
        addBox(g, 0.016, 0.038, 0.016, 0, 0.038, -0.425, m.darkSteel);
        addBox(g, 0.004, 0.005, 0.004, 0, 0.056, -0.425, m.tritium);
        addBox(g, 0.024, 0.012, 0.036, 0, 0.05, -0.08, m.gunmetal); // rear tangent sight
        addBox(g, 0.005, 0.005, 0.004, -0.008, 0.054, -0.062, m.tritium);
        addBox(g, 0.005, 0.005, 0.004, 0.008, 0.054, -0.062, m.tritium);
        // Unmistakable curved AK banana mag (2 angled segments)
        addBox(mag, 0.026, 0.075, 0.056, 0, -0.055, -0.045, m.polymer, -0.18);
        addBox(mag, 0.025, 0.085, 0.054, 0, -0.12, -0.072, m.polymer, -0.42);
        return {
          group: g,
          magazineGroup: mag,
          hipPos: new THREE.Vector3(0.2, -0.21, -0.27),
          hipRot: new THREE.Euler(0.015, 0.072, -0.02),
          adsPos: new THREE.Vector3(0.0, -0.06, -0.38),
          adsRot: new THREE.Euler(0, 0, 0),
          muzzlePos: new THREE.Vector3(0, 0.01, -0.475),
          laserPos: new THREE.Vector3(0.03, 0.008, -0.2),
          supportsSilencer: true,
          supportsLaser: true,
          category: "firearm",
          recoilScale: 1.28,
        };
      }

      case "hk69": {
        // H&K HK69A1 40mm Grenade Launcher: wide stubby 40mm tube + flip-up ladder sight
        addBox(g, 0.052, 0.068, 0.16, 0, -0.005, 0.04, m.polymer);
        addBox(g, 0.028, 0.075, 0.038, 0, -0.064, 0.082, m.polymer, 0.22);
        // Heavy 40mm cylindrical launcher tube
        addCyl(g, 0.029, 0.029, 0.3, 0, 0.022, -0.14, m.gunmetal, Math.PI / 2, 0, 0, 16);
        addCyl(g, 0.022, 0.022, 0.02, 0, 0.022, -0.292, m.darkSteel, Math.PI / 2, 0, 0, 14); // bore rim
        // Ribbed under-barrel forend
        addBox(g, 0.042, 0.026, 0.15, 0, -0.016, -0.16, m.polymerLight);
        // Iconic elevated ladder rangefinder leaf sight
        addBox(g, 0.004, 0.065, 0.008, -0.014, 0.08, -0.12, m.brushedSteel);
        addBox(g, 0.004, 0.065, 0.008, 0.014, 0.08, -0.12, m.brushedSteel);
        for (let i = 0; i < 4; i++) {
          addBox(g, 0.028, 0.004, 0.006, 0, 0.06 + i * 0.014, -0.12, m.tritium);
        }
        // Retractable stock wire struts
        addCyl(g, 0.005, 0.005, 0.16, -0.026, 0.01, 0.14, m.brushedSteel);
        addCyl(g, 0.005, 0.005, 0.16, 0.026, 0.01, 0.14, m.brushedSteel);
        return {
          group: g,
          hipPos: new THREE.Vector3(0.2, -0.215, -0.27),
          hipRot: new THREE.Euler(0.018, 0.068, -0.02),
          adsPos: new THREE.Vector3(0.0, -0.082, -0.36),
          adsRot: new THREE.Euler(0, 0, 0),
          muzzlePos: new THREE.Vector3(0, 0.022, -0.3),
          laserPos: new THREE.Vector3(0.036, 0.01, -0.16),
          supportsSilencer: false,
          supportsLaser: false,
          category: "firearm",
          recoilScale: 1.8,
        };
      }

      case "mp5k": {
        // H&K MP5K: compact stubby SMG, vertical k-foregrip, curved 9mm mag, drum sight
        addBox(g, 0.038, 0.056, 0.22, 0, 0.005, -0.02, m.darkSteel);
        addCyl(g, 0.012, 0.012, 0.16, 0, 0.038, -0.09, m.gunmetal); // upper cocking tube
        addBox(g, 0.026, 0.068, 0.034, 0, -0.052, 0.062, m.polymer, 0.22);
        // Iconic MP5K vertical foregrip!
        addBox(g, 0.04, 0.032, 0.095, 0, -0.01, -0.145, m.polymer);
        addCyl(g, 0.013, 0.012, 0.082, 0, -0.055, -0.165, m.polymer, 0.08, 0, 0, 10);
        // Short stubby muzzle & hooded ring front sight + rear diopter drum
        addCyl(g, 0.01, 0.01, 0.045, 0, 0.014, -0.205, m.brushedSteel);
        addCyl(g, 0.012, 0.012, 0.016, 0, 0.05, -0.185, m.darkSteel);
        addBox(g, 0.004, 0.005, 0.004, 0, 0.054, -0.185, m.tritium);
        addCyl(g, 0.011, 0.011, 0.018, 0, 0.044, 0.055, m.gunmetal, 0, 0, 0, 10);
        // Curved slim 9mm mag
        addBox(mag, 0.019, 0.12, 0.034, 0, -0.078, -0.058, m.darkSteel, -0.18);
        return {
          group: g,
          magazineGroup: mag,
          hipPos: new THREE.Vector3(0.195, -0.22, -0.26),
          hipRot: new THREE.Euler(0.015, 0.078, -0.02),
          adsPos: new THREE.Vector3(0.0, -0.056, -0.35),
          adsRot: new THREE.Euler(0, 0, 0),
          muzzlePos: new THREE.Vector3(0, 0.014, -0.23),
          laserPos: new THREE.Vector3(0.028, 0.01, -0.14),
          supportsSilencer: true,
          supportsLaser: true,
          category: "firearm",
          recoilScale: 0.72,
        };
      }

      case "ump45": {
        // H&K UMP45: blocky modern polymer receiver + long straight .45 stick magazine
        addBox(g, 0.044, 0.068, 0.28, 0, 0.006, -0.04, m.polymer);
        addBox(g, 0.026, 0.012, 0.25, 0, 0.044, -0.04, m.darkSteel); // top rail
        addBox(g, 0.048, 0.014, 0.11, 0, 0.006, -0.14, m.darkSteel); // side rails
        addBox(g, 0.028, 0.072, 0.036, 0, -0.056, 0.075, m.polymer, 0.2);
        // Stubby flanged barrel
        addCyl(g, 0.011, 0.011, 0.085, 0, 0.012, -0.22, m.darkSteel);
        // Boxy polymer sights + tritium dots
        addBox(g, 0.02, 0.02, 0.018, 0, 0.056, 0.07, m.polymerLight);
        addBox(g, 0.004, 0.004, 0.004, -0.006, 0.06, 0.08, m.tritium);
        addBox(g, 0.004, 0.004, 0.004, 0.006, 0.06, 0.08, m.tritium);
        addBox(g, 0.014, 0.022, 0.014, 0, 0.056, -0.175, m.polymerLight);
        addBox(g, 0.004, 0.004, 0.004, 0, 0.062, -0.175, m.tritium);
        // Long straight vertical .45 ACP stick magazine
        addBox(mag, 0.023, 0.155, 0.038, 0, -0.098, -0.055, m.polymerLight, -0.04);
        return {
          group: g,
          magazineGroup: mag,
          hipPos: new THREE.Vector3(0.2, -0.22, -0.26),
          hipRot: new THREE.Euler(0.015, 0.075, -0.02),
          adsPos: new THREE.Vector3(0.0, -0.062, -0.36),
          adsRot: new THREE.Euler(0, 0, 0),
          muzzlePos: new THREE.Vector3(0, 0.012, -0.265),
          laserPos: new THREE.Vector3(0.032, 0.008, -0.15),
          supportsSilencer: true,
          supportsLaser: true,
          category: "firearm",
          recoilScale: 0.92,
        };
      }

      case "p90": {
        // FN P90: unmistakable bullpup sloped thumbhole body + top translucent horizontal 50rd mag
        addBox(g, 0.048, 0.082, 0.32, 0, -0.015, 0.01, m.polymer);
        addBox(g, 0.044, 0.064, 0.1, 0, -0.024, -0.16, m.polymer, 0.32); // sloped front nose
        addBox(g, 0.036, 0.045, 0.085, 0, -0.068, 0.055, m.polymerLight); // bullpup lower stock frame
        // Iconic top horizontal translucent 50-round magazine + brass rounds inside!
        addBox(mag, 0.042, 0.026, 0.24, 0, 0.038, -0.02, m.amberMag);
        for (let i = 0; i < 6; i++) {
          addBox(mag, 0.034, 0.012, 0.016, 0, 0.037, 0.075 - i * 0.034, m.brass);
        }
        // Integrated futuristic reflex sight bridge
        addBox(g, 0.032, 0.044, 0.075, 0, 0.068, -0.135, m.darkSteel);
        addBox(g, 0.022, 0.022, 0.01, 0, 0.072, -0.105, m.opticGlass);
        addBox(g, 0.004, 0.004, 0.004, 0, 0.072, -0.112, m.tritium);
        // Short recessed flash hider
        addCyl(g, 0.011, 0.011, 0.05, 0, 0.006, -0.225, m.brushedSteel);
        return {
          group: g,
          magazineGroup: mag,
          hipPos: new THREE.Vector3(0.195, -0.215, -0.26),
          hipRot: new THREE.Euler(0.015, 0.075, -0.02),
          adsPos: new THREE.Vector3(0.0, -0.074, -0.35),
          adsRot: new THREE.Euler(0, 0, 0),
          muzzlePos: new THREE.Vector3(0, 0.006, -0.255),
          laserPos: new THREE.Vector3(0.03, 0.01, -0.16),
          supportsSilencer: true,
          supportsLaser: true,
          category: "firearm",
          recoilScale: 0.7,
        };
      }

      case "mac11": {
        // Ingram MAC-11: compact boxy sheet-metal submachine pistol + grip-fed stick mag
        addBox(g, 0.036, 0.05, 0.175, 0, 0.014, -0.015, m.darkSteel);
        addCyl(g, 0.008, 0.008, 0.016, 0, 0.046, -0.03, m.brushedSteel, 0, 0, 0, 10); // top charging knob
        addBox(g, 0.026, 0.072, 0.038, 0, -0.044, 0.018, m.polymer, 0.08); // vertical grip housing
        // Long stick mag protruding out the bottom of grip
        addBox(mag, 0.02, 0.13, 0.03, 0, -0.115, 0.022, m.gunmetal, 0.08);
        // Short threaded barrel
        addCyl(g, 0.01, 0.01, 0.065, 0, 0.016, -0.13, m.brushedSteel);
        // Minimal stamped sights + tritium
        addBox(g, 0.004, 0.004, 0.004, -0.006, 0.044, 0.068, m.tritium);
        addBox(g, 0.004, 0.004, 0.004, 0.006, 0.044, 0.068, m.tritium);
        addBox(g, 0.004, 0.005, 0.004, 0, 0.045, -0.095, m.tritium);
        return {
          group: g,
          magazineGroup: mag,
          hipPos: new THREE.Vector3(0.18, -0.19, -0.26),
          hipRot: new THREE.Euler(0.018, 0.085, -0.02),
          adsPos: new THREE.Vector3(0.0, -0.046, -0.31),
          adsRot: new THREE.Euler(0, 0, 0),
          muzzlePos: new THREE.Vector3(0, 0.016, -0.165),
          laserPos: new THREE.Vector3(0.024, 0.01, -0.08),
          supportsSilencer: true,
          supportsLaser: true,
          category: "firearm",
          recoilScale: 0.78,
        };
      }

      case "sr8": {
        // Remington SR-8 Bolt-Action Sniper: olive fiberglass chassis, big telescopic scope, bolt handle, fluted barrel
        addBox(g, 0.044, 0.056, 0.34, 0, -0.006, -0.02, m.olive);
        addBox(g, 0.04, 0.046, 0.14, 0, 0.006, 0.18, m.olive); // raised cheek rest
        addBox(g, 0.028, 0.068, 0.036, 0, -0.054, 0.09, m.olive, 0.25);
        addBox(g, 0.034, 0.036, 0.16, 0, 0.028, 0.01, m.darkSteel); // steel bolt action
        // Iconic right-side stainless bolt handle!
        addCyl(g, 0.005, 0.005, 0.045, 0.034, 0.026, 0.055, m.chrome, 0, 0, Math.PI / 2, 8);
        addCyl(g, 0.009, 0.009, 0.014, 0.056, 0.018, 0.055, m.chrome, 0, 0, 0, 10);
        // Long heavy free-floating sniper barrel + ported brake
        addCyl(g, 0.011, 0.013, 0.38, 0, 0.026, -0.34, m.darkSteel);
        addBox(g, 0.022, 0.02, 0.048, 0, 0.026, -0.545, m.gunmetal);
        // Large telescopic sniper scope on elevated dual rings
        addBox(g, 0.016, 0.032, 0.014, 0, 0.056, 0.04, m.darkSteel);
        addBox(g, 0.016, 0.032, 0.014, 0, 0.056, -0.08, m.darkSteel);
        addCyl(g, 0.015, 0.015, 0.24, 0, 0.076, -0.02, m.darkSteel, Math.PI / 2, 0, 0, 14);
        addCyl(g, 0.023, 0.016, 0.085, 0, 0.076, -0.155, m.darkSteel, Math.PI / 2, 0, 0, 14); // objective bell
        addCyl(g, 0.021, 0.017, 0.055, 0, 0.076, 0.095, m.gunmetal, Math.PI / 2, 0, 0, 14); // ocular bell
        addCyl(g, 0.018, 0.018, 0.006, 0, 0.076, 0.123, m.opticGlass, Math.PI / 2, 0, 0, 14);
        addCyl(g, 0.008, 0.008, 0.014, 0, 0.096, -0.02, m.gunmetal, 0, 0, 0, 10); // elevation turret
        // Folded front bipod nubs
        addCyl(g, 0.006, 0.006, 0.11, -0.026, -0.024, -0.25, m.darkSteel);
        addCyl(g, 0.006, 0.006, 0.11, 0.026, -0.024, -0.25, m.darkSteel);
        // Flush box magazine
        addBox(mag, 0.026, 0.055, 0.072, 0, -0.05, -0.03, m.darkSteel);
        return {
          group: g,
          magazineGroup: mag,
          hipPos: new THREE.Vector3(0.205, -0.215, -0.28),
          hipRot: new THREE.Euler(0.015, 0.065, -0.018),
          adsPos: new THREE.Vector3(0.0, -0.076, -0.37),
          adsRot: new THREE.Euler(0, 0, 0),
          muzzlePos: new THREE.Vector3(0, 0.026, -0.57),
          laserPos: new THREE.Vector3(0.032, 0.0, -0.22),
          supportsSilencer: true,
          supportsLaser: true,
          category: "firearm",
          recoilScale: 1.9,
        };
      }

      case "psg1": {
        // H&K PSG-1: sleek matte-black precision semi-auto sniper, polygonal forend, low precision scope
        addBox(g, 0.04, 0.058, 0.28, 0, 0.006, 0.0, m.darkSteel);
        addBox(g, 0.046, 0.048, 0.21, 0, 0.006, -0.22, m.polymer); // polygonal sniper forend
        addBox(g, 0.03, 0.078, 0.042, 0, -0.06, 0.095, m.polymer, 0.2);
        addBox(g, 0.044, 0.012, 0.046, 0, -0.095, 0.1, m.wood); // PSG-1 adjustable palm shelf
        // Long match-grade barrel
        addCyl(g, 0.01, 0.0115, 0.34, 0, 0.018, -0.42, m.darkSteel);
        // Low-mount precision Hensoldt scope
        addCyl(g, 0.014, 0.014, 0.25, 0, 0.064, -0.04, m.darkSteel, Math.PI / 2, 0, 0, 14);
        addCyl(g, 0.02, 0.015, 0.07, 0, 0.064, -0.17, m.gunmetal, Math.PI / 2, 0, 0, 14);
        addCyl(g, 0.017, 0.017, 0.006, 0, 0.064, 0.087, m.opticGlass, Math.PI / 2, 0, 0, 14);
        addBox(g, 0.024, 0.024, 0.11, 0, 0.044, -0.01, m.gunmetal);
        // 7.62 straight box magazine
        addBox(mag, 0.024, 0.092, 0.062, 0, -0.068, -0.042, m.darkSteel);
        return {
          group: g,
          magazineGroup: mag,
          hipPos: new THREE.Vector3(0.205, -0.215, -0.28),
          hipRot: new THREE.Euler(0.015, 0.065, -0.018),
          adsPos: new THREE.Vector3(0.0, -0.066, -0.37),
          adsRot: new THREE.Euler(0, 0, 0),
          muzzlePos: new THREE.Vector3(0, 0.018, -0.595),
          laserPos: new THREE.Vector3(0.032, 0.006, -0.25),
          supportsSilencer: true,
          supportsLaser: true,
          category: "firearm",
          recoilScale: 1.55,
        };
      }

      case "spas12": {
        // Franchi SPAS-12 Combat Shotgun: perforated heat shield, dual tubes, chunky pump, folded top hook stock!
        addBox(g, 0.044, 0.064, 0.22, 0, 0.004, 0.02, m.darkSteel);
        addBox(g, 0.028, 0.072, 0.036, 0, -0.056, 0.105, m.polymer, 0.25);
        // Perforated steel heat shield over barrel
        addBox(g, 0.038, 0.034, 0.3, 0, 0.022, -0.22, m.gunmetal);
        for (let i = 0; i < 6; i++) {
          addCyl(g, 0.0055, 0.0055, 0.041, 0, 0.024, -0.11 - i * 0.044, m.darkSteel, 0, 0, Math.PI / 2, 8);
        }
        // Upper shotgun barrel + lower tubular magazine
        addCyl(g, 0.013, 0.013, 0.42, 0, 0.024, -0.28, m.darkSteel);
        addCyl(g, 0.012, 0.012, 0.38, 0, -0.004, -0.26, m.gunmetal);
        // Chunky ribbed pump forend
        addBox(g, 0.046, 0.042, 0.145, 0, -0.012, -0.2, m.polymer);
        // Iconic over-the-top folded metal SPAS-12 hook stock!
        addBox(g, 0.032, 0.01, 0.29, 0, 0.052, -0.06, m.brushedSteel);
        addBox(g, 0.012, 0.024, 0.02, 0, 0.042, 0.085, m.darkSteel);
        addBox(g, 0.036, 0.014, 0.04, 0, 0.054, -0.21, m.darkSteel); // folded hook clasp
        addBox(g, 0.005, 0.006, 0.005, 0, 0.046, -0.47, m.tritium); // front sight bead
        return {
          group: g,
          hipPos: new THREE.Vector3(0.2, -0.2, -0.27),
          hipRot: new THREE.Euler(0.015, 0.07, -0.02),
          adsPos: new THREE.Vector3(0.0, -0.056, -0.35),
          adsRot: new THREE.Euler(0, 0, 0),
          muzzlePos: new THREE.Vector3(0, 0.024, -0.495),
          laserPos: new THREE.Vector3(0.03, 0.0, -0.28),
          supportsSilencer: false,
          supportsLaser: true,
          category: "firearm",
          recoilScale: 1.75,
        };
      }

      case "negev": {
        // IMI Negev LMG: chunky feed tray, hanging olive ammo box drum + brass belt, heavy shrouded barrel + bipod
        addBox(g, 0.062, 0.076, 0.28, 0, 0.008, 0.0, m.darkSteel);
        addBox(g, 0.056, 0.02, 0.22, 0, 0.052, 0.0, m.gunmetal); // top feed tray cover
        addBox(g, 0.028, 0.074, 0.038, 0, -0.058, 0.11, m.polymer, 0.22);
        // Massive hanging assault ammo drum/box + visible brass linked belt!
        addBox(mag, 0.092, 0.105, 0.095, -0.012, -0.088, -0.045, m.olive);
        addBox(mag, 0.022, 0.042, 0.055, -0.048, -0.02, -0.045, m.brass, 0, 0, -0.3);
        // Heavy ventilated barrel shroud & thick LMG barrel + prong flash hider
        addBox(g, 0.052, 0.052, 0.22, 0, 0.012, -0.23, m.polymerLight);
        addCyl(g, 0.0125, 0.0135, 0.24, 0, 0.018, -0.39, m.darkSteel);
        addCyl(g, 0.016, 0.014, 0.042, 0, 0.018, -0.51, m.gunmetal);
        // Folded steel bipod rails underneath
        addCyl(g, 0.007, 0.007, 0.18, -0.03, -0.026, -0.26, m.brushedSteel);
        addCyl(g, 0.007, 0.007, 0.18, 0.03, -0.026, -0.26, m.brushedSteel);
        // Elevated LMG sights
        addBox(g, 0.026, 0.022, 0.02, 0, 0.068, 0.075, m.darkSteel);
        addBox(g, 0.005, 0.005, 0.004, -0.008, 0.072, 0.086, m.tritium);
        addBox(g, 0.005, 0.005, 0.004, 0.008, 0.072, 0.086, m.tritium);
        addBox(g, 0.012, 0.032, 0.016, 0, 0.046, -0.45, m.darkSteel);
        addBox(g, 0.004, 0.005, 0.004, 0, 0.064, -0.45, m.tritium);
        return {
          group: g,
          magazineGroup: mag,
          hipPos: new THREE.Vector3(0.215, -0.225, -0.28),
          hipRot: new THREE.Euler(0.015, 0.068, -0.02),
          adsPos: new THREE.Vector3(0.0, -0.075, -0.38),
          adsRot: new THREE.Euler(0, 0, 0),
          muzzlePos: new THREE.Vector3(0, 0.018, -0.535),
          laserPos: new THREE.Vector3(0.038, 0.014, -0.24),
          supportsSilencer: true,
          supportsLaser: true,
          category: "firearm",
          recoilScale: 1.08,
        };
      }

      case "beretta": {
        // Beretta 92G: sleek Italian service pistol, open-top slide exposing gleaming chrome barrel
        addBox(g, 0.028, 0.034, 0.165, 0, 0.012, -0.015, m.darkSteel); // slide
        addCyl(g, 0.009, 0.009, 0.12, 0, 0.022, -0.045, m.chrome); // iconic exposed open-top barrel
        addBox(g, 0.026, 0.02, 0.145, 0, -0.008, -0.005, m.gunmetal); // frame
        addBox(g, 0.026, 0.082, 0.04, 0, -0.056, 0.044, m.polymer, 0.24); // grip
        addBox(mag, 0.02, 0.078, 0.032, 0, -0.058, 0.046, m.darkSteel, 0.24);
        // 3-dot glowing tritium sights
        addBox(g, 0.004, 0.004, 0.004, -0.007, 0.032, 0.064, m.tritium);
        addBox(g, 0.004, 0.004, 0.004, 0.007, 0.032, 0.064, m.tritium);
        addBox(g, 0.004, 0.005, 0.004, 0, 0.033, -0.092, m.tritium);
        return {
          group: g,
          magazineGroup: mag,
          hipPos: new THREE.Vector3(0.175, -0.16, -0.27),
          hipRot: new THREE.Euler(0.02, 0.095, -0.025),
          adsPos: new THREE.Vector3(0.0, -0.035, -0.24),
          adsRot: new THREE.Euler(0, 0, 0),
          muzzlePos: new THREE.Vector3(0, 0.02, -0.115),
          laserPos: new THREE.Vector3(0.0, -0.022, -0.06),
          supportsSilencer: true,
          supportsLaser: true,
          category: "firearm",
          recoilScale: 0.72,
        };
      }

      case "deagle": {
        // IMI Desert Eagle .50 AE: massive angular brushed-chrome heavy barrel & bold slide
        addBox(g, 0.036, 0.044, 0.145, 0, 0.016, 0.005, m.chrome); // wide chrome rear slide
        addBox(g, 0.034, 0.042, 0.105, 0, 0.018, -0.11, m.brushedSteel); // massive angular front barrel
        addBox(g, 0.022, 0.01, 0.21, 0, 0.041, -0.055, m.darkSteel); // top rib
        addBox(g, 0.032, 0.024, 0.18, 0, -0.008, -0.03, m.chrome); // heavy lower frame
        addBox(g, 0.03, 0.09, 0.048, 0, -0.06, 0.046, m.polymer, 0.22); // chunky black grip
        addBox(mag, 0.024, 0.085, 0.038, 0, -0.062, 0.048, m.darkSteel, 0.22);
        addBox(g, 0.005, 0.005, 0.005, -0.008, 0.044, 0.072, m.tritium);
        addBox(g, 0.005, 0.005, 0.005, 0.008, 0.044, 0.072, m.tritium);
        addBox(g, 0.005, 0.006, 0.005, 0, 0.046, -0.155, m.tritium);
        return {
          group: g,
          magazineGroup: mag,
          hipPos: new THREE.Vector3(0.18, -0.165, -0.28),
          hipRot: new THREE.Euler(0.02, 0.095, -0.025),
          adsPos: new THREE.Vector3(0.0, -0.046, -0.25),
          adsRot: new THREE.Euler(0, 0, 0),
          muzzlePos: new THREE.Vector3(0, 0.018, -0.17),
          laserPos: new THREE.Vector3(0.0, -0.024, -0.09),
          supportsSilencer: true,
          supportsLaser: true,
          category: "firearm",
          recoilScale: 1.55,
        };
      }

      case "glock18": {
        // Glock 18: crisp squared matte-dark slide, polymer frame, extended 33-round stick mag
        addBox(g, 0.028, 0.03, 0.165, 0, 0.014, -0.012, m.darkSteel); // iconic squared Glock slide
        addBox(g, 0.027, 0.02, 0.155, 0, -0.009, -0.006, m.polymer);
        addBox(g, 0.026, 0.082, 0.04, 0, -0.056, 0.044, m.polymer, 0.28);
        // Extended Glock 18 machine-pistol stick magazine
        addBox(mag, 0.02, 0.135, 0.03, 0, -0.092, 0.058, m.polymerLight, 0.28);
        addBox(g, 0.004, 0.004, 0.004, -0.007, 0.032, 0.068, m.tritium);
        addBox(g, 0.004, 0.004, 0.004, 0.007, 0.032, 0.068, m.tritium);
        addBox(g, 0.004, 0.005, 0.004, 0, 0.033, -0.088, m.tritium);
        return {
          group: g,
          magazineGroup: mag,
          hipPos: new THREE.Vector3(0.175, -0.16, -0.27),
          hipRot: new THREE.Euler(0.02, 0.095, -0.025),
          adsPos: new THREE.Vector3(0.0, -0.035, -0.24),
          adsRot: new THREE.Euler(0, 0, 0),
          muzzlePos: new THREE.Vector3(0, 0.014, -0.105),
          laserPos: new THREE.Vector3(0.0, -0.022, -0.06),
          supportsSilencer: true,
          supportsLaser: true,
          category: "firearm",
          recoilScale: 0.78,
        };
      }

      case "knife": {
        // Ka-Bar / UrT Tactical Combat Knife: angled diagonal combat hold, dark hilt, wide brushed titanium blade
        addCyl(g, 0.014, 0.016, 0.115, 0, -0.045, 0.04, m.polymer, 0.45, 0, 0.28, 10); // hilt
        addBox(g, 0.054, 0.012, 0.018, 0.012, 0.008, 0.015, m.darkSteel, 0.45, 0, 0.28); // crossguard
        // Wide satin blade + gleaming sharp bevel edge
        addBox(g, 0.005, 0.185, 0.034, 0.042, 0.095, -0.032, m.brushedSteel, 0.45, 0, 0.28);
        addBox(g, 0.0025, 0.175, 0.009, 0.042, 0.092, -0.048, m.chrome, 0.45, 0, 0.28);
        return {
          group: g,
          hipPos: new THREE.Vector3(0.205, -0.175, -0.26),
          hipRot: new THREE.Euler(0.04, -0.08, 0.06),
          adsPos: new THREE.Vector3(0.175, -0.16, -0.24),
          adsRot: new THREE.Euler(0.04, -0.08, 0.06),
          muzzlePos: new THREE.Vector3(0.04, 0.14, -0.09),
          laserPos: new THREE.Vector3(0, 0, 0),
          supportsSilencer: false,
          supportsLaser: false,
          category: "knife",
          recoilScale: 1.0,
        };
      }

      case "he_grenade": {
        // M67 Fragmentation Grenade ready to pull pin
        const body = new THREE.Mesh(new THREE.SphereGeometry(0.042, 14, 12), m.olive);
        body.castShadow = false;
        body.receiveShadow = false;
        body.frustumCulled = false;
        g.add(body);
        addCyl(g, 0.043, 0.043, 0.011, 0, 0.01, 0, m.heStripe, 0, 0, 0, 14);
        addCyl(g, 0.013, 0.016, 0.028, 0, 0.048, 0, m.gunmetal, 0, 0, 0, 10); // fuse cap
        addBox(g, 0.011, 0.068, 0.016, 0.036, 0.016, 0, m.darkSteel, 0, 0, -0.35); // spoon lever
        const ring = new THREE.Mesh(new THREE.TorusGeometry(0.014, 0.0028, 8, 14), m.brass);
        ring.position.set(-0.022, 0.052, 0);
        ring.castShadow = false;
        ring.receiveShadow = false;
        ring.frustumCulled = false;
        g.add(ring);
        return {
          group: g,
          hipPos: new THREE.Vector3(0.19, -0.17, -0.23),
          hipRot: new THREE.Euler(0.06, -0.12, 0.05),
          adsPos: new THREE.Vector3(0.16, -0.155, -0.21),
          adsRot: new THREE.Euler(0.06, -0.1, 0.04),
          muzzlePos: new THREE.Vector3(0, 0, -0.08),
          laserPos: new THREE.Vector3(0, 0, 0),
          supportsSilencer: false,
          supportsLaser: false,
          category: "grenade",
          recoilScale: 1.0,
        };
      }

      case "smoke_grenade": {
        // M18 Tactical Smoke Canister with cyan-white band, vent cap & brass pull ring
        addCyl(g, 0.034, 0.034, 0.118, 0, 0, 0, m.gunmetal, 0, 0, 0, 14);
        addCyl(g, 0.0348, 0.0348, 0.022, 0, 0.018, 0, m.smokeStripe, 0, 0, 0, 14);
        addCyl(g, 0.014, 0.016, 0.024, 0, 0.068, 0, m.brushedSteel, 0, 0, 0, 10);
        addBox(g, 0.01, 0.08, 0.014, 0.034, 0.02, 0, m.darkSteel, 0, 0, -0.18);
        const ring = new THREE.Mesh(new THREE.TorusGeometry(0.014, 0.0028, 8, 14), m.brass);
        ring.position.set(-0.022, 0.07, 0);
        ring.castShadow = false;
        ring.receiveShadow = false;
        ring.frustumCulled = false;
        g.add(ring);
        return {
          group: g,
          hipPos: new THREE.Vector3(0.19, -0.175, -0.23),
          hipRot: new THREE.Euler(0.06, -0.12, 0.05),
          adsPos: new THREE.Vector3(0.16, -0.16, -0.21),
          adsRot: new THREE.Euler(0.06, -0.1, 0.04),
          muzzlePos: new THREE.Vector3(0, 0, -0.08),
          laserPos: new THREE.Vector3(0, 0, 0),
          supportsSilencer: false,
          supportsLaser: false,
          category: "grenade",
          recoilScale: 1.0,
        };
      }
    }
  }
}
