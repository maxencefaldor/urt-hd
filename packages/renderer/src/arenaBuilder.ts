import * as THREE from "three";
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

export interface ArenaDefinitionDto {
  name: string;
  spawn_pos: SimVec3;
  spawn_yaw: number;
  brushes: ArenaBrushDto[];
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

  // Default & "+x" ramp climbs toward +X (high end at x1, low end at x0)
  if (climbAxis === "+x" || climbAxis !== "-x") {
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
  } else {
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
  dispose: () => void;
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

  for (const brush of arena.brushes) {
    const geo =
      brush.render_shape.kind === "Box"
        ? createWorldUvBoxGeometry(brush.render_shape.min, brush.render_shape.max)
        : createWorldUvRampGeometry(
            brush.render_shape.min,
            brush.render_shape.max,
            brush.render_shape.climb_axis,
          );

    geometries.push(geo);
    const mesh = new THREE.Mesh(geo);
    mesh.name = brush.label ?? `brush_${brush.id}`;
    mesh.castShadow = true;
    mesh.receiveShadow = true;
    registry.bindMesh(mesh, brush.material_id);
    group.add(mesh);
  }

  // Diegetic calibration callout signs matching exact arena wing landmarks
  const signs: THREE.Mesh[] = [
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
  ];

  for (const sign of signs) {
    group.add(sign);
    geometries.push(sign.geometry);
    const mat = sign.material as THREE.MeshBasicMaterial;
    signMaterials.push(mat);
    if (mat.map) signTextures.push(mat.map);
  }

  return {
    group,
    dispose: () => {
      for (const g of geometries) g.dispose();
      for (const m of signMaterials) m.dispose();
      for (const t of signTextures) t.dispose();
    },
  };
}
