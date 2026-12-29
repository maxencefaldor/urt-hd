import * as THREE from "three";
import type { ProceduralPbrSpec, QualityTier } from "./types.js";

export interface GeneratedPbrTextureSet {
  albedo: THREE.DataTexture;
  normal: THREE.DataTexture;
  /** Packed ORM texture: R = AO, G = Roughness, B = Metalness. */
  orm: THREE.DataTexture;
}

function qualityToResolution(tier: QualityTier): number {
  switch (tier) {
    case "low":
      return 128;
    case "medium":
      return 256;
    case "high":
      return 512;
    case "ultra":
      return 512;
  }
}

function parseHexRgb(hex: string): [number, number, number] {
  const clean = hex.replace("#", "");
  const n = parseInt(clean, 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function hash2d(x: number, y: number, seed: number): number {
  let h = (x * 374761393 + y * 668265263 + seed * 1442695041) | 0;
  h = ((h ^ (h >> 13)) * 1274126177) | 0;
  return ((h ^ (h >> 16)) >>> 0) / 4294967295;
}

function tileableValueNoise(
  u: number,
  v: number,
  period: number,
  seed: number,
): number {
  const fx = u * period;
  const fy = v * period;
  const x0 = Math.floor(fx);
  const y0 = Math.floor(fy);
  const tx = fx - x0;
  const ty = fy - y0;
  const sx = tx * tx * (3 - 2 * tx);
  const sy = ty * ty * (3 - 2 * ty);

  const ix0 = ((x0 % period) + period) % period;
  const iy0 = ((y0 % period) + period) % period;
  const ix1 = (ix0 + 1) % period;
  const iy1 = (iy0 + 1) % period;

  const n00 = hash2d(ix0, iy0, seed);
  const n10 = hash2d(ix1, iy0, seed);
  const n01 = hash2d(ix0, iy1, seed);
  const n11 = hash2d(ix1, iy1, seed);

  const nx0 = n00 + (n10 - n00) * sx;
  const nx1 = n01 + (n11 - n01) * sx;
  return nx0 + (nx1 - nx0) * sy;
}

function tileableFbm(u: number, v: number, basePeriod: number, octaves: number, seed: number): number {
  let sum = 0;
  let amp = 0.5;
  let norm = 0;
  let period = basePeriod;
  for (let i = 0; i < octaves; i++) {
    sum += tileableValueNoise(u, v, period, seed + i * 31) * amp;
    norm += amp;
    amp *= 0.5;
    period *= 2;
  }
  return sum / norm;
}

function clampByte(v: number): number {
  return Math.max(0, Math.min(255, Math.round(v)));
}

function lerp(a: number, b: number, t: number): number {
  return a + (b - a) * t;
}

/**
 * Generates crisp, seamless, tileable PBR texture maps (Albedo, Tangent-Space Normal,
 * and ORM-packed AO/Roughness/Metallic) directly into GPU-ready DataTextures.
 */
export function generateProceduralPbrSet(
  spec: ProceduralPbrSpec,
  tier: QualityTier,
): GeneratedPbrTextureSet {
  const size = qualityToResolution(tier);
  const pixelCount = size * size;

  const albedoData = new Uint8Array(pixelCount * 4);
  const ormData = new Uint8Array(pixelCount * 4);
  const heightField = new Float32Array(pixelCount);

  const baseRgb = parseHexRgb(spec.baseColor);
  const secRgb = parseHexRgb(spec.secondaryColor);
  const accRgb = parseHexRgb(spec.accentColor);

  const seed =
    spec.pattern.split("").reduce((acc, ch) => acc * 31 + ch.charCodeAt(0), 17) & 0xffff;

  for (let y = 0; y < size; y++) {
    const v = y / size;
    for (let x = 0; x < size; x++) {
      const u = x / size;
      const idx = y * size + x;
      const p4 = idx * 4;

      const macro = tileableFbm(u, v, 4, 3, seed);
      const grain = tileableFbm(u, v, 16, 3, seed + 101);
      const micro = tileableValueNoise(u, v, 64, seed + 211);

      let r = lerp(baseRgb[0], secRgb[0], macro * 0.55 + grain * 0.25);
      let g = lerp(baseRgb[1], secRgb[1], macro * 0.55 + grain * 0.25);
      let b = lerp(baseRgb[2], secRgb[2], macro * 0.55 + grain * 0.25);

      let height = macro * 0.35 + grain * 0.45 + micro * 0.2;
      let ao = 0.86 + height * 0.14;
      let rough = spec.roughnessBase + (grain - 0.5) * spec.roughnessVariance;
      let metal = spec.metalnessBase;

      switch (spec.pattern) {
        case "concrete_grid": {
          // Architectural poured concrete slabs with Quake-unit calibration grid & expansion joints
          const seam = u < 0.014 || u > 0.986 || v < 0.014 || v > 0.986;
          const subGrid =
            Math.abs(((u * 4) % 1) - 0.5) > 0.485 || Math.abs(((v * 4) % 1) - 0.5) > 0.485;
          const cornerCross =
            (Math.min(u, 1 - u) < 0.06 && Math.min(v, 1 - v) < 0.014) ||
            (Math.min(v, 1 - v) < 0.06 && Math.min(u, 1 - u) < 0.014);

          if (seam) {
            r *= 0.45;
            g *= 0.45;
            b *= 0.45;
            height *= 0.15;
            ao = 0.45;
            rough = Math.min(0.98, rough + 0.15);
          } else if (cornerCross) {
            r = lerp(r, accRgb[0], 0.72);
            g = lerp(g, accRgb[1], 0.72);
            b = lerp(b, accRgb[2], 0.72);
            height += 0.08;
          } else if (subGrid) {
            r = lerp(r, secRgb[0], 0.45);
            g = lerp(g, secRgb[1], 0.45);
            b = lerp(b, secRgb[2], 0.45);
            height -= 0.12;
            ao *= 0.88;
          }
          break;
        }

        case "concrete_wall": {
          // Brutalist poured architectural wall panels with recessed horizontal seams & form-tie holes
          const panelV = (v * 2) % 1;
          const panelU = (u * 2) % 1;
          const joint = panelV < 0.02 || panelU < 0.014;
          const tieDx = Math.min(Math.abs(panelU - 0.25), Math.abs(panelU - 0.75));
          const tieDy = Math.abs(panelV - 0.5);
          const tieDist = Math.hypot(tieDx, tieDy);

          if (joint) {
            r *= 0.48;
            g *= 0.48;
            b *= 0.48;
            height = 0.1;
            ao = 0.42;
            rough = 0.95;
          } else if (tieDist < 0.024) {
            const rim = tieDist > 0.016;
            r *= rim ? 0.8 : 0.32;
            g *= rim ? 0.8 : 0.32;
            b *= rim ? 0.8 : 0.32;
            height = rim ? 0.42 : 0.06;
            ao = rim ? 0.78 : 0.35;
          }
          break;
        }

        case "concrete_clean": {
          // Smooth architectural deck concrete with crisp beveled tile borders & accent inset
          const border = Math.min(u, 1 - u, v, 1 - v);
          if (border < 0.018) {
            r *= 0.55;
            g *= 0.55;
            b *= 0.55;
            height = 0.15;
            ao = 0.52;
          } else if (border < 0.032) {
            r = lerp(r, accRgb[0], 0.28);
            g = lerp(g, accRgb[1], 0.28);
            b = lerp(b, accRgb[2], 0.28);
            height += 0.12;
          }
          break;
        }

        case "asphalt": {
          // High-traction dark asphalt aggregate with subtle lane markings & micro pebbles
          const pebble = micro * 0.65 + grain * 0.35;
          r = lerp(baseRgb[0], secRgb[0], pebble);
          g = lerp(baseRgb[1], secRgb[1], pebble);
          b = lerp(baseRgb[2], secRgb[2], pebble);
          height = pebble * 0.85 + macro * 0.15;
          rough = spec.roughnessBase + (0.5 - pebble) * 0.22;

          // Subtle directional traction chevron / center dash accent
          if (Math.abs(v - 0.5) < 0.03 && u > 0.15 && u < 0.85) {
            r = lerp(r, accRgb[0], 0.65);
            g = lerp(g, accRgb[1], 0.65);
            b = lerp(b, accRgb[2], 0.65);
            rough = Math.max(0.35, rough - 0.15);
          }
          break;
        }

        case "metal_walljump": {
          // Tactical ribbed brushed-steel wall-jump panel with bolted perimeter & grip chevrons
          const brush = tileableValueNoise(u * 0.25, v * 4, 32, seed + 55);
          const edge = Math.min(u, 1 - u, v, 1 - v);
          const ribWave = Math.sin(((u + v) * 8) * Math.PI * 2);
          const inRibZone = edge > 0.08 && edge < 0.42;

          r = lerp(baseRgb[0], secRgb[0], brush * 0.5 + macro * 0.3);
          g = lerp(baseRgb[1], secRgb[1], brush * 0.5 + macro * 0.3);
          b = lerp(baseRgb[2], secRgb[2], brush * 0.5 + macro * 0.3);
          height = 0.5 + brush * 0.15;
          metal = spec.metalnessBase;
          rough = spec.roughnessBase + (brush - 0.5) * 0.18;

          if (edge < 0.022) {
            r *= 0.4;
            g *= 0.4;
            b *= 0.4;
            height = 0.1;
            ao = 0.45;
          } else if (edge < 0.06) {
            // Accent frame border (high-visibility wall-jump readability!)
            r = lerp(r, accRgb[0], 0.72);
            g = lerp(g, accRgb[1], 0.72);
            b = lerp(b, accRgb[2], 0.72);
            height = 0.78;
            rough = Math.max(0.22, rough - 0.12);
          } else if (inRibZone && ribWave > 0.45) {
            r = lerp(r, accRgb[0], 0.25);
            g = lerp(g, accRgb[1], 0.25);
            b = lerp(b, accRgb[2], 0.25);
            height = 0.85;
            rough = Math.max(0.18, rough - 0.14);
            metal = Math.min(1.0, metal + 0.12);
          }

          // Corner rivets
          const rx = Math.min(Math.abs(u - 0.04), Math.abs(u - 0.96));
          const ry = Math.min(Math.abs(v - 0.04), Math.abs(v - 0.96));
          if (Math.hypot(rx, ry) < 0.014) {
            height = 0.95;
            r = Math.min(255, r * 1.25);
            g = Math.min(255, g * 1.25);
            b = Math.min(255, b * 1.25);
          }
          break;
        }

        case "metal_trim": {
          // Dark architectural structural I-beam & anodized panel steel
          const brush = tileableValueNoise(u * 6, v * 0.5, 32, seed + 77);
          const seam = v < 0.03 || v > 0.97 || u < 0.02 || u > 0.98;
          r = lerp(baseRgb[0], secRgb[0], brush * 0.5);
          g = lerp(baseRgb[1], secRgb[1], brush * 0.5);
          b = lerp(baseRgb[2], secRgb[2], brush * 0.5);
          height = seam ? 0.12 : 0.55 + brush * 0.15;
          ao = seam ? 0.5 : 0.9;
          rough = spec.roughnessBase + (brush - 0.5) * 0.16;
          break;
        }

        case "wood_crate": {
          // Military tactical crate: directional wood grain planks + heavy corner frame braces
          const plank = Math.floor(v * 5);
          const plankV = (v * 5) % 1;
          const woodGrain = tileableFbm(u * 0.5, v * 4, 8, 3, seed + plank * 19);
          const ring = 0.5 + 0.5 * Math.sin((v * 28 + woodGrain * 5.0) * Math.PI);
          const edge = Math.min(u, 1 - u, v, 1 - v);
          const diag = Math.abs(u - v) < 0.055;

          const tone = 0.78 + woodGrain * 0.28 + ring * 0.12;
          r = baseRgb[0] * tone;
          g = baseRgb[1] * tone;
          b = baseRgb[2] * tone;
          height = 0.45 + woodGrain * 0.2 + ring * 0.08;
          rough = spec.roughnessBase + (0.5 - ring) * 0.14;

          if (plankV < 0.035 && edge > 0.09) {
            r *= 0.38;
            g *= 0.38;
            b *= 0.38;
            height = 0.1;
            ao = 0.45;
          }
          if (edge < 0.09 || diag) {
            // Raised timber/metal reinforcement frame
            r = lerp(secRgb[0], accRgb[0], edge < 0.03 ? 0.55 : 0.15) * (0.9 + woodGrain * 0.2);
            g = lerp(secRgb[1], accRgb[1], edge < 0.03 ? 0.55 : 0.15) * (0.9 + woodGrain * 0.2);
            b = lerp(secRgb[2], accRgb[2], edge < 0.03 ? 0.55 : 0.15) * (0.9 + woodGrain * 0.2);
            height = 0.82 + woodGrain * 0.1;
            if (edge < 0.03) {
              metal = 0.65;
              rough = 0.38;
            }
          }
          break;
        }

        case "brick": {
          // Running-bond industrial brickwork with recessed mortar & per-brick color shift
          const rows = 8;
          const cols = 4;
          const row = Math.floor(v * rows);
          const rowV = (v * rows) % 1;
          const uShift = (u * cols + (row % 2) * 0.5) % cols;
          const col = Math.floor(uShift);
          const colU = uShift - col;

          const mortar = rowV < 0.1 || colU < 0.055;
          if (mortar) {
            r = secRgb[0] * (0.85 + grain * 0.3);
            g = secRgb[1] * (0.85 + grain * 0.3);
            b = secRgb[2] * (0.85 + grain * 0.3);
            height = 0.12 + micro * 0.08;
            ao = 0.48;
            rough = 0.94;
          } else {
            const brickRand = hash2d(col, row, seed + 9);
            const tint = 0.8 + brickRand * 0.35;
            r = lerp(baseRgb[0], accRgb[0], brickRand * 0.35) * tint * (0.88 + grain * 0.24);
            g = lerp(baseRgb[1], accRgb[1], brickRand * 0.35) * tint * (0.88 + grain * 0.24);
            b = lerp(baseRgb[2], accRgb[2], brickRand * 0.35) * tint * (0.88 + grain * 0.24);
            height = 0.68 + grain * 0.22 + micro * 0.08;
            ao = 0.92;
            rough = spec.roughnessBase + (brickRand - 0.5) * 0.18;
          }
          break;
        }

        case "hazard_stripe": {
          // Crisp industrial 45-degree yellow/black hazard tape with scuffed paint wear
          const stripe = ((u + v) * 4) % 1;
          const isAccent = stripe < 0.5;
          const wear = macro > 0.72 ? (macro - 0.72) * 2.4 : 0;
          const src = isAccent ? accRgb : baseRgb;
          r = lerp(src[0], secRgb[0], wear * 0.6) * (0.92 + grain * 0.16);
          g = lerp(src[1], secRgb[1], wear * 0.6) * (0.92 + grain * 0.16);
          b = lerp(src[2], secRgb[2], wear * 0.6) * (0.92 + grain * 0.16);
          height = isAccent ? 0.62 - wear * 0.2 : 0.48;
          rough = isAccent ? 0.36 + wear * 0.35 : 0.52;
          metal = wear * 0.45;
          break;
        }

        case "ice_slick": {
          // Glossy fractured ice slab with specular crystal veins
          const crack = Math.abs(tileableFbm(u * 2, v * 2, 6, 3, seed + 404) - 0.5);
          const vein = crack < 0.03 ? 1.0 - crack / 0.03 : 0.0;
          r = lerp(lerp(baseRgb[0], secRgb[0], macro), accRgb[0], vein * 0.75);
          g = lerp(lerp(baseRgb[1], secRgb[1], macro), accRgb[1], vein * 0.75);
          b = lerp(lerp(baseRgb[2], secRgb[2], macro), accRgb[2], vein * 0.75);
          height = 0.75 - vein * 0.35 + grain * 0.1;
          rough = Math.max(0.05, spec.roughnessBase + vein * 0.28 + (grain - 0.5) * 0.08);
          metal = spec.metalnessBase;
          break;
        }
      }

      heightField[idx] = height;
      albedoData[p4] = clampByte(r);
      albedoData[p4 + 1] = clampByte(g);
      albedoData[p4 + 2] = clampByte(b);
      albedoData[p4 + 3] = 255;

      // ORM packed texture: R = Ambient Occlusion, G = Roughness, B = Metalness
      ormData[p4] = clampByte(ao * 255);
      ormData[p4 + 1] = clampByte(Math.max(0.04, Math.min(0.99, rough)) * 255);
      ormData[p4 + 2] = clampByte(Math.max(0.0, Math.min(1.0, metal)) * 255);
      ormData[p4 + 3] = 255;
    }
  }

  // Sobel tangent-space Normal Map synthesized cleanly from heightField (tileable wrap)
  const normalData = new Uint8Array(pixelCount * 4);
  const strength = spec.bumpDepth * 4.2;

  const sampleH = (sx: number, sy: number): number => {
    const wx = ((sx % size) + size) % size;
    const wy = ((sy % size) + size) % size;
    return heightField[wy * size + wx] ?? 0.5;
  };

  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const tl = sampleH(x - 1, y - 1);
      const t = sampleH(x, y - 1);
      const tr = sampleH(x + 1, y - 1);
      const l = sampleH(x - 1, y);
      const r = sampleH(x + 1, y);
      const bl = sampleH(x - 1, y + 1);
      const b = sampleH(x, y + 1);
      const br = sampleH(x + 1, y + 1);

      const dx = (tr + 2 * r + br - (tl + 2 * l + bl)) * strength;
      const dy = (bl + 2 * b + br - (tl + 2 * t + tr)) * strength;
      const dz = 1.0;
      const invLen = 1.0 / Math.hypot(dx, dy, dz);

      const nx = -dx * invLen;
      const ny = -dy * invLen;
      const nz = dz * invLen;

      const p4 = (y * size + x) * 4;
      normalData[p4] = clampByte((nx * 0.5 + 0.5) * 255);
      normalData[p4 + 1] = clampByte((ny * 0.5 + 0.5) * 255);
      normalData[p4 + 2] = clampByte((nz * 0.5 + 0.5) * 255);
      normalData[p4 + 3] = 255;
    }
  }

  const configureTex = (
    data: Uint8Array,
    colorSpace: THREE.ColorSpace,
  ): THREE.DataTexture => {
    const tex = new THREE.DataTexture(data, size, size, THREE.RGBAFormat);
    tex.wrapS = THREE.RepeatWrapping;
    tex.wrapT = THREE.RepeatWrapping;
    tex.colorSpace = colorSpace;
    tex.generateMipmaps = true;
    tex.minFilter = THREE.LinearMipmapLinearFilter;
    tex.magFilter = THREE.LinearFilter;
    tex.anisotropy = 8;
    tex.needsUpdate = true;
    return tex;
  };

  return {
    albedo: configureTex(albedoData, THREE.SRGBColorSpace),
    normal: configureTex(normalData, THREE.NoColorSpace),
    orm: configureTex(ormData, THREE.NoColorSpace),
  };
}
