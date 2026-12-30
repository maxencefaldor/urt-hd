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
      return 1024;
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

function tileableAnisoNoise(
  u: number,
  v: number,
  periodX: number,
  periodY: number,
  seed: number,
): number {
  const fx = u * periodX;
  const fy = v * periodY;
  const x0 = Math.floor(fx);
  const y0 = Math.floor(fy);
  const tx = fx - x0;
  const ty = fy - y0;
  const sx = tx * tx * (3 - 2 * tx);
  const sy = ty * ty * (3 - 2 * ty);

  const ix0 = ((x0 % periodX) + periodX) % periodX;
  const iy0 = ((y0 % periodY) + periodY) % periodY;
  const ix1 = (ix0 + 1) % periodX;
  const iy1 = (iy0 + 1) % periodY;

  const n00 = hash2d(ix0, iy0, seed);
  const n10 = hash2d(ix1, iy0, seed);
  const n01 = hash2d(ix0, iy1, seed);
  const n11 = hash2d(ix1, iy1, seed);

  const nx0 = n00 + (n10 - n00) * sx;
  const nx1 = n01 + (n11 - n01) * sx;
  return nx0 + (nx1 - nx0) * sy;
}

function tileableAnisoFbm(
  u: number,
  v: number,
  basePeriodX: number,
  basePeriodY: number,
  octaves: number,
  seed: number,
): number {
  let sum = 0;
  let amp = 0.5;
  let norm = 0;
  let px = basePeriodX;
  let py = basePeriodY;
  for (let i = 0; i < octaves; i++) {
    sum += tileableAnisoNoise(u, v, px, py, seed + i * 37) * amp;
    norm += amp;
    amp *= 0.5;
    px *= 2;
    py *= 2;
  }
  return sum / norm;
}

function tileableVoronoi(u: number, v: number, period: number, seed: number): number {
  const fx = u * period;
  const fy = v * period;
  const cx = Math.floor(fx);
  const cy = Math.floor(fy);
  const lx = fx - cx;
  const ly = fy - cy;

  let minD2 = 4.0;
  for (let oy = -1; oy <= 1; oy++) {
    const ny = (((cy + oy) % period) + period) % period;
    for (let ox = -1; ox <= 1; ox++) {
      const nx = (((cx + ox) % period) + period) % period;
      const rx = ox + 0.15 + hash2d(nx, ny, seed) * 0.7 - lx;
      const ry = oy + 0.15 + hash2d(nx + 17, ny + 29, seed + 53) * 0.7 - ly;
      const d2 = rx * rx + ry * ry;
      if (d2 < minD2) minD2 = d2;
    }
  }
  return Math.sqrt(minD2);
}

function smoothstep01(edge0: number, edge1: number, x: number): number {
  const t = Math.max(0, Math.min(1, (x - edge0) / (edge1 - edge0)));
  return t * t * (3 - 2 * t);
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

        case "ladder_rung": {
          // Industrial tactical steel ladder: side vertical rails, rounded horizontal rungs & hi-vis grip paint
          const isRail = u < 0.14 || u > 0.86;
          const railInnerEdge = (u >= 0.11 && u < 0.14) || (u > 0.86 && u <= 0.89);
          const rungFreq = 4.0;
          const rungPhase = (v * rungFreq) % 1;
          const rungDist = Math.abs(rungPhase - 0.5);
          const isRung = !isRail && rungDist < 0.18;
          const brush = tileableValueNoise(u * 8, v * 2, 32, seed + 307);

          if (isRail) {
            // Vertical steel side rail with mounting rivets
            const railProfile = u < 0.14 ? Math.sin((u / 0.14) * Math.PI) : Math.sin(((1 - u) / 0.14) * Math.PI);
            const rivet =
              Math.abs(rungPhase - 0.5) < 0.055 &&
              (Math.abs(u - 0.07) < 0.028 || Math.abs(u - 0.93) < 0.028);
            r = lerp(baseRgb[0], secRgb[0], brush * 0.45 + railProfile * 0.35);
            g = lerp(baseRgb[1], secRgb[1], brush * 0.45 + railProfile * 0.35);
            b = lerp(baseRgb[2], secRgb[2], brush * 0.45 + railProfile * 0.35);
            height = 0.58 + railProfile * 0.3 + (rivet ? 0.14 : 0);
            ao = railInnerEdge ? 0.72 : 0.95;
            metal = Math.min(1.0, spec.metalnessBase + 0.08);
            rough = Math.max(0.18, spec.roughnessBase + (brush - 0.5) * 0.16);
            if (rivet) {
              r = Math.min(255, r * 1.25);
              g = Math.min(255, g * 1.25);
              b = Math.min(255, b * 1.25);
            }
          } else if (isRung) {
            // Cylindrical steel rung with knurled high-visibility traction paint stripe in center
            const cyl = Math.cos((rungDist / 0.18) * Math.PI * 0.5);
            const knurl =
              Math.sin(u * 48 * Math.PI) * Math.sin(rungPhase * 24 * Math.PI) > 0.15 ? 0.08 : -0.04;
            const isGripBand = u > 0.22 && u < 0.78 && rungDist < 0.115;
            if (isGripBand) {
              const scuff = macro > 0.68 ? (macro - 0.68) * 1.8 : 0;
              r = lerp(accRgb[0], secRgb[0], scuff * 0.45) * (0.85 + cyl * 0.25);
              g = lerp(accRgb[1], secRgb[1], scuff * 0.45) * (0.85 + cyl * 0.25);
              b = lerp(accRgb[2], secRgb[2], scuff * 0.45) * (0.85 + cyl * 0.25);
              height = 0.68 + cyl * 0.28 + knurl;
              ao = 0.88 + cyl * 0.12;
              rough = 0.42 + scuff * 0.18;
              metal = 0.22 + scuff * 0.55;
            } else {
              r = lerp(baseRgb[0], secRgb[0], brush * 0.5 + cyl * 0.35);
              g = lerp(baseRgb[1], secRgb[1], brush * 0.5 + cyl * 0.35);
              b = lerp(baseRgb[2], secRgb[2], brush * 0.5 + cyl * 0.35);
              height = 0.62 + cyl * 0.26 + knurl * 0.5;
              ao = 0.8 + cyl * 0.2;
              metal = spec.metalnessBase;
              rough = Math.max(0.2, spec.roughnessBase - cyl * 0.08);
            }
          } else {
            // Deep recessed backplate/backing wall cavity between rungs for clear silhouette contrast
            r = baseRgb[0] * 0.28;
            g = baseRgb[1] * 0.28;
            b = baseRgb[2] * 0.28;
            height = 0.06 + micro * 0.04;
            ao = 0.32;
            rough = 0.88;
            metal = 0.25;
          }
          break;
        }

        case "abbey_sandstone": {
          // Mediterranean chiseled ashlar limestone / sandstone blocks (ut4_abbey / ut4_algiers)
          const rows = 5;
          const row = Math.floor(v * rows);
          const rowV = (v * rows) % 1;
          // Alternating block widths per course for authentic historic stonework
          const cols = row % 2 === 0 ? 3 : 2;
          const offset = (hash2d(0, row, seed + 17) * 0.5 + (row % 2) * 0.33) % 1;
          const uScaled = ((u + offset) % 1) * cols;
          const col = Math.floor(uScaled);
          const colU = uScaled - col;

          const jointV = 0.055;
          const jointU = 0.032 * (cols / 3);
          const edgeV = Math.min(rowV, 1 - rowV);
          const edgeU = Math.min(colU, 1 - colU);

          // Slightly organic wavy mortar boundary so stone blocks feel hand-dressed
          const warp = (grain - 0.5) * 0.018;
          const isMortar = edgeV + warp < jointV || edgeU + warp < jointU;

          if (isMortar) {
            r = lerp(secRgb[0], accRgb[0], 0.45) * (0.76 + grain * 0.24);
            g = lerp(secRgb[1], accRgb[1], 0.45) * (0.76 + grain * 0.24);
            b = lerp(secRgb[2], accRgb[2], 0.45) * (0.76 + grain * 0.24);
            height = 0.14 + micro * 0.1;
            ao = 0.46;
            rough = 0.95;
            metal = 0.0;
          } else {
            const blockRand = hash2d(col, row, seed + 73);
            const blockRand2 = hash2d(col + 13, row + 7, seed + 131);
            // Hand-chiseled beveled rim around each block
            const bevelV = Math.min(1.0, (edgeV - jointV) / 0.085);
            const bevelU = Math.min(1.0, (edgeU - jointU) / 0.055);
            const bevel = Math.max(0.0, Math.min(bevelV, bevelU));
            // Directional chisel dressing lines & fine limestone pores
            const chisel = tileableValueNoise(u * 2, v * 14, 16, seed + row * 23);
            const pit = micro < 0.14 ? (0.14 - micro) * 2.2 : 0.0;

            const warmShift = 0.86 + blockRand * 0.26;
            const c0 = lerp(baseRgb[0], secRgb[0], blockRand2 * 0.45);
            const c1 = lerp(baseRgb[1], secRgb[1], blockRand2 * 0.45);
            const c2 = lerp(baseRgb[2], secRgb[2], blockRand2 * 0.45);
            const faceTone = warmShift * (0.9 + grain * 0.16 + chisel * 0.06 - pit * 0.22);

            r = lerp(accRgb[0] * 0.95, c0 * faceTone, 0.35 + bevel * 0.65);
            g = lerp(accRgb[1] * 0.95, c1 * faceTone, 0.35 + bevel * 0.65);
            b = lerp(accRgb[2] * 0.95, c2 * faceTone, 0.35 + bevel * 0.65);

            height = 0.36 + bevel * 0.46 + (chisel - 0.5) * 0.1 + (grain - 0.5) * 0.14 - pit * 0.25;
            ao = 0.72 + bevel * 0.26 - pit * 0.15;
            rough = spec.roughnessBase + (blockRand - 0.5) * spec.roughnessVariance + pit * 0.14;
            metal = 0.0;
          }
          break;
        }

        case "castle_ashlar": {
          // Dressed sunlit golden-cream Mediterranean castle ashlar limestone blocks with
          // drafted chiseled bevels, deep recessed lime mortar, mineral grain & fossil pitting
          const rows = 5;
          const row = Math.floor(v * rows) % rows;
          const rowV = (v * rows) % 1;
          const cols = row % 2 === 0 ? 3 : 2;
          const offset = (hash2d(0, row, seed + 19) * 0.45 + (row % 2) * 0.37) % 1;
          const uScaled = ((u + offset) % 1) * cols;
          const col = Math.floor(uScaled) % cols;
          const colU = uScaled - Math.floor(uScaled);

          const jointV = 0.048;
          const jointU = 0.028 * (cols / 3);
          const edgeV = Math.min(rowV, 1 - rowV);
          const edgeU = Math.min(colU, 1 - colU);

          // Hand-dressed undulating joint boundary
          const warp = (grain - 0.5) * 0.015 + (micro - 0.5) * 0.005;
          const dV = edgeV + warp;
          const dU = edgeU + warp * 0.85;
          const isMortar = dV < jointV || dU < jointU;

          if (isMortar) {
            // Deep recessed sandy lime mortar joint
            const mortarDepth = Math.min(dV / jointV, dU / jointU);
            r = lerp(accRgb[0], secRgb[0], 0.35) * (0.68 + grain * 0.26);
            g = lerp(accRgb[1], secRgb[1], 0.35) * (0.68 + grain * 0.26);
            b = lerp(accRgb[2], secRgb[2], 0.35) * (0.68 + grain * 0.26);
            height = 0.07 + Math.max(0, mortarDepth) * 0.07 + micro * 0.05;
            ao = 0.34 + Math.max(0, mortarDepth) * 0.14;
            rough = 0.96;
            metal = 0.0;
          } else {
            const blockRand = hash2d(col, row, seed + 71);
            const blockRand2 = hash2d(col + 19, row + 11, seed + 137);
            const bevelV = smoothstep01(jointV, jointV + 0.075, dV);
            const bevelU = smoothstep01(jointU, jointU + 0.05, dU);
            const bevel = Math.min(bevelV, bevelU);
            // Subtle mason's drafted chisel margin around block perimeter
            const marginV = Math.abs(dV - (jointV + 0.095)) < 0.018;
            const marginU = Math.abs(dU - (jointU + 0.062)) < 0.013;
            const drafted = (marginV || marginU) && bevel > 0.72 ? 1.0 : 0.0;

            // Fine horizontal mason claw-chisel lines & natural sedimentary stratification
            const chisel = tileableAnisoNoise(u, v, 12, 48, seed + row * 29);
            const strata = tileableAnisoFbm(u, v, 4, 16, 2, seed + 313);
            // Natural Mediterranean limestone fossil pores & micro-pitting
            const pitNoise = tileableValueNoise(u, v, 48, seed + 419);
            const pit = pitNoise < 0.14 && micro < 0.45 ? (0.14 - pitNoise) * 4.5 : 0.0;
            // Subtle sun-bleached top edge & warm drip weathering near bottom of each course
            const weatherGrad = 0.94 + rowV * 0.11;

            const warmMix = blockRand2 * 0.48 + strata * 0.22;
            const bR = lerp(baseRgb[0], secRgb[0], warmMix);
            const bG = lerp(baseRgb[1], secRgb[1], warmMix);
            const bB = lerp(baseRgb[2], secRgb[2], warmMix);
            const blockLum = (0.88 + blockRand * 0.22) * weatherGrad;
            const surfaceShade =
              blockLum * (0.91 + grain * 0.14 + (chisel - 0.5) * 0.07 - pit * 0.24 - drafted * 0.04);

            // Chamfered edge picks up slightly brighter sunlit lime dust
            r = lerp(accRgb[0] * 0.92, bR * surfaceShade, 0.28 + bevel * 0.72);
            g = lerp(accRgb[1] * 0.92, bG * surfaceShade, 0.28 + bevel * 0.72);
            b = lerp(accRgb[2] * 0.92, bB * surfaceShade, 0.28 + bevel * 0.72);

            height =
              0.28 +
              bevel * 0.56 -
              drafted * 0.055 +
              (chisel - 0.5) * 0.06 +
              (strata - 0.5) * 0.08 +
              (grain - 0.5) * 0.09 -
              pit * 0.26;
            ao = Math.max(0.42, 0.62 + bevel * 0.36 - pit * 0.22 - drafted * 0.06);
            rough =
              spec.roughnessBase +
              (blockRand - 0.5) * spec.roughnessVariance +
              (1 - bevel) * 0.08 +
              pit * 0.14;
            metal = 0.0;
          }
          break;
        }

        case "castle_cobble": {
          // Authentic curved/coursed castle courtyard cobblestones with foot-worn polished
          // granite crowns, deep damp shadowed mortar joints & warm grey/ochre variation
          const rows = 8;
          const cols = 8;
          const vArch = v * rows + 0.32 * Math.sin(u * Math.PI * 4);
          const rowIdx = Math.floor(vArch);
          const row = ((rowIdx % rows) + rows) % rows;
          const rowV = vArch - rowIdx;

          const uShift = u * cols + (row % 2) * 0.5 + hash2d(0, row, seed + 13) * 0.24;
          const colIdx = Math.floor(uShift);
          const col = ((colIdx % cols) + cols) % cols;
          const colU = uShift - colIdx;

          // Organic hand-knapped cobblestone squircle distance field
          const nx = (colU - 0.5) * 2.0 + (grain - 0.5) * 0.2;
          const ny = (rowV - 0.5) * 2.0 + (macro - 0.5) * 0.2;
          const dist = Math.pow(Math.abs(nx), 2.6) + Math.pow(Math.abs(ny), 2.6);
          const dome = smoothstep01(0.96, 0.18, dist);

          if (dome < 0.06) {
            // Deep damp dark earthy mortar joints between cobbles
            r = accRgb[0] * 0.36 * (0.8 + micro * 0.35);
            g = accRgb[1] * 0.35 * (0.8 + micro * 0.35);
            b = accRgb[2] * 0.34 * (0.8 + micro * 0.35);
            height = 0.05 + micro * 0.05;
            ao = 0.28 + dome * 1.4;
            rough = 0.84;
            metal = 0.0;
          } else {
            const stoneRand = hash2d(col, row, seed + 43);
            const stoneRand2 = hash2d(col + 17, row + 7, seed + 97);
            const crown = smoothstep01(0.45, 0.96, dome);
            // Granite mineral speckles & chipped stone relief
            const granite = micro * 0.55 + grain * 0.45;

            let sR = lerp(baseRgb[0], secRgb[0], stoneRand);
            let sG = lerp(baseRgb[1], secRgb[1], stoneRand);
            let sB = lerp(baseRgb[2], secRgb[2], stoneRand);
            if (stoneRand2 > 0.62) {
              const ochreMix = (stoneRand2 - 0.62) * 1.65;
              sR = lerp(sR, accRgb[0], ochreMix);
              sG = lerp(sG, accRgb[1], ochreMix);
              sB = lerp(sB, accRgb[2], ochreMix);
            }

            // Polished crowns pick up bright sunlit sheen; lower rims stay darker & damp
            const rimShade = 0.66 + dome * 0.38;
            const speckle = 0.86 + granite * 0.26;
            r = sR * rimShade * speckle;
            g = sG * rimShade * speckle;
            b = sB * rimShade * speckle;

            height = 0.16 + dome * 0.72 + (granite - 0.5) * 0.12;
            ao = 0.42 + dome * 0.56;
            // Worn smooth polished cobble tops have noticeably lower roughness!
            const crownRough = Math.max(0.24, spec.roughnessBase - 0.24);
            const edgeRough = Math.min(0.92, spec.roughnessBase + 0.16);
            rough = lerp(edgeRough, crownRough, crown) + (stoneRand - 0.5) * spec.roughnessVariance;
            metal = spec.metalnessBase;
          }
          break;
        }

        case "castle_marble": {
          // Royal Great Hall checkered travertine & dark slate marble floor with
          // domain-warped FBM mineral veins, fine beveled grout & gleaming polish
          const grid = 4;
          const tx = Math.floor(u * grid) % grid;
          const ty = Math.floor(v * grid) % grid;
          const tu = (u * grid) % 1;
          const tv = (v * grid) % 1;
          const isDark = (tx + ty) % 2 === 1;
          const edge = Math.min(tu, 1 - tu, tv, 1 - tv);

          // Unique seamless mineral vein offset per marble slab
          const offU = hash2d(tx, ty, seed + 11);
          const offV = hash2d(tx + 9, ty + 5, seed + 29);
          const su = u + offU;
          const sv = v + offV;
          const w1 = tileableFbm(su, sv, 4, 3, seed + 59);
          const w2 = tileableFbm(su + w1 * 0.16, sv + w1 * 0.16, 4, 3, seed + 109);

          const v1Wave = Math.abs(Math.sin((su * 3.0 + sv * 2.0 + w2 * 3.8) * Math.PI));
          const vein1 = Math.pow(Math.max(0, 1.0 - v1Wave), 7.5);
          const v2Wave = Math.abs(Math.sin((su * 2.0 - sv * 4.0 + w1 * 4.4) * Math.PI));
          const vein2 = Math.pow(Math.max(0, 1.0 - v2Wave), 11.0);
          const totalVein = Math.min(1.0, vein1 * 0.78 + vein2 * 0.52);

          if (edge < 0.018) {
            // Fine recessed dark architectural grout joint
            r = lerp(secRgb[0], accRgb[0], 0.25) * 0.48;
            g = lerp(secRgb[1], accRgb[1], 0.25) * 0.48;
            b = lerp(secRgb[2], accRgb[2], 0.25) * 0.48;
            height = 0.14;
            ao = 0.48;
            rough = 0.82;
            metal = 0.0;
          } else {
            const bevel = smoothstep01(0.018, 0.044, edge);
            const isBrassInlay = edge > 0.068 && edge < 0.08;
            const slabTone = 0.94 + hash2d(tx + 3, ty + 13, seed + 173) * 0.12;

            if (isBrassInlay) {
              // Subtle royal inlaid gold/travertine hairline border frame
              r = accRgb[0] * (0.92 + grain * 0.14);
              g = accRgb[1] * (0.92 + grain * 0.14);
              b = accRgb[2] * (0.92 + grain * 0.14);
              height = 0.74;
              ao = 0.88;
              rough = 0.24;
              metal = 0.65;
            } else if (!isDark) {
              // Sunlit cream travertine marble with warm taupe & gold veins
              const cloud = 0.91 + w2 * 0.15;
              const vR = lerp(secRgb[0] * 1.15, accRgb[0], 0.58);
              const vG = lerp(secRgb[1] * 1.15, accRgb[1], 0.58);
              const vB = lerp(secRgb[2] * 1.15, accRgb[2], 0.58);
              r = lerp(baseRgb[0] * cloud * slabTone, vR, totalVein * 0.72);
              g = lerp(baseRgb[1] * cloud * slabTone, vG, totalVein * 0.72);
              b = lerp(baseRgb[2] * cloud * slabTone, vB, totalVein * 0.72);
              height = 0.34 + bevel * 0.48 + (w2 - 0.5) * 0.04 - vein1 * 0.035;
              ao = 0.76 + bevel * 0.22;
              rough = spec.roughnessBase + totalVein * 0.1 + (grain - 0.5) * spec.roughnessVariance;
              metal = spec.metalnessBase;
            } else {
              // Dark Nero/slate marble veined with pale travertine & gold filaments
              const cloud = 0.84 + w2 * 0.28;
              const vR = lerp(baseRgb[0], accRgb[0], 0.55);
              const vG = lerp(baseRgb[1], accRgb[1], 0.55);
              const vB = lerp(baseRgb[2], accRgb[2], 0.55);
              r = lerp(secRgb[0] * cloud * slabTone, vR, totalVein * 0.76);
              g = lerp(secRgb[1] * cloud * slabTone, vG, totalVein * 0.76);
              b = lerp(secRgb[2] * cloud * slabTone, vB, totalVein * 0.76);
              height = 0.34 + bevel * 0.48 + (w2 - 0.5) * 0.04 - vein1 * 0.035;
              ao = 0.76 + bevel * 0.22;
              rough =
                Math.max(0.08, spec.roughnessBase - 0.02) +
                totalVein * 0.09 +
                (grain - 0.5) * spec.roughnessVariance;
              metal = spec.metalnessBase;
            }
          }
          break;
        }

        case "castle_oak": {
          // Heavy medieval aged oak beams & fortified doors with anisotropic oak grain,
          // deep V-groove plank seams & forged hammered iron strap + stud rivets
          const planks = 4;
          const plankIdx = Math.floor(u * planks) % planks;
          const plankU = (u * planks) % 1;
          const edgeU = Math.min(plankU, 1 - plankU);
          const pRand = hash2d(plankIdx, 0, seed + 17);

          // Forged wrought-iron strap band seamlessly wrapping v near 0/1
          const strapDist = Math.min(v, 1 - v);
          const isIronStrap = strapDist < 0.068;
          const strapShadow = !isIronStrap && strapDist < 0.085;

          // Domed hammered iron stud rivets centered on each plank (on strap & mid-door rail)
          const rDx = (plankU - 0.5) / planks;
          const rDyStrap = strapDist;
          const rDyMid = Math.abs(v - 0.5);
          const rivetDist = Math.min(Math.hypot(rDx, rDyStrap), Math.hypot(rDx, rDyMid));
          const isRivet = rivetDist < 0.024;

          if (isRivet) {
            const dome = Math.sqrt(Math.max(0, 1.0 - (rivetDist / 0.024) * (rivetDist / 0.024)));
            const hammer = 0.88 + grain * 0.22;
            r = accRgb[0] * (0.75 + dome * 0.55) * hammer;
            g = accRgb[1] * (0.75 + dome * 0.55) * hammer;
            b = accRgb[2] * (0.75 + dome * 0.55) * hammer;
            height = 0.8 + dome * 0.2;
            ao = 0.62 + dome * 0.38;
            rough = 0.3 + (1 - dome) * 0.14;
            metal = 0.9;
          } else if (isIronStrap) {
            const strapBevel = smoothstep01(0.068, 0.052, strapDist);
            const hammer = tileableVoronoi(u, v, 16, seed + 89);
            const hTone = 0.82 + hammer * 0.28 + grain * 0.12;
            r = accRgb[0] * hTone * (0.85 + strapBevel * 0.2);
            g = accRgb[1] * hTone * (0.85 + strapBevel * 0.2);
            b = accRgb[2] * hTone * (0.85 + strapBevel * 0.2);
            height = 0.66 + strapBevel * 0.18 - hammer * 0.06;
            ao = 0.64 + strapBevel * 0.3;
            rough = 0.34 + grain * 0.14;
            metal = 0.86;
          } else if (edgeU < 0.03) {
            // Deep recessed V-groove plank seam
            const groove = edgeU / 0.03;
            r = secRgb[0] * (0.28 + groove * 0.22);
            g = secRgb[1] * (0.28 + groove * 0.22);
            b = secRgb[2] * (0.28 + groove * 0.22);
            height = 0.08 + groove * 0.16;
            ao = 0.3 + groove * 0.22;
            rough = 0.94;
            metal = 0.0;
          } else {
            // Rich anisotropic aged oak wood grain fibers & growth rings
            const fiber = tileableAnisoFbm(u + pRand * 0.35, v, 32, 4, 3, seed + plankIdx * 23);
            const fineFiber = tileableAnisoNoise(u, v, 128, 16, seed + 241);
            const ring = 0.5 + 0.5 * Math.sin((plankU * 4.5 + fiber * 3.1) * Math.PI * 2);
            const plankBevel = smoothstep01(0.03, 0.085, edgeU);

            const woodBlend = ring * 0.45 + fiber * 0.4 + fineFiber * 0.15;
            const plankTint = 0.84 + pRand * 0.28;
            const aoStrap = strapShadow ? 0.68 : 1.0;

            r = lerp(secRgb[0], baseRgb[0], woodBlend) * plankTint * (0.85 + plankBevel * 0.15) * aoStrap;
            g = lerp(secRgb[1], baseRgb[1], woodBlend) * plankTint * (0.85 + plankBevel * 0.15) * aoStrap;
            b = lerp(secRgb[2], baseRgb[2], woodBlend) * plankTint * (0.85 + plankBevel * 0.15) * aoStrap;

            height =
              0.3 +
              plankBevel * 0.32 +
              (fiber - 0.5) * 0.14 +
              (fineFiber - 0.5) * 0.08 +
              (ring - 0.5) * 0.06;
            ao = (0.58 + plankBevel * 0.38) * (strapShadow ? 0.72 : 1.0);
            rough =
              spec.roughnessBase +
              (0.5 - ring) * spec.roughnessVariance +
              (1 - fineFiber) * 0.08;
            metal = spec.metalnessBase;
          }
          break;
        }

        case "castle_terracotta": {
          // Scalloped curved Mediterranean barrel terracotta roof tiles with deep shadowed
          // overlapping courses & sunlit kiln-fired ochre-red variation
          const cols = 6;
          const rows = 5;
          const col = Math.floor(u * cols) % cols;
          const colU = (u * cols) % 1;

          // Half-cylinder Roman barrel tile arch (0 in gutter valleys, 1 at sunlit crest)
          const arch = Math.sin(colU * Math.PI);
          // Scalloped course overlap: periodic in u (arch(0)=arch(1)=0) and integer periodic in v
          const vCourse = v * rows + 0.14 * arch;
          const rowIdx = Math.floor(vCourse);
          const row = ((rowIdx % rows) + rows) % rows;
          const rowV = vCourse - rowIdx;

          const tileRand = hash2d(col, row, seed + 53);
          const tileRand2 = hash2d(col + 13, row + 19, seed + 127);

          // Bottom lip rises steeply at rowV=0..0.07, slopes gently back toward rowV=1,
          // and receives deep cast overhang shadow near rowV=0.84..1.0
          const lipEdge = smoothstep01(0.0, 0.075, rowV);
          const overhangShadow = 1.0 - smoothstep01(0.8, 1.0, rowV) * 0.58;
          const valleyShadow = 0.52 + arch * 0.48;
          const clayGrain = grain * 0.65 + micro * 0.35;

          // Kiln-fired terracotta palette variation per tile
          let tR = lerp(baseRgb[0], secRgb[0], tileRand * 0.72);
          let tG = lerp(baseRgb[1], secRgb[1], tileRand * 0.72);
          let tB = lerp(baseRgb[2], secRgb[2], tileRand * 0.72);
          if (tileRand2 > 0.66) {
            const ochre = (tileRand2 - 0.66) * 1.6;
            tR = lerp(tR, accRgb[0], ochre);
            tG = lerp(tG, accRgb[1], ochre);
            tB = lerp(tB, accRgb[2], ochre);
          }

          const shade = overhangShadow * (0.64 + arch * 0.42) * (0.88 + clayGrain * 0.22);
          r = tR * shade;
          g = tG * shade;
          b = tB * shade;

          const courseProfile = rowV < 0.075 ? 0.16 + lipEdge * 0.36 : 0.52 - (rowV - 0.075) * 0.3;
          height = courseProfile * 0.52 + arch * 0.44 + (clayGrain - 0.5) * 0.06;
          ao = Math.max(0.24, valleyShadow * overhangShadow * (0.76 + lipEdge * 0.24));
          rough =
            spec.roughnessBase +
            (tileRand - 0.5) * spec.roughnessVariance +
            (1 - arch) * 0.09;
          metal = 0.0;
          break;
        }

        case "castle_banner": {
          // Woven royal crimson tapestry fabric with ornate golden fleur-de-lis & geometric
          // heraldic border embroidery plus cloth weave micro-relief
          const warp = Math.sin(u * 128 * Math.PI);
          const weft = Math.sin(v * 128 * Math.PI);
          const weave = 0.5 + 0.24 * (warp * weft) + 0.12 * (warp + weft) * 0.5;
          // Gentle vertical tapestry drapery folds (strictly seamless)
          const fold = 0.5 + 0.5 * Math.sin(u * Math.PI * 6 + macro * 0.6);

          const edgeU = Math.min(u, 1 - u);
          const outerGoldStripe = edgeU > 0.036 && edgeU < 0.066;
          const innerGoldStripe = edgeU > 0.122 && edgeU < 0.138;
          // Geometric diamond lattice filigree along border band
          const inBorderBand = edgeU >= 0.066 && edgeU <= 0.122;
          const bdU = (edgeU - 0.094) / 0.028;
          const bdV = ((v * 12) % 1 - 0.5) * 2.0;
          const borderDiamond =
            inBorderBand && Math.abs(bdU) + Math.abs(bdV) < 0.76 && Math.abs(bdU) + Math.abs(bdV) > 0.34;

          // Centered royal heraldic medallion + stylized fleur-de-lis motif (2 repeats per tile)
          const cx = u - 0.5;
          const cy = ((v * 2) % 1) - 0.5;
          const medDist = Math.abs(cx) * 3.4 + Math.abs(cy) * 2.4;
          const medFrame = medDist > 0.72 && medDist < 0.82;
          const medOuter = medDist > 0.86 && medDist < 0.91;

          // Stylized 3-petal royal fleur-de-lis inside medallion
          const ax = Math.abs(cx);
          const centerPetal =
            cy > -0.13 && cy < 0.19 && ax < 0.038 * Math.max(0, 1.0 - Math.abs(cy - 0.02) * 5.2);
          const sideOuter = Math.hypot((ax - 0.068) * 1.45, (cy - 0.01) * 1.15);
          const sideInner = Math.hypot((ax - 0.092) * 1.45, (cy + 0.045) * 1.15);
          const sidePetal = sideOuter < 0.072 && sideInner > 0.052 && cy > -0.09 && cy < 0.14;
          const fleurBar = Math.abs(cy + 0.062) < 0.017 && ax < 0.088;
          const fleurBase = cy < -0.075 && cy > -0.16 && ax < 0.048 * (1.0 - (-0.075 - cy) * 6.5);

          const isGoldEmbroidery =
            outerGoldStripe ||
            innerGoldStripe ||
            borderDiamond ||
            medFrame ||
            medOuter ||
            centerPetal ||
            sidePetal ||
            fleurBar ||
            fleurBase;

          const foldShade = 0.74 + fold * 0.3;
          if (isGoldEmbroidery) {
            const stitch = 0.88 + weave * 0.24;
            r = accRgb[0] * foldShade * stitch;
            g = accRgb[1] * foldShade * stitch;
            b = accRgb[2] * foldShade * stitch;
            height = 0.56 + fold * 0.2 + weave * 0.12;
            ao = 0.8 + fold * 0.2;
            rough = 0.32 + (1 - weave) * 0.12;
            metal = 0.74;
          } else {
            // Subtle woven damask tone inside the medallion diamond
            const inMedallion = medDist < 0.72;
            const damask = inMedallion ? 0.88 : 1.0;
            const cR = lerp(baseRgb[0], secRgb[0], (1 - fold) * 0.55 + macro * 0.2);
            const cG = lerp(baseRgb[1], secRgb[1], (1 - fold) * 0.55 + macro * 0.2);
            const cB = lerp(baseRgb[2], secRgb[2], (1 - fold) * 0.55 + macro * 0.2);
            r = cR * foldShade * damask * (0.9 + weave * 0.18);
            g = cG * foldShade * damask * (0.9 + weave * 0.18);
            b = cB * foldShade * damask * (0.9 + weave * 0.18);
            height = 0.36 + fold * 0.24 + (weave - 0.5) * 0.1;
            ao = 0.7 + fold * 0.28;
            rough = spec.roughnessBase + (0.5 - weave) * spec.roughnessVariance;
            metal = 0.0;
          }
          break;
        }

        case "castle_stained_glass": {
          // Luminous gothic lancet stained glass: cobalt, amber gold & ruby jewel panes
          // framed by dark antiqued lead cames and a cathedral rose medallion
          const outerFrame = u < 0.045 || u > 0.955 || v < 0.035 || v > 0.965;
          const midMullion = Math.abs(u - 0.5) < 0.017 && v < 0.54;
          const transomBar = Math.abs(v - 0.535) < 0.018;

          // Gothic pointed lancet arch over upper half
          const archL = Math.hypot(u - 0.95, (v - 0.54) * 0.9);
          const archR = Math.hypot(u - 0.05, (v - 0.54) * 0.9);
          const archDist = Math.max(archL, archR);
          const archLead = v >= 0.535 && Math.abs(archDist - 0.62) < 0.022;
          const outsideArch = v >= 0.535 && archDist > 0.62;

          // Cathedral rose medallion at (0.5, 0.72)
          const rdx = u - 0.5;
          const rdy = v - 0.72;
          const roseR = Math.hypot(rdx, rdy);
          const roseAngle = Math.atan2(rdy, rdx);
          const roseOuterLead = Math.abs(roseR - 0.165) < 0.015;
          const roseInnerLead = Math.abs(roseR - 0.072) < 0.012;
          const roseSpokeLead =
            roseR < 0.165 && roseR > 0.072 && Math.abs(Math.sin(roseAngle * 4.0)) < 0.075;

          // Diamond leaded quarry panes in lower gothic lancets
          const qA = Math.abs(((u * 8 + v * 8) % 1) - 0.5);
          const qB = Math.abs(((u * 8 - v * 8 + 16) % 1) - 0.5);
          const quarryLead = !outsideArch && roseR > 0.165 && (qA < 0.044 || qB < 0.044);

          const isLeadCame =
            outerFrame ||
            midMullion ||
            transomBar ||
            archLead ||
            roseOuterLead ||
            roseInnerLead ||
            roseSpokeLead ||
            quarryLead;

          if (isLeadCame) {
            // Dark antiqued structural lead cames
            const leadTone = 0.8 + grain * 0.35;
            r = 22 * leadTone;
            g = 24 * leadTone;
            b = 28 * leadTone;
            height = 0.86 + grain * 0.08;
            ao = 0.48;
            rough = 0.44;
            metal = 0.78;
          } else {
            // Mouth-blown antique cathedral glass panes (cobalt, ruby, amber gold)
            const glassSwirl = 0.82 + macro * 0.28 + grain * 0.12;
            const bubble = micro > 0.9 ? 1.12 : 1.0;

            let pR = baseRgb[0];
            let pG = baseRgb[1];
            let pB = baseRgb[2];

            if (outsideArch) {
              // Deep sapphire spandrel panes outside the pointed arch
              pR = baseRgb[0] * 0.65;
              pG = baseRgb[1] * 0.68;
              pB = baseRgb[2] * 0.82;
            } else if (roseR < 0.072) {
              // Blazing amber-gold rose sunburst center
              pR = accRgb[0] * 1.1;
              pG = accRgb[1] * 1.08;
              pB = accRgb[2] * 0.95;
            } else if (roseR < 0.165) {
              // Alternating royal ruby & cobalt rose petals
              const petal = Math.floor(((roseAngle + Math.PI) / (Math.PI * 2)) * 8) % 2;
              if (petal === 0) {
                pR = secRgb[0];
                pG = secRgb[1];
                pB = secRgb[2];
              } else {
                pR = baseRgb[0];
                pG = baseRgb[1];
                pB = baseRgb[2];
              }
            } else {
              // Leaded diamond quarries alternating cobalt, ruby & amber-gold medallions
              const qi = Math.floor(u * 8 + v * 8);
              const qj = Math.floor(u * 8 - v * 8 + 16);
              const paneKind = Math.abs(qi + qj * 3) % 5;
              const isBorderCol = u < 0.14 || u > 0.86 || Math.abs(u - 0.5) < 0.095;
              if (isBorderCol) {
                // Radiant amber-gold lancet border panes
                pR = accRgb[0];
                pG = accRgb[1];
                pB = accRgb[2];
              } else if (paneKind === 0 || paneKind === 3) {
                // Deep royal sapphire cobalt
                pR = baseRgb[0];
                pG = baseRgb[1];
                pB = baseRgb[2];
              } else if (paneKind === 1 || paneKind === 4) {
                // Luminous ruby crimson
                pR = secRgb[0];
                pG = secRgb[1];
                pB = secRgb[2];
              } else {
                // Warm cathedral amber gold highlight pane
                pR = accRgb[0];
                pG = accRgb[1];
                pB = accRgb[2];
              }
            }

            r = pR * glassSwirl * bubble;
            g = pG * glassSwirl * bubble;
            b = pB * glassSwirl * bubble;
            height = 0.34 + macro * 0.16 + grain * 0.06;
            ao = 0.96;
            rough = Math.max(0.06, spec.roughnessBase + (grain - 0.5) * spec.roughnessVariance);
            metal = spec.metalnessBase;
          }
          break;
        }

        case "castle_water": {
          // Crystal courtyard fountain water: deep turquoise-teal sheen, sunlit caustic web &
          // smooth multi-directional capillary ripple heightfield (animated live in TSL!)
          const wA = Math.sin((u * 4 + v * 3) * Math.PI * 2 + macro * 3.1);
          const wB = Math.sin((u * 3 - v * 5) * Math.PI * 2 + grain * 2.7);
          const wC = Math.cos((u * 6 + v * 2) * Math.PI * 2 - macro * 2.3);

          const c1 = Math.pow(Math.max(0, 1.0 - Math.abs(wA + wB) * 0.62), 4.2);
          const c2 = Math.pow(Math.max(0, 1.0 - Math.abs(wB - wC) * 0.66), 5.0);
          const caustic = Math.min(1.0, c1 * 0.72 + c2 * 0.48);

          const depthMix = 0.35 + macro * 0.45 + (wA * 0.5 + 0.5) * 0.2;
          const waterR = lerp(baseRgb[0], secRgb[0], depthMix);
          const waterG = lerp(baseRgb[1], secRgb[1], depthMix);
          const waterB = lerp(baseRgb[2], secRgb[2], depthMix);

          r = lerp(waterR, accRgb[0], caustic * 0.72);
          g = lerp(waterG, accRgb[1], caustic * 0.72);
          b = lerp(waterB, accRgb[2], caustic * 0.72);

          height = 0.5 + wA * 0.14 + wB * 0.12 + wC * 0.08 + (grain - 0.5) * 0.12;
          ao = 0.96;
          rough = Math.max(0.04, spec.roughnessBase + (grain - 0.5) * spec.roughnessVariance);
          metal = spec.metalnessBase;
          break;
        }

        case "castle_gold": {
          // Gleaming hammered royal gold (Secret Vault Easter Egg relic & chalice):
          // planishing hammer facets, chased filigree scrollwork & warm patina crevices
          const dimpleDist = tileableVoronoi(u, v, 8, seed + 61);
          const dimple = 1.0 - smoothstep01(0.0, 0.58, dimpleDist);

          // Ornate chased filigree bands & guilloché scroll waves
          const bandDist = Math.min(Math.abs(v - 0.16), Math.abs(v - 0.84));
          const rail = Math.abs(bandDist - 0.055) < 0.012;
          const scrollTarget = v < 0.5 ? 0.16 : 0.84;
          const scrollWave = Math.abs(v - scrollTarget - Math.sin(u * Math.PI * 16) * 0.032);
          const scroll = scrollWave < 0.011;

          // Center embossed diamond-medallion relief
          const mdU = Math.abs(((u * 4) % 1) - 0.5);
          const mdV = Math.abs(v - 0.5);
          const centerCrest = Math.abs(mdU * 1.6 + mdV * 1.6 - 0.24) < 0.022;
          const isChased = rail || scroll || centerCrest;

          // Fine recess halo immediately flanking chased relief for antiqued contrast
          const inCrevice =
            !isChased &&
            (Math.abs(bandDist - 0.055) < 0.022 ||
              scrollWave < 0.02 ||
              Math.abs(mdU * 1.6 + mdV * 1.6 - 0.24) < 0.038);

          const facetTone = 0.9 + dimple * 0.16 + grain * 0.06;
          if (isChased) {
            r = lerp(baseRgb[0], accRgb[0], 0.45) * (0.98 + micro * 0.06);
            g = lerp(baseRgb[1], accRgb[1], 0.45) * (0.98 + micro * 0.06);
            b = lerp(baseRgb[2], accRgb[2], 0.45) * (0.98 + micro * 0.06);
            height = 0.92 + micro * 0.05;
            ao = 0.98;
            rough = Math.max(0.1, spec.roughnessBase - 0.04);
            metal = Math.min(1.0, spec.metalnessBase + 0.03);
          } else if (inCrevice) {
            r = secRgb[0] * 0.72;
            g = secRgb[1] * 0.7;
            b = secRgb[2] * 0.66;
            height = 0.28;
            ao = 0.58;
            rough = Math.min(0.45, spec.roughnessBase + 0.16);
            metal = Math.max(0.7, spec.metalnessBase - 0.14);
          } else {
            r = lerp(secRgb[0], baseRgb[0], 0.55 + dimple * 0.45) * facetTone;
            g = lerp(secRgb[1], baseRgb[1], 0.55 + dimple * 0.45) * facetTone;
            b = lerp(secRgb[2], baseRgb[2], 0.55 + dimple * 0.45) * facetTone;
            height = 0.52 + (1.0 - dimple) * 0.26 + (grain - 0.5) * 0.05;
            ao = 0.86 + (1.0 - dimple) * 0.14;
            rough = spec.roughnessBase + dimple * 0.05 + (grain - 0.5) * spec.roughnessVariance;
            metal = spec.metalnessBase;
          }
          break;
        }

        case "castle_moss_stone": {
          // Subterranean vaulted crypt & well stonework: damp dark slate blocks with
          // lush emerald moss clinging organically to mortar crevices & wet stone ledges
          const rows = 6;
          const row = Math.floor(v * rows) % rows;
          const rowV = (v * rows) % 1;
          const cols = row % 2 === 0 ? 3 : 4;
          const offset = (hash2d(0, row, seed + 31) * 0.48 + (row % 2) * 0.29) % 1;
          const uScaled = ((u + offset) % 1) * cols;
          const col = Math.floor(uScaled) % cols;
          const colU = uScaled - Math.floor(uScaled);

          const jointV = 0.072;
          const jointU = 0.042 * (cols / 3);
          const edgeV = Math.min(rowV, 1 - rowV);
          const edgeU = Math.min(colU, 1 - colU);
          const warp = (grain - 0.5) * 0.03;

          const dV = edgeV + warp;
          const dU = edgeU + warp * 0.8;
          const isMortar = dV < jointV || dU < jointU;

          // Organic emerald moss clings densely to mortar seams & damp lower stone edges
          const minJointDist = Math.min(dV, dU * 1.3);
          const mortarProximity = 1.0 - smoothstep01(0.02, 0.26, minJointDist);
          const mossPatch = tileableFbm(u, v, 6, 3, seed + 257);
          const mossMask = smoothstep01(
            0.34,
            0.7,
            mortarProximity * 0.68 + mossPatch * 0.52 + (1.0 - micro) * 0.12 - 0.18,
          );

          // Base dark damp crypt slate stone
          const blockRand = hash2d(col, row, seed + 83);
          const bevelV = smoothstep01(jointV, jointV + 0.09, dV);
          const bevelU = smoothstep01(jointU, jointU + 0.065, dU);
          const bevel = isMortar ? 0.0 : Math.min(bevelV, bevelU);
          const wetStreak = tileableAnisoFbm(u, v, 16, 4, 2, seed + 389);
          const dampSheen = smoothstep01(0.42, 0.78, wetStreak);

          let stoneR = lerp(baseRgb[0], secRgb[0], blockRand * 0.65 + grain * 0.25);
          let stoneG = lerp(baseRgb[1], secRgb[1], blockRand * 0.65 + grain * 0.25);
          let stoneB = lerp(baseRgb[2], secRgb[2], blockRand * 0.65 + grain * 0.25);

          const stoneShade = isMortar
            ? 0.42 + grain * 0.16
            : (0.64 + bevel * 0.42) * (0.86 + grain * 0.22 - dampSheen * 0.16);
          stoneR *= stoneShade;
          stoneG *= stoneShade;
          stoneB *= stoneShade;

          const stoneH = isMortar
            ? 0.1 + micro * 0.06
            : 0.28 + bevel * 0.56 + (grain - 0.5) * 0.18;
          const stoneAo = isMortar ? 0.34 : 0.54 + bevel * 0.42;
          const stoneRough = isMortar
            ? 0.92
            : Math.max(
                0.34,
                spec.roughnessBase - dampSheen * 0.26 + (blockRand - 0.5) * spec.roughnessVariance,
              );

          // Velvety emerald moss tuft layer
          const mossTuft = 0.72 + grain * 0.36 + micro * 0.2;
          const mossR = accRgb[0] * mossTuft * (0.75 + mossPatch * 0.35);
          const mossG = accRgb[1] * mossTuft * (0.82 + mossPatch * 0.35);
          const mossB = accRgb[2] * mossTuft * (0.7 + mossPatch * 0.3);
          const mossH = Math.max(stoneH, 0.22) + 0.12 + micro * 0.18 + grain * 0.1;

          r = lerp(stoneR, mossR, mossMask);
          g = lerp(stoneG, mossG, mossMask);
          b = lerp(stoneB, mossB, mossMask);
          height = lerp(stoneH, mossH, mossMask);
          ao = lerp(stoneAo, Math.min(0.84, stoneAo + 0.12), mossMask * 0.65);
          rough = lerp(stoneRough, 0.92 + (1 - micro) * 0.05, mossMask);
          metal = 0.0;
          break;
        }

        case "rock_cliff": {
          const strata = tileableAnisoFbm(u, v, 4, 10, 4, seed + 13);
          const crag = tileableVoronoi(u + strata * 0.06, v + macro * 0.04, 5, seed + 41);
          const ridge = smoothstep01(0.18, 0.72, crag);
          const shade = 0.58 + ridge * 0.36 + (strata - 0.5) * 0.24;
          r = lerp(secRgb[0], baseRgb[0], ridge * 0.7 + grain * 0.3) * shade;
          g = lerp(secRgb[1], baseRgb[1], ridge * 0.7 + grain * 0.3) * shade;
          b = lerp(secRgb[2], baseRgb[2], ridge * 0.7 + grain * 0.3) * shade;
          height = 0.18 + ridge * 0.58 + strata * 0.22;
          ao = 0.42 + ridge * 0.52;
          rough = spec.roughnessBase + (1 - ridge) * spec.roughnessVariance;
          metal = 0.0;
          break;
        }

        case "stucco_plaster": {
          const trowel = tileableFbm(u, v, 6, 4, seed + 19);
          const finePore = tileableFbm(u, v, 24, 3, seed + 73);
          const shade = 0.88 + (trowel - 0.5) * 0.18 + (finePore - 0.5) * 0.08;
          r = lerp(baseRgb[0], secRgb[0], trowel * 0.45) * shade;
          g = lerp(baseRgb[1], secRgb[1], trowel * 0.45) * shade;
          b = lerp(baseRgb[2], secRgb[2], trowel * 0.45) * shade;
          height = 0.46 + (trowel - 0.5) * 0.24 + (finePore - 0.5) * 0.16;
          ao = 0.84 + finePore * 0.14;
          rough = spec.roughnessBase + (trowel - 0.5) * spec.roughnessVariance;
          metal = 0.0;
          break;
        }

        case "foliage": {
          const canopy = tileableVoronoi(u, v, 10, seed + 59);
          const leafCluster = tileableFbm(u, v, 14, 4, seed + 101);
          const tip = smoothstep01(0.2, 0.85, leafCluster * 0.65 + (1 - canopy) * 0.35);
          r = lerp(secRgb[0], lerp(baseRgb[0], accRgb[0], micro * 0.5), tip) * (0.76 + grain * 0.36);
          g = lerp(secRgb[1], lerp(baseRgb[1], accRgb[1], micro * 0.5), tip) * (0.76 + grain * 0.36);
          b = lerp(secRgb[2], lerp(baseRgb[2], accRgb[2], micro * 0.5), tip) * (0.76 + grain * 0.36);
          height = 0.25 + tip * 0.55 + micro * 0.2;
          ao = 0.48 + tip * 0.46;
          rough = spec.roughnessBase + (1 - tip) * spec.roughnessVariance;
          metal = 0.0;
          break;
        }

        case "tree_bark": {
          const furrow = tileableAnisoFbm(u, v, 18, 3, 4, seed + 29);
          const ridge = smoothstep01(0.32, 0.72, furrow);
          const shade = 0.52 + ridge * 0.48 + (micro - 0.5) * 0.12;
          r = lerp(secRgb[0], baseRgb[0], ridge) * shade;
          g = lerp(secRgb[1], baseRgb[1], ridge) * shade;
          b = lerp(secRgb[2], baseRgb[2], ridge) * shade;
          height = 0.16 + ridge * 0.72 + micro * 0.12;
          ao = 0.36 + ridge * 0.58;
          rough = spec.roughnessBase + (1 - ridge) * spec.roughnessVariance;
          metal = 0.0;
          break;
        }

        case "volcanic_lava": {
          const plate = tileableVoronoi(u + macro * 0.06, v + grain * 0.05, 5, seed + 83);
          const crust = smoothstep01(0.14, 0.38, plate);
          r = lerp(accRgb[0], lerp(secRgb[0], baseRgb[0], grain), crust);
          g = lerp(accRgb[1], lerp(secRgb[1], baseRgb[1], grain), crust);
          b = lerp(accRgb[2], lerp(secRgb[2], baseRgb[2], grain), crust);
          height = 0.12 + crust * 0.76 + (micro - 0.5) * 0.1;
          ao = 0.35 + crust * 0.55;
          rough = lerp(0.28, spec.roughnessBase, crust);
          metal = 0.0;
          break;
        }

        case "glass_architectural": {
          const sheen = tileableFbm(u, v, 4, 2, seed + 17);
          const edgeU = Math.min(u, 1 - u);
          const edgeV = Math.min(v, 1 - v);
          const mullion = edgeU < 0.025 || edgeV < 0.025;
          r = mullion ? accRgb[0] : lerp(baseRgb[0], secRgb[0], sheen * 0.45);
          g = mullion ? accRgb[1] : lerp(baseRgb[1], secRgb[1], sheen * 0.45);
          b = mullion ? accRgb[2] : lerp(baseRgb[2], secRgb[2], sheen * 0.45);
          height = mullion ? 0.78 : 0.5 + (sheen - 0.5) * 0.04;
          ao = mullion ? 0.72 : 0.96;
          rough = mullion ? 0.42 : spec.roughnessBase;
          metal = mullion ? 0.7 : spec.metalnessBase;
          break;
        }

        case "brushed_steel": {
          const brush = tileableAnisoFbm(u, v, 4, 36, 3, seed + 47);
          const panelSeam = u < 0.015 || u > 0.985 || v < 0.015 || v > 0.985;
          const shade = panelSeam ? 0.55 : 0.84 + brush * 0.28;
          r = lerp(secRgb[0], baseRgb[0], brush) * shade;
          g = lerp(secRgb[1], baseRgb[1], brush) * shade;
          b = lerp(secRgb[2], baseRgb[2], brush) * shade;
          height = panelSeam ? 0.24 : 0.54 + (brush - 0.5) * 0.14;
          ao = panelSeam ? 0.45 : 0.88 + brush * 0.1;
          rough = panelSeam ? 0.62 : spec.roughnessBase + (brush - 0.5) * spec.roughnessVariance;
          metal = panelSeam ? 0.45 : spec.metalnessBase;
          break;
        }

        case "ceramic_tile": {
          const cells = 4;
          const tu = (u * cells) % 1;
          const tv = (v * cells) % 1;
          const tx = Math.floor(u * cells);
          const ty = Math.floor(v * cells);
          const isGrout = tu < 0.04 || tu > 0.96 || tv < 0.04 || tv > 0.96;
          const tileVar = hash2d(tx, ty, seed + 67);
          r = isGrout ? secRgb[0] : lerp(baseRgb[0], accRgb[0], tileVar * 0.35) * (0.9 + grain * 0.16);
          g = isGrout ? secRgb[1] : lerp(baseRgb[1], accRgb[1], tileVar * 0.35) * (0.9 + grain * 0.16);
          b = isGrout ? secRgb[2] : lerp(baseRgb[2], accRgb[2], tileVar * 0.35) * (0.9 + grain * 0.16);
          height = isGrout ? 0.24 : 0.66 + (grain - 0.5) * 0.06;
          ao = isGrout ? 0.52 : 0.92;
          rough = isGrout ? 0.86 : spec.roughnessBase + (tileVar - 0.5) * spec.roughnessVariance;
          metal = 0.0;
          break;
        }

        case "fabric_canvas": {
          const warp = Math.sin(u * Math.PI * 64) * 0.5 + 0.5;
          const weft = Math.sin(v * Math.PI * 64) * 0.5 + 0.5;
          const weave = (warp + weft) * 0.5;
          const drape = tileableFbm(u, v, 5, 3, seed + 91);
          const shade = 0.78 + weave * 0.16 + drape * 0.16;
          r = lerp(secRgb[0], baseRgb[0], drape) * shade;
          g = lerp(secRgb[1], baseRgb[1], drape) * shade;
          b = lerp(secRgb[2], baseRgb[2], drape) * shade;
          height = 0.38 + weave * 0.28 + drape * 0.16;
          ao = 0.74 + weave * 0.2;
          rough = spec.roughnessBase + (1 - weave) * spec.roughnessVariance;
          metal = 0.0;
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

  // Multi-scale Sobel tangent-space Normal Map synthesized cleanly from heightField (tileable wrap).
  // Blending 1-px micro Sobel + 2-px medium Sobel + 4-px architectural macro Sobel scaled by
  // resolution ensures 1024px Ultra maps preserve both razor-sharp micro-relief and deep stone bevels!
  const normalData = new Uint8Array(pixelCount * 4);
  const resScale = size / 512;
  const strength = spec.bumpDepth * 4.2 * resScale;
  const r2 = Math.max(1, Math.round(2 * resScale));
  const r3 = Math.max(2, Math.round(4 * resScale));

  const sampleH = (sx: number, sy: number): number => {
    const wx = ((sx % size) + size) % size;
    const wy = ((sy % size) + size) % size;
    return heightField[wy * size + wx] ?? 0.5;
  };

  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      // Scale 1: crisp 1-pixel fine relief
      const tl1 = sampleH(x - 1, y - 1);
      const t1 = sampleH(x, y - 1);
      const tr1 = sampleH(x + 1, y - 1);
      const l1 = sampleH(x - 1, y);
      const r1 = sampleH(x + 1, y);
      const bl1 = sampleH(x - 1, y + 1);
      const b1 = sampleH(x, y + 1);
      const br1 = sampleH(x + 1, y + 1);

      const dx1 = tr1 + 2 * r1 + br1 - (tl1 + 2 * l1 + bl1);
      const dy1 = bl1 + 2 * b1 + br1 - (tl1 + 2 * t1 + tr1);

      // Scale 2: medium bevel slope (radius r2)
      const tl2 = sampleH(x - r2, y - r2);
      const t2 = sampleH(x, y - r2);
      const tr2 = sampleH(x + r2, y - r2);
      const l2 = sampleH(x - r2, y);
      const r2v = sampleH(x + r2, y);
      const bl2 = sampleH(x - r2, y + r2);
      const b2 = sampleH(x, y + r2);
      const br2 = sampleH(x + r2, y + r2);

      const dx2 = (tr2 + 2 * r2v + br2 - (tl2 + 2 * l2 + bl2)) / r2;
      const dy2 = (bl2 + 2 * b2 + br2 - (tl2 + 2 * t2 + tr2)) / r2;

      // Scale 3: broad architectural curvature (radius r3)
      const l3 = sampleH(x - r3, y);
      const r3v = sampleH(x + r3, y);
      const t3 = sampleH(x, y - r3);
      const b3 = sampleH(x, y + r3);
      const dx3 = ((r3v - l3) * 4) / r3;
      const dy3 = ((b3 - t3) * 4) / r3;

      const dx = (dx1 * 0.56 + dx2 * 0.3 + dx3 * 0.14) * strength;
      const dy = (dy1 * 0.56 + dy2 * 0.3 + dy3 * 0.14) * strength;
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
