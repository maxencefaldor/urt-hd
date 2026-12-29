import * as THREE from "three";
import { MeshStandardNodeMaterial } from "three/webgpu";
import {
  abs,
  clamp,
  color,
  cos,
  dot,
  float,
  mix,
  mx_noise_float,
  normalMap,
  normalView,
  normalWorld,
  positionViewDirection,
  positionWorld,
  pow,
  sin,
  smoothstep,
  texture,
  uniform,
  uv,
  vec2,
  vec3,
} from "three/tsl";
import type { MaterialLayerModifiers, MaterialSlotDefinition } from "./types.js";

export function createSharedLayerUniforms(initial: MaterialLayerModifiers) {
  return {
    wetness: uniform(initial.wetness),
    grime: uniform(initial.grime),
    macroVariation: uniform(initial.macroVariation),
    normalStrength: uniform(initial.normalStrength),
    tacGoggles: uniform(initial.tacGoggles),
    time: uniform(0),
  };
}

export type SharedLayerUniforms = ReturnType<typeof createSharedLayerUniforms>;

export interface TslMaterialTextures {
  albedo: THREE.Texture;
  normal: THREE.Texture;
  orm: THREE.Texture;
}

export interface TslMaterialOptions {
  /**
   * Optional baked Quake III / Urban Terror BSP lightmap texture sampled from secondary `uv1`.
   * When omitted, `mat.lightMapNode` stays `null` so callers can still assign `mat.lightMap`
   * and `mat.lightMapIntensity` directly on the returned `MeshStandardNodeMaterial`.
   */
  lightMap?: THREE.Texture | null;
  /** Irradiance intensity multiplier for `lightMap` (default: 1.0). */
  lightMapIntensity?: number;
}

/**
 * Builds a modular Three.js TSL NodeMaterial (compiles cleanly to WGSL on WebGPU
 * and GLSL on WebGL2 fallback) featuring:
 *  - World-space metric UV scaling (zero texture stretching across arbitrary brush sizes)
 *  - Anti-tiling macro variation via MaterialX 3D world-space noise
 *  - Architectural grime/weathering layer near ground contact
 *  - Rain wetness & specular puddle pooling on upward-facing surfaces
 *  - Live UrT Tactical Night/Low-Light Green-Cyan Goggles Intensifier (0 shader rebuilds)
 *  - Full PBR ORM (R = AO, G = Roughness, B = Metalness) + OpenGL Tangent-Space Normal Map
 *  - Native BSP Baked Lightmap (`lightMap` / `uv1`) compatibility alongside `aoNode`
 */
export function buildModularTslMaterial(
  slot: MaterialSlotDefinition,
  textures: TslMaterialTextures,
  layerUniforms: SharedLayerUniforms,
  options?: TslMaterialOptions,
): MeshStandardNodeMaterial {
  const mat = new MeshStandardNodeMaterial();
  mat.name = slot.id;

  const tileScale = 1.0 / Math.max(0.25, slot.external?.tileMeters ?? slot.procedural.tileMeters);
  const scaledUv = uv().mul(float(tileScale));
  const pattern = slot.procedural.pattern;
  const isWater = pattern === "castle_water";
  const isStainedGlass = pattern === "castle_stained_glass";
  const isGoldRelic = pattern === "castle_gold";

  const t = layerUniforms.time;

  // Dual counter-scrolling ripple UVs for live animated courtyard fountain water
  const waterUv1 = scaledUv.add(vec2(t.mul(0.042), t.mul(0.028)));
  const waterUv2 = scaledUv.mul(float(1.37)).add(vec2(t.mul(-0.036), t.mul(0.046)));

  const albedoSample = isWater
    ? mix(texture(textures.albedo, waterUv1).rgb, texture(textures.albedo, waterUv2).rgb, float(0.5))
    : texture(textures.albedo, scaledUv).rgb;
  const ormSample = texture(textures.orm, scaledUv);
  const normalSample = isWater
    ? mix(texture(textures.normal, waterUv1), texture(textures.normal, waterUv2), float(0.5))
    : texture(textures.normal, scaledUv);

  // 1. World-space anti-tiling macro noise (breaks up repetition on large walls/floors)
  const macroNoise = mx_noise_float(positionWorld.mul(float(0.18))).mul(0.5).add(0.5);
  const detailNoise = mx_noise_float(positionWorld.mul(float(0.62)).add(vec3(11.3, 4.7, 9.1)))
    .mul(0.5)
    .add(0.5);

  const macroTint = isWater
    ? float(0.94).add(
        sin(positionWorld.x.mul(2.1).add(t.mul(1.8)))
          .mul(cos(positionWorld.z.mul(1.9).sub(t.mul(1.4))))
          .mul(0.07)
          .add(0.07),
      )
    : mix(float(1.0), float(0.84).add(macroNoise.mul(0.32)), layerUniforms.macroVariation);

  // 2. Architectural grime near ground level (y < 1.2m) + world noise blotches
  const lowWallFactor = float(1.0).sub(smoothstep(float(0.05), float(1.35), positionWorld.y));
  const grimeNoise = smoothstep(float(0.35), float(0.85), detailNoise);
  const grimeScale = isWater || isGoldRelic ? float(0.0) : isStainedGlass ? float(0.15) : float(1.0);
  const grimeMask = clamp(
    lowWallFactor.mul(0.65).add(grimeNoise.mul(0.35)).mul(layerUniforms.grime).mul(grimeScale),
    0.0,
    0.75,
  );
  const grimeColor = vec3(0.09, 0.085, 0.08);

  // 3. Rain wetness & upward-facing specular puddles (smooth mirror reflection where water pools)
  const upMask = smoothstep(float(0.65), float(0.95), normalWorld.y);
  const puddleField = smoothstep(
    float(0.72).sub(layerUniforms.wetness.mul(0.45)),
    float(0.88).sub(layerUniforms.wetness.mul(0.32)),
    macroNoise.mul(0.65).add(detailNoise.mul(0.35)),
  );
  const puddleMask = isWater
    ? float(0.0)
    : clamp(upMask.mul(puddleField).mul(layerUniforms.wetness), 0.0, 1.0);
  const dampFactor = isWater
    ? float(0.0)
    : clamp(layerUniforms.wetness.mul(0.55).add(puddleMask.mul(0.45)), 0.0, 1.0);

  // Porous surfaces darken cleanly when wet
  const wetDarken = mix(float(1.0), float(0.68), dampFactor.mul(float(1.0).sub(ormSample.b)));

  // Compose standard PBR albedo
  const tintedAlbedo = albedoSample.mul(macroTint).mul(wetDarken);
  const standardAlbedo = mix(tintedAlbedo, grimeColor, grimeMask.mul(0.55));

  // 4. UrT Tactical Goggles (Night/Low-Light Green-Cyan Intensifier + crisp edge contrast)
  const tacAmount = clamp(layerUniforms.tacGoggles, 0.0, 1.0);
  const luma = clamp(dot(standardAlbedo, vec3(0.299, 0.587, 0.114)), 0.0, 1.0);
  // Subtle grazing-angle edge contrast so architecture silhouettes pop in NVG vision
  const ndotv = clamp(abs(dot(normalView, positionViewDirection)), 0.0, 1.0);
  const edgeRim = pow(float(1.0).sub(ndotv), float(2.4));
  // Subtle crisp phosphor lift combining boosted luminance, AO micro-contrast & rim edge
  const nvgSignal = clamp(
    luma.mul(0.82).add(ormSample.r.mul(0.18)).add(edgeRim.mul(0.38)),
    0.0,
    1.0,
  );
  const nvgDark = vec3(0.03, 0.14, 0.10);
  const nvgMid = vec3(0.12, 0.78, 0.52);
  const nvgBright = vec3(0.58, 1.0, 0.84);
  const nvgGrad = mix(
    mix(nvgDark, nvgMid, smoothstep(float(0.05), float(0.62), nvgSignal)),
    nvgBright,
    smoothstep(float(0.58), float(1.0), nvgSignal),
  );

  mat.colorNode = mix(standardAlbedo, nvgGrad, tacAmount);

  // AO (R), Roughness (G) modulated by macro variation, grime, and rain puddles
  mat.aoNode = ormSample.r;

  // Optional BSP baked lightmap sampled via secondary UV channel (uv1).
  // When not supplied here, `mat.lightMapNode` remains null so direct `mat.lightMap` assignment works natively.
  if (options?.lightMap) {
    const lmIntensity = options.lightMapIntensity ?? 1.0;
    mat.lightMap = options.lightMap;
    mat.lightMapIntensity = lmIntensity;
    mat.lightMapNode = texture(options.lightMap, uv(1)).rgb.mul(float(lmIntensity));
  }

  const baseRough = isWater
    ? clamp(ormSample.g, 0.04, 0.12)
    : clamp(
        ormSample.g
          .add(macroNoise.sub(0.5).mul(0.14).mul(layerUniforms.macroVariation))
          .add(grimeMask.mul(0.15)),
        0.04,
        0.98,
      );
  const dampRough = mix(baseRough, baseRough.mul(0.48), dampFactor);
  mat.roughnessNode = mix(dampRough, float(0.055), puddleMask);

  // Metalness (B)
  mat.metalnessNode = ormSample.b;

  // Tangent-space normal flattened cleanly inside standing water puddles
  const effNormalStrength = isWater
    ? layerUniforms.normalStrength.mul(0.65)
    : layerUniforms.normalStrength.mul(float(1.0).sub(puddleMask.mul(0.88)));
  mat.normalNode = normalMap(normalSample, vec2(effNormalStrength, effNormalStrength));

  // Self-illuminated low-light phosphor intensifier boost under Tac Goggles (keeps shadowed corners readable)
  const nvgEmissive = nvgGrad
    .mul(float(0.28).add(edgeRim.mul(0.32)))
    .mul(tacAmount);

  if (isStainedGlass) {
    // Backlit gothic stained glass: dark lead cames stay silhouetted while jewel panes radiate warm glow
    const rawLuma = clamp(dot(albedoSample, vec3(0.299, 0.587, 0.114)), 0.0, 1.0);
    const paneGlowMask = smoothstep(float(0.1), float(0.24), rawLuma);
    const glowStrength = float(slot.procedural.emissiveIntensity ?? 0.85);
    const glassGlow = albedoSample.mul(vec3(1.12, 1.04, 0.94)).mul(glowStrength).mul(paneGlowMask);
    mat.emissiveNode = glassGlow.add(nvgEmissive);
  } else if (isWater) {
    // Subtle sunlit turquoise caustic luminance inside courtyard water basins
    const causticPulse = sin(positionWorld.x.mul(2.4).add(t.mul(2.1)))
      .mul(cos(positionWorld.z.mul(2.2).sub(t.mul(1.7))))
      .mul(0.25)
      .add(0.75);
    const waterGlow = color(slot.procedural.emissiveColor ?? "#0a3b47")
      .mul(float(slot.procedural.emissiveIntensity ?? 0.22))
      .mul(causticPulse);
    mat.emissiveNode = waterGlow.add(nvgEmissive);
  } else if (isGoldRelic) {
    // Living warm hammered gold shimmer for the Secret Vault Easter Egg relic
    const goldShimmer = sin(
      t.mul(2.4).add(positionWorld.x.mul(3.2)).add(positionWorld.y.mul(4.1)),
    )
      .mul(0.22)
      .add(1.0);
    const goldGlow = color(slot.procedural.emissiveColor ?? "#593b08")
      .mul(float(slot.procedural.emissiveIntensity ?? 0.24))
      .mul(goldShimmer);
    mat.emissiveNode = goldGlow.add(nvgEmissive);
  } else if (slot.procedural.emissiveColor && slot.procedural.emissiveIntensity) {
    const baseEmissive = color(slot.procedural.emissiveColor).mul(
      float(slot.procedural.emissiveIntensity),
    );
    mat.emissiveNode = baseEmissive.add(nvgEmissive);
  } else {
    mat.emissiveNode = nvgEmissive;
  }

  return mat;
}
