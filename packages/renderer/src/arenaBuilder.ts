import * as THREE from "three";
import { float, texture, uv } from "three/tsl";
import { MaterialRegistry } from "@urt-hd/material-system";
import { QU_TO_METERS, simToRenderPos, type SimVec3 } from "./coords.js";

export type ArenaBrushShape =
  | {
      kind: "Box";
      min: SimVec3;
      max: SimVec3;
    }
  | {
      kind: "Ramp";
      min: SimVec3;
      max: SimVec3;
      climb_axis: string;
    };

export interface ArenaBrushDto {
  id: number;
  material_id: string;
  surface_flags: number;
  render_shape: ArenaBrushShape;
  label?: string | null;
}

export type ArenaPointLightKind = "brazier" | "crystal" | "skylight";

export interface ArenaPointLightDto {
  /** World position in Quake Units (Z-up, converted via simToRenderPos: 32 QU = 1.0 m). */
  pos: SimVec3;
  /** Hex CSS color for the point light and glowing core (e.g. "#ff9438"). */
  color: string;
  /** Three.js PointLight intensity (e.g. 6..24 for braziers, 4..14 for crystals, 12..30 for skylights). */
  intensity: number;
  /** Light attenuation radius in meters (e.g. 10..28 m; 1 m = 32 QU). */
  distance: number;
  /** Enable organic flickering / crystal pulse (defaults to true for braziers & crystals, false for skylights). */
  flicker?: boolean;
  /** Architectural fixture style: wrought-iron fire brazier, arcane crystal sconce, or vaulted skylight fill. */
  kind?: ArenaPointLightKind;
}

export type ArenaLandmarkKind = "plaque" | "relic" | "banner";

export interface ArenaLandmarkDto {
  /** World position in Quake Units (Z-up, converted via simToRenderPos: 32 QU = 1.0 m). */
  pos: SimVec3;
  /** Primary engraved or heraldic title (e.g. "THE ROYAL VAULT"). */
  title: string;
  /** Secondary inscription or callout subtitle. */
  subtitle: string;
  /** Optional hex CSS accent color for filigree, border, or visor glow (defaults to royal gold "#e8bc48"). */
  accent?: string;
  /** Optional Three.js Y-axis facing rotation in radians (0 = +Z, PI/2 = +X; default 0). */
  yaw?: number;
  /** Prop style: cast-bronze inscription plaque, rotating golden Royal UrT Relic pedestal, or hanging heraldic banner. */
  kind?: ArenaLandmarkKind;
}

export interface ArenaDefinitionDto {
  name: string;
  spawn_pos: SimVec3;
  spawn_yaw: number;
  brushes: ArenaBrushDto[];
  /** Optional architectural point lights (flickering castle braziers, crystals, vaulted skylights). */
  lights?: ArenaPointLightDto[];
  /** Optional diegetic castle landmarks (bronze plaques, rotating golden UrT Relic, heraldic banners). */
  landmarks?: ArenaLandmarkDto[];
}

/** Axis-aligned bounding box in Quake III Z-up coordinates (`sim_core::Aabb`). */
export interface BspAabbDto {
  min: SimVec3;
  max: SimVec3;
}

/**
 * Batched static render geometry emitted by `crates/bsp-loader` (`BspMaterialMesh`).
 * Positions and normals are pre-transformed to Three.js Y-up meters with CCW front-facing indices.
 */
export interface BspMaterialMeshDto {
  semantic_material_id: string;
  shader_name: string;
  positions: number[] | Float32Array;
  normals: number[] | Float32Array;
  uvs: number[] | Float32Array;
  /** Optional baked Quake III lightmap atlas UVs (`uv1`, 2 floats per vertex). */
  lightmap_uvs?: number[] | Float32Array;
  indices: number[] | Uint32Array;
}

/** Extracted player spawn point emitted by `crates/bsp-loader` (`BspSpawnPoint`). */
export interface BspSpawnPointDto {
  classname: string;
  pos: SimVec3;
  yaw: number;
}

/** Extracted `trigger_teleport` volume paired with its destination (`BspTeleporter`). */
export interface BspTeleporterDto {
  /** Destination target name serialized by `crates/bsp-loader` (`BspTeleporter.target`). */
  target?: string;
  /** Optional alias supported for hand-crafted or legacy DTO callers. */
  target_name?: string;
  model_index?: number;
  bounds: BspAabbDto;
  dest_pos: SimVec3;
  dest_yaw: number;
}

/** Extracted `trigger_hurt` volume emitted by `crates/bsp-loader` (`BspTriggerHurt`). */
export interface BspTriggerHurtDto {
  model_index?: number;
  bounds: BspAabbDto;
  damage: number;
}

/** Extracted liquid volume (water, slime, lava) emitted by `crates/bsp-loader` (`BspLiquidVolume`). */
export interface BspLiquidVolumeDto {
  kind: "Water" | "Slime" | "Lava" | string;
  shader_name?: string;
  bounds: BspAabbDto;
}

/** Diagnostic summary emitted alongside `LoadedBspMap` (`BspLoadStats`). */
export interface BspLoadStatsDto {
  entity_count: number;
  shader_count: number;
  plane_count: number;
  submodel_count: number;
  world_raw_brushes: number;
  collision_brushes: number;
  discarded_brushes: number;
  faces_total: number;
  polygon_faces: number;
  patch_faces: number;
  mesh_faces: number;
  skipped_utility_faces: number;
  render_mesh_batches: number;
  total_vertices: number;
  total_triangles: number;
  lightmap_count: number;
  spawn_count: number;
  teleporter_count: number;
  hurt_trigger_count: number;
}

/**
 * High-level compiled IBSP v46 map DTO matching `crates/bsp-loader`'s `LoadedBspMap`
 * JSON/WASM schema for 1:1 WebGPU PBR rendering.
 */
export interface LoadedBspMapDto {
  map_name: string;
  spawn_pos: SimVec3;
  spawn_yaw: number;
  spawns?: BspSpawnPointDto[];
  collision_brushes?: ArenaBrushDto[];
  render_meshes: BspMaterialMeshDto[];
  teleporters?: BspTeleporterDto[];
  hurt_triggers?: BspTriggerHurtDto[];
  liquid_volumes?: BspLiquidVolumeDto[];
  worldspawn?: Record<string, string>;
  stats?: BspLoadStatsDto;
  /** Optional base64-encoded PNG atlas of all baked Quake III BSP lightmap pages. */
  lightmap_atlas_png_b64?: string | null;
}

export interface BuildBspArenaOptions {
  /** Render subtle translucent glowing cyan portal frames/pads for walk-in teleporters (default: true). */
  showTeleporters?: boolean;
  /** Intensity multiplier for baked Quake III BSP lightmaps (default: 1.65). */
  lightMapIntensity?: number;
}

/**
 * Generates an axis-aligned box BufferGeometry with exact world-space metric UVs
 * (1 UV unit = 1 meter), guaranteeing zero texture stretching on any brush size.
 */
function createWorldUvBoxGeometry(min: SimVec3, max: SimVec3): THREE.BufferGeometry {
  const x0 = min.x * QU_TO_METERS;
  const x1 = max.x * QU_TO_METERS;
  const y0 = min.z * QU_TO_METERS; // Sim Z -> Render Y
  const y1 = max.z * QU_TO_METERS;
  const z0 = -max.y * QU_TO_METERS; // Sim Y -> Render -Z
  const z1 = -min.y * QU_TO_METERS;

  const positions: number[] = [];
  const normals: number[] = [];
  const uvs: number[] = [];
  const indices: number[] = [];

  const pushQuad = (
    p0: [number, number, number],
    p1: [number, number, number],
    p2: [number, number, number],
    p3: [number, number, number],
    n: [number, number, number],
    uvAxis: "xy" | "zy" | "xz",
  ) => {
    const base = positions.length / 3;
    const pts = [p0, p1, p2, p3];
    for (const p of pts) {
      positions.push(p[0], p[1], p[2]);
      normals.push(n[0], n[1], n[2]);
      if (uvAxis === "xy") {
        uvs.push(p[0], p[1]);
      } else if (uvAxis === "zy") {
        uvs.push(p[2], p[1]);
      } else {
        uvs.push(p[0], p[2]);
      }
    }
    indices.push(base, base + 1, base + 2, base, base + 2, base + 3);
  };

  // +Y (Top)
  pushQuad([x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0], [0, 1, 0], "xz");
  // -Y (Bottom)
  pushQuad([x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1], [0, -1, 0], "xz");
  // +X (East)
  pushQuad([x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [1, 0, 0], "zy");
  // -X (West)
  pushQuad([x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0], [-1, 0, 0], "zy");
  // +Z (South)
  pushQuad([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1], [0, 0, 1], "xy");
  // -Z (North)
  pushQuad([x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [0, 0, -1], "xy");

  const geo = new THREE.BufferGeometry();
  geo.setAttribute("position", new THREE.Float32BufferAttribute(positions, 3));
  geo.setAttribute("normal", new THREE.Float32BufferAttribute(normals, 3));
  geo.setAttribute("uv", new THREE.Float32BufferAttribute(uvs, 2));
  geo.setIndex(indices);
  geo.computeBoundingSphere();
  return geo;
}

/**
 * Generates a right-triangular prism ramp matching `ConvexBrush::from_ramp` exactly,
 * with continuous world-space metric UVs on the slope and side faces.
 */
function createWorldUvRampGeometry(
  min: SimVec3,
  max: SimVec3,
  climbAxis: string,
): THREE.BufferGeometry {
  const x0 = min.x * QU_TO_METERS;
  const x1 = max.x * QU_TO_METERS;
  const y0 = min.z * QU_TO_METERS;
  const y1 = max.z * QU_TO_METERS;
  const z0 = -max.y * QU_TO_METERS;
  const z1 = -min.y * QU_TO_METERS;

  const positions: number[] = [];
  const normals: number[] = [];
  const uvs: number[] = [];
  const indices: number[] = [];

  const addTri = (
    a: [number, number, number],
    b: [number, number, number],
    c: [number, number, number],
  ) => {
    const va = new THREE.Vector3(...a);
    const vb = new THREE.Vector3(...b);
    const vc = new THREE.Vector3(...c);
    const ab = vb.clone().sub(va);
    const ac = vc.clone().sub(va);
    const n = ab.cross(ac).normalize();

    const base = positions.length / 3;
    const absNx = Math.abs(n.x);
    const absNy = Math.abs(n.y);
    const absNz = Math.abs(n.z);

    for (const p of [a, b, c]) {
      positions.push(p[0], p[1], p[2]);
      normals.push(n.x, n.y, n.z);
      if (absNy >= absNx && absNy >= absNz) {
        uvs.push(p[0], p[2]);
      } else if (absNx >= absNz) {
        uvs.push(p[2], p[1]);
      } else {
        uvs.push(p[0], p[1]);
      }
    }
    indices.push(base, base + 1, base + 2);
  };

  const addQuad = (
    a: [number, number, number],
    b: [number, number, number],
    c: [number, number, number],
    d: [number, number, number],
  ) => {
    addTri(a, b, c);
    addTri(a, c, d);
  };

  // Support +x, -x, +y (render -Z), and -y (render +Z) ramps
  if (climbAxis === "-x") {
    // "-x" climbs toward -X (high end at x0)
    const p000: [number, number, number] = [x0, y0, z0];
    const p001: [number, number, number] = [x0, y0, z1];
    const p010: [number, number, number] = [x0, y1, z0];
    const p011: [number, number, number] = [x0, y1, z1];
    const p100: [number, number, number] = [x1, y0, z0];
    const p101: [number, number, number] = [x1, y0, z1];

    addQuad(p011, p101, p100, p010);
    addQuad(p000, p001, p011, p010);
    addQuad(p000, p100, p101, p001);
    addTri(p001, p101, p011);
    addTri(p000, p010, p100);
  } else if (climbAxis === "+y") {
    // "+y" in sim space climbs toward render -Z (high end at z0)
    const p000: [number, number, number] = [x0, y0, z0];
    const p100: [number, number, number] = [x1, y0, z0];
    const p010: [number, number, number] = [x0, y1, z0];
    const p110: [number, number, number] = [x1, y1, z0];
    const p001: [number, number, number] = [x0, y0, z1];
    const p101: [number, number, number] = [x1, y0, z1];

    addQuad(p001, p101, p110, p010); // slope
    addQuad(p100, p000, p010, p110); // high back (-Z)
    addQuad(p000, p100, p101, p001); // bottom
    addTri(p101, p100, p110); // +X tri
    addTri(p000, p001, p010); // -X tri
  } else if (climbAxis === "-y") {
    // "-y" in sim space climbs toward render +Z (high end at z1)
    const p000: [number, number, number] = [x0, y0, z0];
    const p100: [number, number, number] = [x1, y0, z0];
    const p001: [number, number, number] = [x0, y0, z1];
    const p101: [number, number, number] = [x1, y0, z1];
    const p011: [number, number, number] = [x0, y1, z1];
    const p111: [number, number, number] = [x1, y1, z1];

    addQuad(p100, p000, p011, p111); // slope
    addQuad(p001, p101, p111, p011); // high back (+Z)
    addQuad(p000, p100, p101, p001); // bottom
    addTri(p101, p100, p111); // +X tri
    addTri(p000, p001, p011); // -X tri
  } else {
    // Default & "+x" ramp climbs toward +X (high end at x1, low end at x0)
    const p000: [number, number, number] = [x0, y0, z0];
    const p001: [number, number, number] = [x0, y0, z1];
    const p100: [number, number, number] = [x1, y0, z0];
    const p101: [number, number, number] = [x1, y0, z1];
    const p110: [number, number, number] = [x1, y1, z0];
    const p111: [number, number, number] = [x1, y1, z1];

    // Slope face
    addQuad(p001, p111, p110, p000);
    // High back face (+X)
    addQuad(p101, p100, p110, p111);
    // Bottom face (-Y)
    addQuad(p000, p100, p101, p001);
    // South triangle (+Z)
    addTri(p001, p101, p111);
    // North triangle (-Z)
    addTri(p000, p110, p100);
  }

  const geo = new THREE.BufferGeometry();
  geo.setAttribute("position", new THREE.Float32BufferAttribute(positions, 3));
  geo.setAttribute("normal", new THREE.Float32BufferAttribute(normals, 3));
  geo.setAttribute("uv", new THREE.Float32BufferAttribute(uvs, 2));
  geo.setIndex(indices);
  geo.computeBoundingSphere();
  return geo;
}

/** Creates a crisp diegetic architectural zone sign mounted in the Calibration Arena. */
function createZoneSign(
  title: string,
  subtitle: string,
  accentHex: string,
  simPos: SimVec3,
  yawRad: number,
  widthMeters = 4.2,
  heightMeters = 1.15,
): THREE.Mesh {
  const canvas = document.createElement("canvas");
  canvas.width = 768;
  canvas.height = 208;
  const ctx = canvas.getContext("2d")!;

  ctx.fillStyle = "rgba(12, 16, 22, 0.92)";
  ctx.fillRect(0, 0, canvas.width, canvas.height);

  ctx.fillStyle = accentHex;
  ctx.fillRect(0, 0, 18, canvas.height);
  ctx.fillRect(0, canvas.height - 6, canvas.width, 6);

  ctx.fillStyle = "#f4f7fb";
  ctx.font = "800 56px Inter, system-ui, -apple-system, sans-serif";
  ctx.fillText(title, 44, 96);

  ctx.fillStyle = "#9db0c7";
  ctx.font = "600 32px ui-monospace, SFMono-Regular, Menlo, monospace";
  ctx.fillText(subtitle, 44, 158);

  const tex = new THREE.CanvasTexture(canvas);
  tex.colorSpace = THREE.SRGBColorSpace;
  tex.anisotropy = 8;

  const mat = new THREE.MeshBasicMaterial({
    map: tex,
    transparent: false,
    side: THREE.DoubleSide,
  });

  const mesh = new THREE.Mesh(new THREE.PlaneGeometry(widthMeters, heightMeters), mat);
  simToRenderPos(simPos.x, simPos.y, simPos.z, mesh.position);
  mesh.rotation.y = yawRad;
  return mesh;
}

export interface BuiltArenaScene {
  group: THREE.Group;
  /** World-space bounding box of rendered arena geometry (Three.js Y-up meters). */
  bounds?: THREE.Box3;
  /** Optional portal marker group for BSP maps with teleporters (toggleable via `.visible`). */
  teleporterGroup?: THREE.Group;
  /** Optional per-frame animation callback (flickering braziers, rotating golden relic, swaying banners). */
  update?: (elapsedSec: number) => void;
  dispose: () => void;
}

interface AnimatedBrazierEntry {
  light: THREE.PointLight;
  baseIntensity: number;
  baseColor: THREE.Color;
  outerFlame: THREE.Mesh;
  innerFlame: THREE.Mesh;
  emberBedMat: THREE.MeshStandardMaterial;
  sparks: THREE.Mesh[];
  sparkBaseY: number;
  phase: number;
  flicker: boolean;
}

interface AnimatedCrystalEntry {
  light: THREE.PointLight;
  baseIntensity: number;
  cluster: THREE.Group;
  baseY: number;
  phase: number;
  flicker: boolean;
}

interface AnimatedSkylightEntry {
  light: THREE.PointLight;
  baseIntensity: number;
  beamMat?: THREE.MeshBasicMaterial;
  phase: number;
  flicker: boolean;
}

interface AnimatedRelicEntry {
  relicPivot: THREE.Group;
  haloRing: THREE.Mesh;
  light: THREE.PointLight;
  baseY: number;
  phase: number;
}

interface AnimatedBannerEntry {
  clothPivot: THREE.Group;
  phase: number;
}

/** Creates an engraved medieval cast-bronze inscription canvas texture (headless-safe). */
function createBronzePlaqueTexture(
  title: string,
  subtitle: string,
  accentHex: string,
): THREE.CanvasTexture | null {
  if (typeof document === "undefined") return null;
  const canvas = document.createElement("canvas");
  canvas.width = 768;
  canvas.height = 256;
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;

  // Dark weathered bronze patina gradient
  const grad = ctx.createLinearGradient(0, 0, canvas.width, canvas.height);
  grad.addColorStop(0, "#241c14");
  grad.addColorStop(0.5, "#19130e");
  grad.addColorStop(1, "#292017");
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, canvas.width, canvas.height);

  // Double engraved gold filigree frame
  ctx.strokeStyle = accentHex;
  ctx.lineWidth = 6;
  ctx.strokeRect(16, 16, canvas.width - 32, canvas.height - 32);
  ctx.lineWidth = 2;
  ctx.globalAlpha = 0.7;
  ctx.strokeRect(28, 28, canvas.width - 56, canvas.height - 56);
  ctx.globalAlpha = 1.0;

  // Ornamental corner diamonds
  ctx.fillStyle = accentHex;
  const corners: [number, number][] = [
    [36, 36],
    [canvas.width - 36, 36],
    [36, canvas.height - 36],
    [canvas.width - 36, canvas.height - 36],
  ];
  for (const [cx, cy] of corners) {
    ctx.beginPath();
    ctx.moveTo(cx, cy - 8);
    ctx.lineTo(cx + 8, cy);
    ctx.lineTo(cx, cy + 8);
    ctx.lineTo(cx - 8, cy);
    ctx.closePath();
    ctx.fill();
  }

  // Engraved royal title
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillStyle = "#f7e3b5";
  ctx.font = '700 50px Georgia, "Times New Roman", serif';
  ctx.fillText(title, canvas.width * 0.5, 102, canvas.width - 110);

  // Ornamental divider with center diamond
  ctx.strokeStyle = accentHex;
  ctx.lineWidth = 2;
  ctx.beginPath();
  ctx.moveTo(140, 144);
  ctx.lineTo(canvas.width - 140, 144);
  ctx.stroke();

  ctx.fillStyle = accentHex;
  ctx.beginPath();
  ctx.moveTo(canvas.width * 0.5, 136);
  ctx.lineTo(canvas.width * 0.5 + 8, 144);
  ctx.lineTo(canvas.width * 0.5, 152);
  ctx.lineTo(canvas.width * 0.5 - 8, 144);
  ctx.closePath();
  ctx.fill();

  // Subtitle inscription
  ctx.fillStyle = "#cbb790";
  ctx.font = '600 26px Georgia, "Times New Roman", serif';
  ctx.fillText(subtitle, canvas.width * 0.5, 188, canvas.width - 120);

  const tex = new THREE.CanvasTexture(canvas);
  tex.colorSpace = THREE.SRGBColorSpace;
  tex.anisotropy = 8;
  return tex;
}

/** Creates a royal medieval heraldic hanging banner canvas texture (headless-safe). */
function createHeraldicBannerTexture(
  title: string,
  subtitle: string,
  accentHex: string,
): THREE.CanvasTexture | null {
  if (typeof document === "undefined") return null;
  const canvas = document.createElement("canvas");
  canvas.width = 512;
  canvas.height = 768;
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;

  // Deep royal crimson velvet field
  const grad = ctx.createLinearGradient(0, 0, 0, canvas.height);
  grad.addColorStop(0, "#7c141f");
  grad.addColorStop(0.55, "#5e0e17");
  grad.addColorStop(1, "#3f080f");
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, canvas.width, canvas.height);

  // Subtle vertical cloth drapery shading
  for (let i = 0; i < 6; i++) {
    const x = (i / 6) * canvas.width;
    ctx.fillStyle = i % 2 === 0 ? "rgba(255,220,180,0.04)" : "rgba(0,0,0,0.08)";
    ctx.fillRect(x, 0, canvas.width / 6, canvas.height);
  }

  // Ornate golden embroidery side & bottom borders
  ctx.strokeStyle = accentHex;
  ctx.lineWidth = 14;
  ctx.strokeRect(24, 24, canvas.width - 48, canvas.height - 48);
  ctx.lineWidth = 4;
  ctx.strokeRect(46, 46, canvas.width - 92, canvas.height - 92);

  // Royal crown crest emblem at top center
  const cx = canvas.width * 0.5;
  ctx.fillStyle = accentHex;
  ctx.beginPath();
  ctx.moveTo(cx - 64, 196);
  ctx.lineTo(cx - 76, 128);
  ctx.lineTo(cx - 28, 162);
  ctx.lineTo(cx, 108);
  ctx.lineTo(cx + 28, 162);
  ctx.lineTo(cx + 76, 128);
  ctx.lineTo(cx + 64, 196);
  ctx.closePath();
  ctx.fill();
  ctx.fillRect(cx - 68, 204, 136, 14);

  // Heraldic zone title & subtitle
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillStyle = "#fcf1d2";
  ctx.font = '700 48px Georgia, "Times New Roman", serif';
  const words = title.split(" ");
  if (words.length >= 2 && title.length > 13) {
    const mid = Math.ceil(words.length / 2);
    ctx.fillText(words.slice(0, mid).join(" "), cx, 326, canvas.width - 120);
    ctx.fillText(words.slice(mid).join(" "), cx, 388, canvas.width - 120);
  } else {
    ctx.fillText(title, cx, 356, canvas.width - 120);
  }

  ctx.strokeStyle = accentHex;
  ctx.lineWidth = 3;
  ctx.beginPath();
  ctx.moveTo(108, 444);
  ctx.lineTo(canvas.width - 108, 444);
  ctx.stroke();

  ctx.fillStyle = "#e6cfa0";
  ctx.font = '600 28px Georgia, "Times New Roman", serif';
  ctx.fillText(subtitle, cx, 504, canvas.width - 120);

  // Lower heraldic chevron accent
  ctx.strokeStyle = accentHex;
  ctx.lineWidth = 8;
  ctx.beginPath();
  ctx.moveTo(96, 610);
  ctx.lineTo(cx, 682);
  ctx.lineTo(canvas.width - 96, 610);
  ctx.stroke();

  const tex = new THREE.CanvasTexture(canvas);
  tex.colorSpace = THREE.SRGBColorSpace;
  tex.anisotropy = 8;
  return tex;
}

/**
 * Builds optional castle point lights (wrought-iron fire braziers, vault crystals, skylights)
 * and landmarks (cast-bronze plaques, floating golden Royal UrT Relic, hanging heraldic banners),
 * returning a per-frame `update(elapsedSec)` callback for flickering flames and rotating relics.
 */
function buildArenaLightsAndLandmarks(
  arena: ArenaDefinitionDto,
  registry: MaterialRegistry,
  group: THREE.Group,
  geometries: THREE.BufferGeometry[],
  materials: THREE.Material[],
  textures: THREE.Texture[],
): ((elapsedSec: number) => void) | undefined {
  const animatedBraziers: AnimatedBrazierEntry[] = [];
  const animatedCrystals: AnimatedCrystalEntry[] = [];
  const animatedSkylights: AnimatedSkylightEntry[] = [];
  const animatedRelics: AnimatedRelicEntry[] = [];
  const animatedBanners: AnimatedBannerEntry[] = [];

  const lights = arena.lights ?? [];
  if (lights.length > 0) {
    const lightsGroup = new THREE.Group();
    lightsGroup.name = "arena_lights";

    // Shared sculptural wrought-iron brazier geometries (reused cleanly across all torches)
    let brazierBowlGeo: THREE.CylinderGeometry | null = null;
    let brazierRimGeo: THREE.TorusGeometry | null = null;
    let brazierStemGeo: THREE.CylinderGeometry | null = null;
    let brazierRibGeo: THREE.BoxGeometry | null = null;
    let brazierEmberGeo: THREE.SphereGeometry | null = null;
    let brazierOuterFlameGeo: THREE.ConeGeometry | null = null;
    let brazierInnerFlameGeo: THREE.ConeGeometry | null = null;
    let brazierSparkGeo: THREE.BoxGeometry | null = null;
    let wroughtIronMat: THREE.MeshStandardMaterial | null = null;
    let stoneCollarMat: THREE.MeshStandardMaterial | null = null;

    // Shared crystal geometries
    let crystalCoreGeo: THREE.OctahedronGeometry | null = null;
    let crystalBaseGeo: THREE.CylinderGeometry | null = null;

    // Shared skylight shaft cone geometry
    let skylightBeamGeo: THREE.ConeGeometry | null = null;

    for (let i = 0; i < lights.length; i++) {
      const def = lights[i];
      if (!def) continue;
      const kind: ArenaPointLightKind = def.kind ?? "brazier";
      const worldPos = simToRenderPos(def.pos.x, def.pos.y, def.pos.z);
      const lightColor = new THREE.Color(def.color || "#ff9a3d");
      const phase = i * 2.39996 + def.pos.x * 0.013 + def.pos.y * 0.019;

      if (kind === "brazier") {
        if (!brazierBowlGeo) {
          brazierBowlGeo = new THREE.CylinderGeometry(0.28, 0.14, 0.22, 8);
          brazierRimGeo = new THREE.TorusGeometry(0.275, 0.028, 6, 12);
          brazierStemGeo = new THREE.CylinderGeometry(0.11, 0.035, 0.36, 8);
          brazierRibGeo = new THREE.BoxGeometry(0.036, 0.24, 0.036);
          brazierEmberGeo = new THREE.SphereGeometry(0.21, 10, 6);
          brazierOuterFlameGeo = new THREE.ConeGeometry(0.15, 0.44, 7);
          brazierInnerFlameGeo = new THREE.ConeGeometry(0.082, 0.27, 6);
          brazierSparkGeo = new THREE.BoxGeometry(0.026, 0.026, 0.026);
          geometries.push(
            brazierBowlGeo,
            brazierRimGeo,
            brazierStemGeo,
            brazierRibGeo,
            brazierEmberGeo,
            brazierOuterFlameGeo,
            brazierInnerFlameGeo,
            brazierSparkGeo,
          );
        }
        if (!wroughtIronMat) {
          wroughtIronMat = new THREE.MeshStandardMaterial({
            color: "#22252b",
            metalness: 0.86,
            roughness: 0.44,
          });
          stoneCollarMat = new THREE.MeshStandardMaterial({
            color: "#5c5348",
            metalness: 0.15,
            roughness: 0.78,
          });
          materials.push(wroughtIronMat, stoneCollarMat);
        }

        const fixture = new THREE.Group();
        fixture.name = `castle_brazier_${i}`;
        fixture.position.copy(worldPos);

        // Tapered wrought-iron finial / bracket stem
        const stem = new THREE.Mesh(brazierStemGeo!, wroughtIronMat);
        stem.position.y = -0.26;
        fixture.add(stem);

        // Sculpted octagonal brazier fire bowl + heavy iron rim
        const bowl = new THREE.Mesh(brazierBowlGeo, stoneCollarMat!);
        bowl.position.y = -0.02;
        fixture.add(bowl);

        const rim = new THREE.Mesh(brazierRimGeo!, wroughtIronMat);
        rim.rotation.x = Math.PI / 2;
        rim.position.y = 0.09;
        fixture.add(rim);

        // 4 vertical forged iron ribs around the bowl
        for (let r = 0; r < 4; r++) {
          const ang = (r * Math.PI) / 2 + Math.PI / 4;
          const rib = new THREE.Mesh(brazierRibGeo!, wroughtIronMat);
          rib.position.set(Math.cos(ang) * 0.22, -0.02, Math.sin(ang) * 0.22);
          rib.rotation.y = -ang;
          fixture.add(rib);
        }

        // Glowing hot coal/ember bed inside the brazier
        const emberBedMat = new THREE.MeshStandardMaterial({
          color: "#3d1406",
          emissive: lightColor.clone(),
          emissiveIntensity: 2.3,
          roughness: 0.85,
          metalness: 0.05,
        });
        materials.push(emberBedMat);
        const emberBed = new THREE.Mesh(brazierEmberGeo!, emberBedMat);
        emberBed.scale.set(1, 0.34, 1);
        emberBed.position.y = 0.08;
        fixture.add(emberBed);

        // Stylized multi-layered animated flame core
        const outerFlameMat = new THREE.MeshBasicMaterial({
          color: lightColor.clone().lerp(new THREE.Color("#ff8a1f"), 0.35),
          transparent: true,
          opacity: 0.84,
          blending: THREE.AdditiveBlending,
          depthWrite: false,
        });
        const innerFlameMat = new THREE.MeshBasicMaterial({
          color: "#fff5cf",
          transparent: true,
          opacity: 0.94,
          blending: THREE.AdditiveBlending,
          depthWrite: false,
        });
        materials.push(outerFlameMat, innerFlameMat);

        const outerFlame = new THREE.Mesh(brazierOuterFlameGeo!, outerFlameMat);
        outerFlame.position.y = 0.28;
        fixture.add(outerFlame);

        const innerFlame = new THREE.Mesh(brazierInnerFlameGeo!, innerFlameMat);
        innerFlame.position.y = 0.21;
        fixture.add(innerFlame);

        // Rising floating ember sparks
        const sparks: THREE.Mesh[] = [];
        for (let s = 0; s < 2; s++) {
          const spark = new THREE.Mesh(brazierSparkGeo!, innerFlameMat);
          spark.position.set(0, 0.34 + s * 0.22, 0);
          fixture.add(spark);
          sparks.push(spark);
        }

        // Warm flickering PointLight (castShadow=false to stay locked at 120+ FPS on WebGPU)
        const pt = new THREE.PointLight(
          lightColor,
          def.intensity,
          Math.max(1, def.distance),
          1.5,
        );
        pt.castShadow = false;
        pt.position.set(0, 0.36, 0);
        fixture.add(pt);

        lightsGroup.add(fixture);
        animatedBraziers.push({
          light: pt,
          baseIntensity: def.intensity,
          baseColor: lightColor.clone(),
          outerFlame,
          innerFlame,
          emberBedMat,
          sparks,
          sparkBaseY: 0.22,
          phase,
          flicker: def.flicker ?? true,
        });
      } else if (kind === "crystal") {
        if (!crystalCoreGeo) {
          crystalCoreGeo = new THREE.OctahedronGeometry(0.22, 0);
          crystalBaseGeo = new THREE.CylinderGeometry(0.15, 0.19, 0.14, 6);
          geometries.push(crystalCoreGeo, crystalBaseGeo);
        }
        if (!wroughtIronMat) {
          wroughtIronMat = new THREE.MeshStandardMaterial({
            color: "#22252b",
            metalness: 0.86,
            roughness: 0.44,
          });
          materials.push(wroughtIronMat);
        }

        const fixture = new THREE.Group();
        fixture.name = `castle_crystal_${i}`;
        fixture.position.copy(worldPos);

        const collar = new THREE.Mesh(crystalBaseGeo!, wroughtIronMat);
        collar.position.y = -0.22;
        fixture.add(collar);

        const crystalMat = new THREE.MeshStandardMaterial({
          color: lightColor,
          emissive: lightColor.clone(),
          emissiveIntensity: 1.9,
          roughness: 0.12,
          metalness: 0.16,
          transparent: true,
          opacity: 0.9,
        });
        materials.push(crystalMat);

        const cluster = new THREE.Group();
        cluster.position.y = 0.06;

        const mainShard = new THREE.Mesh(crystalCoreGeo, crystalMat);
        mainShard.scale.set(0.65, 1.55, 0.65);
        cluster.add(mainShard);

        const shardL = new THREE.Mesh(crystalCoreGeo, crystalMat);
        shardL.scale.set(0.36, 0.9, 0.36);
        shardL.position.set(-0.13, -0.08, 0.06);
        shardL.rotation.set(0.25, 0.4, 0.38);
        cluster.add(shardL);

        const shardR = new THREE.Mesh(crystalCoreGeo, crystalMat);
        shardR.scale.set(0.34, 0.82, 0.34);
        shardR.position.set(0.12, -0.1, -0.05);
        shardR.rotation.set(-0.22, -0.35, -0.4);
        cluster.add(shardR);

        fixture.add(cluster);

        const pt = new THREE.PointLight(
          lightColor,
          def.intensity,
          Math.max(1, def.distance),
          1.5,
        );
        pt.castShadow = false;
        pt.position.set(0, 0.16, 0);
        fixture.add(pt);

        lightsGroup.add(fixture);
        animatedCrystals.push({
          light: pt,
          baseIntensity: def.intensity,
          cluster,
          baseY: 0.06,
          phase,
          flicker: def.flicker ?? true,
        });
      } else {
        // "skylight" — soft vaulted ceiling / oculus architectural sun-bounce fill + subtle sunbeam cone
        if (!skylightBeamGeo) {
          skylightBeamGeo = new THREE.ConeGeometry(1.45, 4.2, 12, 1, true);
          geometries.push(skylightBeamGeo);
        }

        const fixture = new THREE.Group();
        fixture.name = `castle_skylight_${i}`;
        fixture.position.copy(worldPos);

        const pt = new THREE.PointLight(
          lightColor,
          def.intensity,
          Math.max(2, def.distance),
          1.35,
        );
        pt.castShadow = false;
        fixture.add(pt);

        const beamMat = new THREE.MeshBasicMaterial({
          color: lightColor,
          transparent: true,
          opacity: 0.045,
          blending: THREE.AdditiveBlending,
          depthWrite: false,
          side: THREE.DoubleSide,
        });
        materials.push(beamMat);

        const beam = new THREE.Mesh(skylightBeamGeo, beamMat);
        beam.position.y = -2.1;
        fixture.add(beam);

        lightsGroup.add(fixture);
        animatedSkylights.push({
          light: pt,
          baseIntensity: def.intensity,
          beamMat,
          phase,
          flicker: def.flicker ?? false,
        });
      }
    }

    group.add(lightsGroup);
  }

  const landmarks = arena.landmarks ?? [];
  if (landmarks.length > 0) {
    const landmarksGroup = new THREE.Group();
    landmarksGroup.name = "arena_landmarks";

    let bronzeFrameMat: THREE.MeshStandardMaterial | null = null;
    let darkIronMat: THREE.MeshStandardMaterial | null = null;

    const getBronzeMat = () => {
      if (!bronzeFrameMat) {
        bronzeFrameMat = new THREE.MeshStandardMaterial({
          color: "#8a6b3e",
          metalness: 0.82,
          roughness: 0.34,
        });
        materials.push(bronzeFrameMat);
      }
      return bronzeFrameMat;
    };

    const getIronMat = () => {
      if (!darkIronMat) {
        darkIronMat = new THREE.MeshStandardMaterial({
          color: "#23262c",
          metalness: 0.86,
          roughness: 0.42,
        });
        materials.push(darkIronMat);
      }
      return darkIronMat;
    };

    for (let i = 0; i < landmarks.length; i++) {
      const lm = landmarks[i];
      if (!lm) continue;
      const kind: ArenaLandmarkKind = lm.kind ?? "plaque";
      const worldPos = simToRenderPos(lm.pos.x, lm.pos.y, lm.pos.z);
      const accent = lm.accent ?? "#e8bc48";
      const yaw = lm.yaw ?? 0;
      const phase = i * 1.91 + lm.pos.x * 0.011;

      if (kind === "plaque") {
        const plaqueGroup = new THREE.Group();
        plaqueGroup.name = `castle_plaque_${i}`;
        plaqueGroup.position.copy(worldPos);
        plaqueGroup.rotation.y = yaw;

        // Cast-bronze beveled mounting frame
        const frameGeo = new THREE.BoxGeometry(2.38, 0.92, 0.08);
        const studGeo = new THREE.CylinderGeometry(0.036, 0.036, 0.1, 8);
        const faceGeo = new THREE.PlaneGeometry(2.24, 0.78);
        geometries.push(frameGeo, studGeo, faceGeo);

        const frameMesh = new THREE.Mesh(frameGeo, getBronzeMat());
        frameMesh.castShadow = true;
        frameMesh.receiveShadow = true;
        plaqueGroup.add(frameMesh);

        // 4 bronze corner rivets
        const studOffsets: [number, number][] = [
          [-1.08, 0.36],
          [1.08, 0.36],
          [-1.08, -0.36],
          [1.08, -0.36],
        ];
        for (const [sx, sy] of studOffsets) {
          const stud = new THREE.Mesh(studGeo, getBronzeMat());
          stud.rotation.x = Math.PI / 2;
          stud.position.set(sx, sy, 0.01);
          plaqueGroup.add(stud);
        }

        const plaqueTex = createBronzePlaqueTexture(lm.title, lm.subtitle, accent);
        if (plaqueTex) textures.push(plaqueTex);
        const faceMat = new THREE.MeshStandardMaterial({
          color: plaqueTex ? "#ffffff" : "#261d14",
          ...(plaqueTex ? { map: plaqueTex, emissiveMap: plaqueTex } : {}),
          emissive: new THREE.Color("#695229"),
          emissiveIntensity: 0.3,
          metalness: 0.35,
          roughness: 0.44,
        });
        materials.push(faceMat);

        const faceFront = new THREE.Mesh(faceGeo, faceMat);
        faceFront.position.z = 0.044;
        plaqueGroup.add(faceFront);

        landmarksGroup.add(plaqueGroup);
      } else if (kind === "relic") {
        // Secret Vault Easter Egg: Royal Marble & Bronze Pedestal + Hovering Rotating
        // Golden UrT Relic Crown / Tactical Knight Helmet!
        const relicRoot = new THREE.Group();
        relicRoot.name = `castle_relic_${i}`;
        relicRoot.position.copy(worldPos);
        relicRoot.rotation.y = yaw;

        // 1. Stepped octagonal royal pedestal (bound to live castle PBR materials!)
        const plinthGeo = new THREE.CylinderGeometry(0.76, 0.88, 0.22, 8);
        const shaftGeo = new THREE.CylinderGeometry(0.46, 0.56, 0.88, 8);
        const capGeo = new THREE.CylinderGeometry(0.62, 0.48, 0.14, 8);
        const trimTorusGeo = new THREE.TorusGeometry(0.56, 0.028, 8, 16);
        geometries.push(plinthGeo, shaftGeo, capGeo, trimTorusGeo);

        const plinth = new THREE.Mesh(plinthGeo);
        plinth.position.y = 0.11;
        plinth.castShadow = true;
        plinth.receiveShadow = true;
        registry.bindMesh(plinth, "castle/marble_tile");
        relicRoot.add(plinth);

        const shaft = new THREE.Mesh(shaftGeo);
        shaft.position.y = 0.66;
        shaft.castShadow = true;
        shaft.receiveShadow = true;
        registry.bindMesh(shaft, "castle/ashlar_limestone");
        relicRoot.add(shaft);

        const cap = new THREE.Mesh(capGeo, getBronzeMat());
        cap.position.y = 1.17;
        cap.castShadow = true;
        cap.receiveShadow = true;
        relicRoot.add(cap);

        const capTrim = new THREE.Mesh(trimTorusGeo);
        capTrim.rotation.x = Math.PI / 2;
        capTrim.position.y = 1.24;
        registry.bindMesh(capTrim, "castle/gold_relic");
        relicRoot.add(capTrim);

        // Engraved miniature bronze plaque mounted on front of pedestal
        const plateGeo = new THREE.PlaneGeometry(0.86, 0.3);
        geometries.push(plateGeo);
        const plateTex = createBronzePlaqueTexture(lm.title, lm.subtitle, accent);
        if (plateTex) textures.push(plateTex);
        const plateMat = new THREE.MeshStandardMaterial({
          color: plateTex ? "#ffffff" : "#261d14",
          ...(plateTex ? { map: plateTex, emissiveMap: plateTex } : {}),
          emissive: new THREE.Color("#735624"),
          emissiveIntensity: 0.36,
          metalness: 0.4,
          roughness: 0.38,
        });
        materials.push(plateMat);
        const plateMesh = new THREE.Mesh(plateGeo, plateMat);
        plateMesh.position.set(0, 0.66, 0.53);
        relicRoot.add(plateMesh);

        // 2. Floating rotating Golden Royal UrT Relic Crown / Knight Helmet
        const relicPivot = new THREE.Group();
        const baseY = 1.66;
        relicPivot.position.y = baseY;

        const helmDomeGeo = new THREE.SphereGeometry(0.27, 16, 12);
        const helmJawGeo = new THREE.CylinderGeometry(0.255, 0.215, 0.24, 10);
        const visorGeo = new THREE.BoxGeometry(0.37, 0.072, 0.16);
        const crownBandGeo = new THREE.TorusGeometry(0.265, 0.032, 8, 16);
        const crownPointGeo = new THREE.ConeGeometry(0.048, 0.16, 4);
        const jewelGeo = new THREE.OctahedronGeometry(0.032, 0);
        const haloGeo = new THREE.TorusGeometry(0.5, 0.013, 8, 32);
        geometries.push(
          helmDomeGeo,
          helmJawGeo,
          visorGeo,
          crownBandGeo,
          crownPointGeo,
          jewelGeo,
          haloGeo,
        );

        const helmDome = new THREE.Mesh(helmDomeGeo);
        helmDome.scale.set(0.95, 1.06, 1.05);
        helmDome.position.y = 0.06;
        helmDome.castShadow = true;
        registry.bindMesh(helmDome, "castle/gold_relic");
        relicPivot.add(helmDome);

        const helmJaw = new THREE.Mesh(helmJawGeo);
        helmJaw.position.y = -0.07;
        helmJaw.castShadow = true;
        registry.bindMesh(helmJaw, "castle/gold_relic");
        relicPivot.add(helmJaw);

        // Glowing tactical UrT knight visor slit
        const visorMat = new THREE.MeshStandardMaterial({
          color: "#111a24",
          emissive: new THREE.Color(accent),
          emissiveIntensity: 2.1,
          roughness: 0.12,
          metalness: 0.65,
        });
        const rubyMat = new THREE.MeshStandardMaterial({
          color: "#c91c34",
          emissive: "#6b0816",
          emissiveIntensity: 0.9,
          roughness: 0.12,
          metalness: 0.2,
        });
        const sapphireMat = new THREE.MeshStandardMaterial({
          color: "#1e6be8",
          emissive: "#0c347a",
          emissiveIntensity: 0.9,
          roughness: 0.12,
          metalness: 0.2,
        });
        const haloMat = new THREE.MeshBasicMaterial({
          color: new THREE.Color(accent),
          transparent: true,
          opacity: 0.72,
          blending: THREE.AdditiveBlending,
          depthWrite: false,
        });
        materials.push(visorMat, rubyMat, sapphireMat, haloMat);

        const visor = new THREE.Mesh(visorGeo, visorMat);
        visor.position.set(0, 0.03, 0.2);
        relicPivot.add(visor);

        // Royal 8-point golden crown circlet + faceted jewels
        const crownBand = new THREE.Mesh(crownBandGeo);
        crownBand.rotation.x = Math.PI / 2;
        crownBand.position.y = 0.23;
        registry.bindMesh(crownBand, "castle/gold_relic");
        relicPivot.add(crownBand);

        for (let p = 0; p < 8; p++) {
          const ang = (p / 8) * Math.PI * 2;
          const ptMesh = new THREE.Mesh(crownPointGeo);
          ptMesh.position.set(Math.cos(ang) * 0.255, 0.32, Math.sin(ang) * 0.255);
          registry.bindMesh(ptMesh, "castle/gold_relic");
          relicPivot.add(ptMesh);

          const gem = new THREE.Mesh(jewelGeo, p % 2 === 0 ? rubyMat : sapphireMat);
          gem.position.set(Math.cos(ang) * 0.29, 0.235, Math.sin(ang) * 0.29);
          relicPivot.add(gem);
        }

        // Tilted orbiting golden halo ring around the relic
        const haloRing = new THREE.Mesh(haloGeo, haloMat);
        haloRing.position.y = baseY + 0.08;
        haloRing.rotation.x = Math.PI * 0.38;
        relicRoot.add(haloRing);

        // Soft local golden accent light bathing the relic & vault alcove
        const relicLight = new THREE.PointLight("#ffd06b", 6.5, 9.5, 1.5);
        relicLight.castShadow = false;
        relicLight.position.set(0, baseY + 0.22, 0);
        relicRoot.add(relicLight);

        relicRoot.add(relicPivot);
        landmarksGroup.add(relicRoot);
        animatedRelics.push({
          relicPivot,
          haloRing,
          light: relicLight,
          baseY,
          phase,
        });
      } else {
        // "banner" — Hanging medieval heraldic zone marker / royal standard
        const bannerRoot = new THREE.Group();
        bannerRoot.name = `castle_banner_${i}`;
        bannerRoot.position.copy(worldPos);
        bannerRoot.rotation.y = yaw;

        const barGeo = new THREE.CylinderGeometry(0.032, 0.032, 1.58, 8);
        const finialGeo = new THREE.ConeGeometry(0.062, 0.16, 6);
        const clothGeo = new THREE.PlaneGeometry(1.32, 2.15);
        geometries.push(barGeo, finialGeo, clothGeo);

        const bar = new THREE.Mesh(barGeo, getIronMat());
        bar.rotation.z = Math.PI / 2;
        bar.position.y = 1.08;
        bannerRoot.add(bar);

        const finL = new THREE.Mesh(finialGeo, getBronzeMat());
        finL.rotation.z = Math.PI / 2;
        finL.position.set(-0.86, 1.08, 0);
        bannerRoot.add(finL);

        const finR = new THREE.Mesh(finialGeo, getBronzeMat());
        finR.rotation.z = -Math.PI / 2;
        finR.position.set(0.86, 1.08, 0);
        bannerRoot.add(finR);

        // Hang cloth from top bar pivot so it sways naturally in courtyard breeze
        const clothPivot = new THREE.Group();
        clothPivot.position.y = 1.06;

        const bannerTex = createHeraldicBannerTexture(lm.title, lm.subtitle, accent);
        if (bannerTex) textures.push(bannerTex);
        const clothMat = new THREE.MeshStandardMaterial({
          color: bannerTex ? "#ffffff" : "#78141e",
          ...(bannerTex ? { map: bannerTex } : {}),
          roughness: 0.78,
          metalness: 0.06,
          side: THREE.DoubleSide,
        });
        materials.push(clothMat);

        const cloth = new THREE.Mesh(clothGeo, clothMat);
        cloth.position.y = -1.08;
        cloth.castShadow = true;
        cloth.receiveShadow = true;
        clothPivot.add(cloth);

        bannerRoot.add(clothPivot);
        landmarksGroup.add(bannerRoot);
        animatedBanners.push({ clothPivot, phase });
      }
    }

    group.add(landmarksGroup);
  }

  const hasAnimations =
    animatedBraziers.length > 0 ||
    animatedCrystals.length > 0 ||
    animatedSkylights.length > 0 ||
    animatedRelics.length > 0 ||
    animatedBanners.length > 0;

  if (!hasAnimations) return undefined;

  return (elapsedSec: number) => {
    // 1. Organic flickering wrought-iron castle braziers & torches
    for (let i = 0; i < animatedBraziers.length; i++) {
      const b = animatedBraziers[i]!;
      const t = elapsedSec;
      const p = b.phase;
      if (b.flicker) {
        const wave =
          Math.sin(t * 7.3 + p) * 0.45 +
          Math.sin(t * 13.7 + p * 1.7) * 0.32 +
          Math.sin(t * 23.1 + p * 2.9) * 0.23;
        b.light.intensity = Math.max(0.2, b.baseIntensity * (0.88 + wave * 0.16));
        b.emberBedMat.emissiveIntensity = 2.1 + wave * 0.55;
        b.outerFlame.scale.set(0.94 - wave * 0.08, 0.9 + wave * 0.22, 0.94 - wave * 0.08);
        b.outerFlame.rotation.z = Math.sin(t * 5.2 + p) * 0.08;
        b.innerFlame.scale.set(0.92 + wave * 0.1, 0.88 + wave * 0.25, 0.92 + wave * 0.1);
        b.innerFlame.rotation.z = Math.cos(t * 6.4 + p) * 0.07;
      }
      for (let s = 0; s < b.sparks.length; s++) {
        const spark = b.sparks[s]!;
        const cycle = (t * 0.95 + p * 0.37 + s * 0.5) % 1.0;
        const rad = 0.05 + cycle * 0.08;
        spark.position.set(
          Math.cos(t * 4.2 + p + s * 3.1) * rad,
          b.sparkBaseY + cycle * 0.56,
          Math.sin(t * 3.8 + p + s * 2.7) * rad,
        );
        const sc = Math.max(0.05, Math.sin(cycle * Math.PI));
        spark.scale.setScalar(sc);
      }
    }

    // 2. Pulsing vaulted arcane crystals
    for (let i = 0; i < animatedCrystals.length; i++) {
      const c = animatedCrystals[i]!;
      const t = elapsedSec;
      c.cluster.rotation.y = t * 0.45 + c.phase;
      c.cluster.position.y = c.baseY + Math.sin(t * 1.7 + c.phase) * 0.045;
      if (c.flicker) {
        c.light.intensity = c.baseIntensity * (0.9 + Math.sin(t * 2.3 + c.phase) * 0.14);
      }
    }

    // 3. Optional subtle skylight breathing
    for (let i = 0; i < animatedSkylights.length; i++) {
      const sk = animatedSkylights[i]!;
      if (sk.flicker) {
        const pulse = 0.94 + Math.sin(elapsedSec * 1.1 + sk.phase) * 0.08;
        sk.light.intensity = sk.baseIntensity * pulse;
        if (sk.beamMat) sk.beamMat.opacity = 0.045 * pulse;
      }
    }

    // 4. Floating rotating Golden Royal UrT Relic Crown/Helmet
    for (let i = 0; i < animatedRelics.length; i++) {
      const r = animatedRelics[i]!;
      const t = elapsedSec;
      r.relicPivot.position.y = r.baseY + Math.sin(t * 1.9 + r.phase) * 0.075;
      r.relicPivot.rotation.y = t * 0.78 + r.phase;
      r.haloRing.rotation.y = -t * 0.95 + r.phase;
      r.haloRing.rotation.z = t * 0.52;
      r.light.intensity = 6.2 + Math.sin(t * 2.6 + r.phase) * 1.1;
    }

    // 5. Gently swaying medieval heraldic banners
    for (let i = 0; i < animatedBanners.length; i++) {
      const bn = animatedBanners[i]!;
      bn.clothPivot.rotation.x = Math.sin(elapsedSec * 1.45 + bn.phase) * 0.035;
    }
  };
}

const NON_SHADOW_SHADER_RE =
  /(?:glass|window|water|slime|lava|liquid|nonsolid|hollow|flare|beam|glow|fog|mirror|sky|alpha|foliage|leaf|leaves|vine|ivy|bush|plant|tree|grass|fern|hedge|grate|fence|wire|chain|sign|poster|graffiti|(?:^|[_/:-])(?:trans|transparent|light\d*|decal)(?:$|[_/:-]))/i;

const WATER_SHADER_RE = /(?:liquids?\/|(?:^|[/_-])water(?:$|[_/-]))/i;

/**
 * Returns `true` if a BSP shader batch represents opaque structural architecture that should
 * cast directional shadows, excluding translucent water, glass, foliage, decals, and hollow walls.
 */
function isStructuralShadowCaster(shaderName: string, semanticMaterialId?: string): boolean {
  if (
    semanticMaterialId === "castle/water_basin" ||
    semanticMaterialId === "castle/stained_glass" ||
    semanticMaterialId === "glass/architectural" ||
    semanticMaterialId === "volcanic/magma_lava"
  ) {
    return false;
  }
  const trimmed = shaderName.trim();
  if (!trimmed) return true;
  return !NON_SHADOW_SHADER_RE.test(trimmed);
}

/** Returns `true` if a BSP render batch represents a translucent water surface. */
function isWaterSurfaceBatch(shaderName: string, semanticMaterialId: string): boolean {
  if (semanticMaterialId === "castle/water_basin") return true;
  return WATER_SHADER_RE.test(shaderName.trim());
}

interface HorizontalWaterTri {
  minX: number;
  maxX: number;
  minZ: number;
  maxZ: number;
  avgY: number;
  area: number;
}

/**
 * Creates a subdivided horizontal water top-surface BufferGeometry with exact world-space
 * metric UVs (`u = worldX`, `v = worldZ`) so TSL ripples scale seamlessly on pools of any size.
 */
function createWorldUvWaterSurfaceGeometry(
  x0: number,
  x1: number,
  y: number,
  z0: number,
  z1: number,
): THREE.BufferGeometry {
  const sx = x1 - x0;
  const sz = z1 - z0;
  const segX = Math.max(2, Math.min(32, Math.round(sx / 0.75)));
  const segZ = Math.max(2, Math.min(32, Math.round(sz / 0.75)));
  const cols = segX + 1;
  const rows = segZ + 1;

  const positions = new Float32Array(cols * rows * 3);
  const normals = new Float32Array(cols * rows * 3);
  const uvs = new Float32Array(cols * rows * 2);

  let vi = 0;
  let ui = 0;
  for (let iz = 0; iz <= segZ; iz++) {
    const tz = iz / segZ;
    const pz = z0 + sz * tz;
    for (let ix = 0; ix <= segX; ix++) {
      const tx = ix / segX;
      const px = x0 + sx * tx;
      positions[vi] = px;
      positions[vi + 1] = y;
      positions[vi + 2] = pz;
      normals[vi] = 0;
      normals[vi + 1] = 1;
      normals[vi + 2] = 0;
      vi += 3;

      uvs[ui] = px;
      uvs[ui + 1] = pz;
      ui += 2;
    }
  }

  const indices = new Uint32Array(segX * segZ * 6);
  let ii = 0;
  for (let iz = 0; iz < segZ; iz++) {
    for (let ix = 0; ix < segX; ix++) {
      const a = iz * cols + ix;
      const b = a + 1;
      const c = (iz + 1) * cols + ix;
      const d = c + 1;
      // CCW winding when viewed from +Y (facing upward)
      indices[ii++] = a;
      indices[ii++] = c;
      indices[ii++] = d;
      indices[ii++] = a;
      indices[ii++] = d;
      indices[ii++] = b;
    }
  }

  const geo = new THREE.BufferGeometry();
  geo.setAttribute("position", new THREE.BufferAttribute(positions, 3));
  geo.setAttribute("normal", new THREE.BufferAttribute(normals, 3));
  geo.setAttribute("uv", new THREE.BufferAttribute(uvs, 2));
  geo.setIndex(new THREE.Uint32BufferAttribute(indices, 1));
  geo.computeBoundingBox();
  geo.computeBoundingSphere();
  return geo;
}

/**
 * Constructs the 3D WebGPU arena directly from `sim-core`'s authoritative collision brushes,
 * binding every brush to `MaterialRegistry` by Semantic Material ID for instant hot-swapping.
 */
export function buildArenaScene(
  arena: ArenaDefinitionDto,
  registry: MaterialRegistry,
): BuiltArenaScene {
  const group = new THREE.Group();
  group.name = arena.name;

  const geometries: THREE.BufferGeometry[] = [];
  const signMaterials: THREE.Material[] = [];
  const signTextures: THREE.Texture[] = [];
  const sceneBounds = new THREE.Box3();

  for (const brush of arena.brushes) {
    const geo =
      brush.render_shape.kind === "Box"
        ? createWorldUvBoxGeometry(brush.render_shape.min, brush.render_shape.max)
        : createWorldUvRampGeometry(
            brush.render_shape.min,
            brush.render_shape.max,
            brush.render_shape.climb_axis,
          );

    geo.computeBoundingBox();
    if (geo.boundingBox) {
      sceneBounds.union(geo.boundingBox);
    }

    geometries.push(geo);
    const mesh = new THREE.Mesh(geo);
    mesh.name = brush.label ?? `brush_${brush.id}`;
    mesh.castShadow = true;
    mesh.receiveShadow = true;
    registry.bindMesh(mesh, brush.material_id);
    group.add(mesh);
  }

  // Diegetic calibration callout signs only for the Calibration Yard arena
  const isCalibrationArena = !arena.name || arena.name.toLowerCase().includes("calibration");
  const signs: THREE.Mesh[] = isCalibrationArena
    ? [
        createZoneSign(
          "STRAFE-JUMP COURSE",
          "GAPS: 220 / 260 / 300 / 340 QU",
          "#f2b824",
          { x: -840, y: 785, z: 145 },
          0,
        ),
        createZoneSign(
          "220 QU",
          "CIRCLE-JUMP",
          "#2d8cff",
          { x: -340, y: 785, z: 120 },
          0,
          2.3,
          0.8,
        ),
        createZoneSign(
          "260 QU",
          "1× STRAFE",
          "#2d8cff",
          { x: 90, y: 785, z: 120 },
          0,
          2.3,
          0.8,
        ),
        createZoneSign(
          "300 QU",
          "2× STRAFE",
          "#f08c2e",
          { x: 580, y: 785, z: 120 },
          0,
          2.3,
          0.8,
        ),
        createZoneSign(
          "340 QU PRO",
          "3× CHAIN",
          "#ff4d4d",
          { x: 1120, y: 785, z: 120 },
          0,
          2.6,
          0.85,
        ),
        createZoneSign(
          "3× WALL-JUMP CORRIDOR",
          "CHAIN UP TO 3 WALLS -> 160 QU BALCONY",
          "#36e2ff",
          { x: -120, y: -576, z: 215 },
          0,
        ),
        createZoneSign(
          "POWERSLIDE GATE",
          "44 QU CLEARANCE · SPRINT + CROUCH",
          "#f2b824",
          { x: -756, y: -60, z: 102 },
          Math.PI / 2,
        ),
        createZoneSign(
          "SLICK ICE PAD",
          "SURF_SLICK · LOW FRICTION",
          "#6be0ff",
          { x: -920, y: 405, z: 96 },
          0,
          3.4,
          0.95,
        ),
        createZoneSign(
          "STAIRS · RAMPS · LEDGE-GRAB",
          "16 QU STEP-UP + 48/68 QU MANTLE CRATES",
          "#52d17a",
          { x: 608, y: 0, z: 158 },
          -Math.PI / 2,
        ),
      ]
    : [];

  for (const sign of signs) {
    group.add(sign);
    geometries.push(sign.geometry);
    const mat = sign.material as THREE.MeshBasicMaterial;
    signMaterials.push(mat);
    if (mat.map) signTextures.push(mat.map);
  }

  // Optional atmospheric castle point lights (braziers, crystals, skylights) & landmarks (plaques, relics, banners)
  const update = buildArenaLightsAndLandmarks(
    arena,
    registry,
    group,
    geometries,
    signMaterials,
    signTextures,
  );

  return {
    group,
    bounds: sceneBounds.isEmpty() ? undefined : sceneBounds,
    update,
    dispose: () => {
      for (const g of geometries) g.dispose();
      for (const m of signMaterials) m.dispose();
      for (const t of signTextures) t.dispose();
    },
  };
}

/**
 * Constructs a 1:1 Three.js WebGPU PBR scene directly from a compiled Quake III / Urban Terror
 * IBSP v46 map (`crates/bsp-loader`'s `LoadedBspMap`), binding every pre-batched material mesh
 * to `MaterialRegistry` so Texture Pack hot-swaps and TSL layer modifiers (Wetness, Grime,
 * Anti-Tiling, Tac Goggles) update the entire real BSP map with zero shader recompiles.
 */
export function buildBspArenaScene(
  bsp: LoadedBspMapDto,
  registry: MaterialRegistry,
  options: BuildBspArenaOptions = {},
): BuiltArenaScene {
  const group = new THREE.Group();
  group.name = bsp.map_name || "bsp_map";

  const geometries: THREE.BufferGeometry[] = [];
  const localMaterials: THREE.Material[] = [];
  const lightmappedMeshes: THREE.Mesh[] = [];
  const waterMeshes: THREE.Mesh[] = [];
  const existingWaterTris: HorizontalWaterTri[] = [];
  const sceneBounds = new THREE.Box3();
  const lightMapIntensity = options.lightMapIntensity ?? 1.65;

  for (let i = 0; i < bsp.render_meshes.length; i++) {
    const batch = bsp.render_meshes[i];
    if (!batch || batch.positions.length === 0 || batch.indices.length === 0) {
      continue;
    }

    const positions =
      batch.positions instanceof Float32Array
        ? batch.positions
        : new Float32Array(batch.positions);
    const vertexCount = Math.floor(positions.length / 3);
    if (vertexCount === 0) {
      continue;
    }

    const normals =
      batch.normals instanceof Float32Array
        ? batch.normals
        : new Float32Array(batch.normals);
    const uvs =
      batch.uvs instanceof Float32Array ? batch.uvs : new Float32Array(batch.uvs);
    const indices =
      batch.indices instanceof Uint32Array ? batch.indices : new Uint32Array(batch.indices);

    const geo = new THREE.BufferGeometry();
    geo.setAttribute("position", new THREE.BufferAttribute(positions, 3));

    if (normals.length === positions.length) {
      geo.setAttribute("normal", new THREE.BufferAttribute(normals, 3));
    }

    if (uvs.length === vertexCount * 2) {
      geo.setAttribute("uv", new THREE.BufferAttribute(uvs, 2));
    } else {
      geo.setAttribute("uv", new THREE.BufferAttribute(new Float32Array(vertexCount * 2), 2));
    }

    let hasLightmapUvs = false;
    if (batch.lightmap_uvs && batch.lightmap_uvs.length === vertexCount * 2) {
      const lmUvs =
        batch.lightmap_uvs instanceof Float32Array
          ? batch.lightmap_uvs
          : new Float32Array(batch.lightmap_uvs);
      geo.setAttribute("uv1", new THREE.BufferAttribute(lmUvs, 2));
      hasLightmapUvs = true;
    }

    // Always use Uint32 index buffers so large BSP batches (> 65,535 verts) never overflow.
    geo.setIndex(new THREE.Uint32BufferAttribute(indices, 1));

    if (normals.length !== positions.length) {
      geo.computeVertexNormals();
    }

    geo.computeBoundingBox();
    geo.computeBoundingSphere();
    if (geo.boundingBox && !geo.boundingBox.isEmpty()) {
      sceneBounds.union(geo.boundingBox);
    }

    geometries.push(geo);

    const isWater = isWaterSurfaceBatch(batch.shader_name, batch.semantic_material_id);
    const mesh = new THREE.Mesh(geo);
    mesh.name = batch.shader_name || `bsp_batch_${i}`;
    mesh.receiveShadow = true;
    mesh.castShadow = isStructuralShadowCaster(batch.shader_name, batch.semantic_material_id);
    if (isWater) {
      mesh.renderOrder = 2;
    }
    mesh.userData = {
      semanticMaterialId: batch.semantic_material_id,
      shaderName: batch.shader_name,
    };

    registry.bindMesh(mesh, batch.semantic_material_id);
    if (isWater) {
      waterMeshes.push(mesh);
      // Record horizontal water triangles so synthesized liquid_volumes never duplicate existing surfaces.
      for (let t = 0; t + 2 < indices.length; t += 3) {
        const i0 = indices[t]! * 3;
        const i1 = indices[t + 1]! * 3;
        const i2 = indices[t + 2]! * 3;
        if (i0 + 2 >= positions.length || i1 + 2 >= positions.length || i2 + 2 >= positions.length) {
          continue;
        }
        const y0 = positions[i0 + 1]!;
        const y1 = positions[i1 + 1]!;
        const y2 = positions[i2 + 1]!;
        const minY = Math.min(y0, y1, y2);
        const maxY = Math.max(y0, y1, y2);
        if (maxY - minY > 0.18) continue;

        const x0 = positions[i0]!;
        const z0 = positions[i0 + 2]!;
        const x1 = positions[i1]!;
        const z1 = positions[i1 + 2]!;
        const x2 = positions[i2]!;
        const z2 = positions[i2 + 2]!;
        const area = 0.5 * Math.abs((x1 - x0) * (z2 - z0) - (x2 - x0) * (z1 - z0));
        if (area < 1e-4) continue;

        existingWaterTris.push({
          minX: Math.min(x0, x1, x2),
          maxX: Math.max(x0, x1, x2),
          minZ: Math.min(z0, z1, z2),
          maxZ: Math.max(z0, z1, z2),
          avgY: (y0 + y1 + y2) / 3,
          area,
        });
      }
    } else if (hasLightmapUvs) {
      lightmappedMeshes.push(mesh);
    }
    group.add(mesh);
  }

  // Synthesize crisp subdivided translucent reflective water top surfaces for any BSP `liquid_volumes`
  // (e.g. BST swim shafts & pools) whose top height is not already covered by an existing water batch.
  if (bsp.liquid_volumes && bsp.liquid_volumes.length > 0) {
    interface ParsedWaterVol {
      x0: number;
      x1: number;
      y0: number;
      y1: number;
      z0: number;
      z1: number;
      shaderName?: string;
    }

    const waterVols: ParsedWaterVol[] = [];
    for (let i = 0; i < bsp.liquid_volumes.length; i++) {
      const vol = bsp.liquid_volumes[i];
      if (!vol || vol.kind.toLowerCase() !== "water") continue;
      const x0 = vol.bounds.min.x * QU_TO_METERS;
      const x1 = vol.bounds.max.x * QU_TO_METERS;
      const y0 = vol.bounds.min.z * QU_TO_METERS; // Sim Z -> Render Y
      const y1 = vol.bounds.max.z * QU_TO_METERS;
      const z0 = -vol.bounds.max.y * QU_TO_METERS; // Sim Y -> Render -Z
      const z1 = -vol.bounds.min.y * QU_TO_METERS;
      if (x1 - x0 <= 0.05 || y1 - y0 <= 0.05 || z1 - z0 <= 0.05) continue;
      waterVols.push({ x0, x1, y0, y1, z0, z1, shaderName: vol.shader_name });
    }

    for (let i = 0; i < waterVols.length; i++) {
      const v = waterVols[i]!;
      const volArea = (v.x1 - v.x0) * (v.z1 - v.z0);

      // Skip internal horizontal seams directly submerged beneath another stacked water volume.
      let submergedUnderWater = false;
      for (let j = 0; j < waterVols.length; j++) {
        if (i === j) continue;
        const other = waterVols[j]!;
        if (other.y0 <= v.y1 + 0.08 && other.y1 > v.y1 + 0.12) {
          const ox = Math.max(0, Math.min(v.x1, other.x1) - Math.max(v.x0, other.x0));
          const oz = Math.max(0, Math.min(v.z1, other.z1) - Math.max(v.z0, other.z0));
          if (ox * oz >= volArea * 0.75) {
            submergedUnderWater = true;
            break;
          }
        }
      }
      if (submergedUnderWater) continue;

      // Check whether existing horizontal water triangles already cover this water top surface.
      let coveredArea = 0;
      for (let t = 0; t < existingWaterTris.length; t++) {
        const tri = existingWaterTris[t]!;
        if (Math.abs(tri.avgY - v.y1) > 0.16) continue;
        const ox = Math.max(0, Math.min(v.x1, tri.maxX) - Math.max(v.x0, tri.minX));
        const oz = Math.max(0, Math.min(v.z1, tri.maxZ) - Math.max(v.z0, tri.minZ));
        if (ox > 0 && oz > 0) {
          const bboxArea = Math.max(1e-5, (tri.maxX - tri.minX) * (tri.maxZ - tri.minZ));
          coveredArea += tri.area * Math.min(1, (ox * oz) / bboxArea);
        }
      }
      if (coveredArea >= volArea * 0.5) continue;

      // Position 1cm below bounds.max.z to eliminate z-fighting with any coplanar brush edge.
      const surfaceY = v.y1 - 0.01;
      const waterGeo = createWorldUvWaterSurfaceGeometry(v.x0, v.x1, surfaceY, v.z0, v.z1);
      if (waterGeo.boundingBox && !waterGeo.boundingBox.isEmpty()) {
        sceneBounds.union(waterGeo.boundingBox);
      }
      geometries.push(waterGeo);

      const waterMesh = new THREE.Mesh(waterGeo);
      waterMesh.name = v.shaderName
        ? `bsp_water_surface_${v.shaderName}_${i}`
        : `bsp_water_surface_${i}`;
      waterMesh.renderOrder = 2;
      waterMesh.castShadow = false;
      waterMesh.receiveShadow = true;
      waterMesh.userData = {
        semanticMaterialId: "castle/water_basin",
        shaderName: v.shaderName ?? "synthesized_water",
        synthesizedWaterVolume: true,
      };
      registry.bindMesh(waterMesh, "castle/water_basin");
      waterMeshes.push(waterMesh);
      group.add(waterMesh);
    }
  }

  // Decode optional baked Quake III lightmap PNG atlas & apply cleanly via per-scene cloned materials
  // (plus translucent double-sided animated clones for all BSP water surfaces) so MaterialRegistry's
  // shared materials stay unpolluted across map switches and Texture Pack hot-swaps retain both!
  let disposed = false;
  let lightmapTexture: THREE.Texture | null = null;
  let lightmapImage: HTMLImageElement | null = null;
  const baseToLightmappedMat = new Map<THREE.Material, THREE.Material>();
  const activeClonedLightmapMats = new Set<THREE.Material>();
  const baseToWaterMat = new Map<THREE.Material, THREE.Material>();
  const activeClonedWaterMats = new Set<THREE.Material>();

  const syncWaterMaterials = (): void => {
    if (disposed || waterMeshes.length === 0) return;

    const usedWaterClones = new Set<THREE.Material>();
    for (let i = 0; i < waterMeshes.length; i++) {
      const mesh = waterMeshes[i]!;
      const curMat = mesh.material;
      if (Array.isArray(curMat)) continue;

      if (activeClonedWaterMats.has(curMat)) {
        usedWaterClones.add(curMat);
        continue;
      }

      // If MaterialRegistry's active water material already provides native translucent
      // double-sided Fresnel water (transparent + DoubleSide + depthWrite=false), preserve it directly!
      if (curMat.transparent && curMat.side === THREE.DoubleSide && !curMat.depthWrite) {
        continue;
      }

      let cloned = baseToWaterMat.get(curMat);
      if (!cloned) {
        cloned = curMat.clone();
        cloned.transparent = true;
        cloned.opacity = 0.74;
        cloned.depthWrite = false;
        cloned.side = THREE.DoubleSide;
        cloned.needsUpdate = true;
        baseToWaterMat.set(curMat, cloned);
        activeClonedWaterMats.add(cloned);
      }
      mesh.material = cloned;
      usedWaterClones.add(cloned);
    }

    if (usedWaterClones.size < activeClonedWaterMats.size) {
      for (const [baseMat, cloneMat] of baseToWaterMat.entries()) {
        if (!usedWaterClones.has(cloneMat)) {
          cloneMat.dispose();
          baseToWaterMat.delete(baseMat);
          activeClonedWaterMats.delete(cloneMat);
        }
      }
    }
  };

  const syncLightmapMaterials = (): void => {
    if (disposed || !lightmapTexture || lightmappedMeshes.length === 0) return;

    const usedClones = new Set<THREE.Material>();
    for (let i = 0; i < lightmappedMeshes.length; i++) {
      const mesh = lightmappedMeshes[i]!;
      const curMat = mesh.material;
      if (Array.isArray(curMat)) continue;

      if (activeClonedLightmapMats.has(curMat)) {
        usedClones.add(curMat);
        continue;
      }

      // MaterialRegistry assigned or hot-swapped a fresh base material (initial bind, async external
      // Poly Haven PBR arrival, Texture Pack switch, or Quality Tier change) -> clone with lightMap!
      let cloned = baseToLightmappedMat.get(curMat);
      if (!cloned) {
        cloned = curMat.clone();
        const lmCapable = cloned as THREE.Material & {
          lightMap?: THREE.Texture | null;
          lightMapIntensity?: number;
          lightMapNode?: unknown;
        };
        lmCapable.lightMap = lightmapTexture;
        lmCapable.lightMapIntensity = lightMapIntensity;
        // Explicitly bind TSL lightMapNode on NodeMaterials so WebGPU always samples uv(1)
        // with flipY=true matching crates/bsp-loader/src/lightmap.rs!
        if ("lightMapNode" in cloned) {
          lmCapable.lightMapNode = texture(lightmapTexture, uv(1))
            .rgb.mul(float(lightMapIntensity));
        }
        cloned.needsUpdate = true;
        baseToLightmappedMat.set(curMat, cloned);
        activeClonedLightmapMats.add(cloned);
      }
      mesh.material = cloned;
      usedClones.add(cloned);
    }

    // Dispose any superseded clones after a Texture Pack swap or async texture upgrade
    if (usedClones.size < activeClonedLightmapMats.size) {
      for (const [baseMat, cloneMat] of baseToLightmappedMat.entries()) {
        if (!usedClones.has(cloneMat)) {
          cloneMat.dispose();
          baseToLightmappedMat.delete(baseMat);
          activeClonedLightmapMats.delete(cloneMat);
        }
      }
    }
  };

  syncWaterMaterials();

  let unsubscribePack: (() => void) | null = null;
  const atlasB64 = bsp.lightmap_atlas_png_b64?.trim();
  if (
    atlasB64 &&
    lightmappedMeshes.length > 0 &&
    typeof Image !== "undefined"
  ) {
    const img = new Image();
    lightmapImage = img;
    img.decoding = "async";
    img.onload = () => {
      if (disposed) return;
      const tex = new THREE.Texture(img);
      tex.name = `${bsp.map_name || "bsp"}_lightmap_atlas`;
      tex.channel = 1; // Sample BufferGeometry 'uv1' lightmap atlas coordinates in WebGPU/TSL
      tex.flipY = true; // Matches crates/bsp-loader lightmap.rs `v = 1.0 - px_y / height` convention
      tex.minFilter = THREE.LinearFilter;
      tex.magFilter = THREE.LinearFilter;
      tex.generateMipmaps = false;
      tex.wrapS = THREE.ClampToEdgeWrapping;
      tex.wrapT = THREE.ClampToEdgeWrapping;
      tex.colorSpace = THREE.SRGBColorSpace;
      tex.needsUpdate = true;

      lightmapTexture = tex;
      syncLightmapMaterials();
    };
    img.src = atlasB64.startsWith("data:")
      ? atlasB64
      : `data:image/png;base64,${atlasB64}`;
  }

  if (atlasB64 || waterMeshes.length > 0) {
    unsubscribePack = registry.onPackChange(() => {
      syncLightmapMaterials();
      syncWaterMaterials();
    });
  }

  // Subtle translucent glowing cyan portal gates & compact pads for jump-map teleporters.
  // Large multi-room fall-catch safety triggers are skipped so they never obscure jump halls.
  const teleporterGroup = new THREE.Group();
  teleporterGroup.name = "bsp_teleporters";
  teleporterGroup.visible = options.showTeleporters ?? true;

  if (bsp.teleporters && bsp.teleporters.length > 0) {
    let portalFillMat: THREE.MeshBasicMaterial | null = null;
    let portalEdgeMat: THREE.LineBasicMaterial | null = null;

    for (let i = 0; i < bsp.teleporters.length; i++) {
      const tp = bsp.teleporters[i];
      if (!tp) continue;

      const x0 = tp.bounds.min.x * QU_TO_METERS;
      const x1 = tp.bounds.max.x * QU_TO_METERS;
      const y0 = tp.bounds.min.z * QU_TO_METERS; // Sim Z -> Render Y
      const y1 = tp.bounds.max.z * QU_TO_METERS;
      const z0 = -tp.bounds.max.y * QU_TO_METERS; // Sim Y -> Render -Z
      const z1 = -tp.bounds.min.y * QU_TO_METERS;

      const sx = x1 - x0;
      const sy = y1 - y0;
      const sz = z1 - z0;
      if (sx <= 0 || sy <= 0 || sz <= 0) continue;

      const maxDim = Math.max(sx, sy, sz);
      const minDim = Math.min(sx, sy, sz);
      const isFlatPad = sy < 1.0;

      // Render genuine vertical portal gates (<= 10.5m) & compact floor pads (<= 8.5m),
      // omitting giant pit-reset triggers (often 20m..270m wide).
      const isWalkInGate = !isFlatPad && maxDim <= 10.5 && minDim <= 1.5;
      const isCompactPad = isFlatPad && Math.max(sx, sz) <= 8.5 && minDim <= 1.0;
      if (!isWalkInGate && !isCompactPad) continue;

      if (!portalFillMat) {
        portalFillMat = new THREE.MeshBasicMaterial({
          color: 0x22e8ff,
          transparent: true,
          opacity: 0.16,
          depthWrite: false,
          blending: THREE.AdditiveBlending,
          side: THREE.DoubleSide,
        });
        localMaterials.push(portalFillMat);
      }
      if (!portalEdgeMat) {
        portalEdgeMat = new THREE.LineBasicMaterial({
          color: 0x62f7ff,
          transparent: true,
          opacity: 0.72,
          depthWrite: false,
        });
        localMaterials.push(portalEdgeMat);
      }

      const visX = Math.max(sx, 0.08);
      const visY = Math.max(sy, 0.08);
      const visZ = Math.max(sz, 0.08);

      const boxGeo = new THREE.BoxGeometry(visX, visY, visZ);
      const edgesGeo = new THREE.EdgesGeometry(boxGeo);
      geometries.push(boxGeo, edgesGeo);

      const cx = (x0 + x1) * 0.5;
      const cy = (y0 + y1) * 0.5 + (isFlatPad ? 0.04 : 0);
      const cz = (z0 + z1) * 0.5;
      const targetLabel = tp.target ?? tp.target_name ?? `teleporter_${i}`;

      const portalMesh = new THREE.Mesh(boxGeo, portalFillMat);
      portalMesh.name = `teleporter_portal_${targetLabel}`;
      portalMesh.position.set(cx, cy, cz);
      portalMesh.castShadow = false;
      portalMesh.receiveShadow = false;
      portalMesh.userData = {
        teleporterTarget: targetLabel,
        destPos: tp.dest_pos,
        destYaw: tp.dest_yaw,
      };

      const frameLines = new THREE.LineSegments(edgesGeo, portalEdgeMat);
      frameLines.name = `teleporter_frame_${targetLabel}`;
      frameLines.position.set(cx, cy, cz);

      teleporterGroup.add(portalMesh, frameLines);
    }
  }

  if (teleporterGroup.children.length > 0) {
    group.add(teleporterGroup);
  }

  const needsPerFrameMaterialSync = Boolean(atlasB64) || waterMeshes.length > 0;

  return {
    group,
    bounds: sceneBounds.isEmpty() ? undefined : sceneBounds,
    teleporterGroup,
    update: needsPerFrameMaterialSync
      ? () => {
          syncLightmapMaterials();
          syncWaterMaterials();
        }
      : undefined,
    dispose: () => {
      disposed = true;
      unsubscribePack?.();
      if (lightmapImage) {
        lightmapImage.onload = null;
        lightmapImage = null;
      }
      for (const cloneMat of activeClonedLightmapMats) {
        cloneMat.dispose();
      }
      activeClonedLightmapMats.clear();
      baseToLightmappedMat.clear();
      for (const waterMat of activeClonedWaterMats) {
        waterMat.dispose();
      }
      activeClonedWaterMats.clear();
      baseToWaterMat.clear();
      if (lightmapTexture) {
        lightmapTexture.dispose();
        lightmapTexture = null;
      }
      for (const g of geometries) g.dispose();
      for (const m of localMaterials) m.dispose();
    },
  };
}
