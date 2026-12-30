import * as THREE from "three";
import { MeshStandardNodeMaterial } from "three/webgpu";
import {
  abs,
  clamp,
  color,
  cos,
  dot,
  float,
  fract,
  mix,
  mx_noise_float,
  mx_noise_vec3,
  mx_worley_noise_vec2,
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
 * Computes physically calibrated HDRI environment-map reflection intensity per surface class
 * so matte architectural interiors retain rich shadow depth while wet ice, water, glass,
 * and machined metals catch crisp specular sky reflections.
 */
function resolveEnvMapIntensity(slot: MaterialSlotDefinition): number {
  const id = slot.id;
  const pattern = slot.procedural.pattern;

  if (pattern === "glass_architectural" || id === "glass/architectural") {
    return 1.6;
  }
  if (
    pattern === "castle_water" ||
    id === "castle/water_basin" ||
    pattern === "ice_slick" ||
    id === "ice/slick_pad"
  ) {
    return 1.35;
  }
  if (pattern === "castle_stained_glass" || id === "castle/stained_glass") {
    return 1.25;
  }
  if (
    pattern === "metal_walljump" ||
    pattern === "metal_trim" ||
    pattern === "brushed_steel" ||
    pattern === "ladder_rung" ||
    pattern === "hazard_stripe" ||
    pattern === "castle_gold" ||
    id.startsWith("metal/") ||
    id === "ladder/steel_rung" ||
    id === "castle/gold_relic"
  ) {
    return 0.95;
  }
  if (
    pattern === "castle_marble" ||
    pattern === "ceramic_tile" ||
    id === "castle/marble_tile" ||
    id === "tile/ceramic_architectural"
  ) {
    return 0.65;
  }
  // Matte stone, brick, plaster, concrete, wood, bark, foliage, cliff rock, fabric, volcanic crust
  return 0.42;
}

/**
 * Builds a modular Three.js TSL NodeMaterial (compiles cleanly to WGSL on WebGPU
 * and GLSL on WebGL2 fallback) featuring:
 *  - World-space metric UV scaling (1.0 UV = 1.0 meter -> zero stretching across arbitrary brushes)
 *  - Anti-tiling macro tonal/roughness variation via MaterialX 3D world-space noise
 *  - Subtle multiplicative architectural contact grime (never muddy gray haze)
 *  - Rain wetness & upward-facing specular puddle pooling
 *  - Real translucent Schlick Fresnel reflective water (`castle/water_basin`)
 *  - Real transparent smoked reflective architectural glass (`glass/architectural`)
 *  - Volcanic cooled basalt crust + animated 3D Voronoi molten magma fissures (`volcanic/magma_lava`)
 *  - Photoreal wet-honed obsidian-ice stone (`ice/slick_pad` when backed by scanned `dark_slate`)
 *  - Live UrT Tactical Night/Low-Light Green-Cyan Goggles Intensifier (0 shader rebuilds)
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
  mat.envMapIntensity = resolveEnvMapIntensity(slot);

  const tileScale = 1.0 / Math.max(0.25, slot.external?.tileMeters ?? slot.procedural.tileMeters);
  const scaledUv = uv().mul(float(tileScale));
  const pattern = slot.procedural.pattern;
  const hasExternal = Boolean(slot.external);

  const isWater = pattern === "castle_water" || slot.id === "castle/water_basin";
  const isGlass = pattern === "glass_architectural" || slot.id === "glass/architectural";
  const isLava = pattern === "volcanic_lava" || slot.id === "volcanic/magma_lava";
  const isSlickIce = pattern === "ice_slick" || slot.id === "ice/slick_pad";
  const isStainedGlass = pattern === "castle_stained_glass" || slot.id === "castle/stained_glass";
  const isGoldRelic = pattern === "castle_gold" || slot.id === "castle/gold_relic";
  const isHazard = pattern === "hazard_stripe" || slot.id === "hazard/stripe";

  const t = layerUniforms.time;

  // View-dependent Schlick Fresnel term (used by water, glass, slick obsidian-ice, and NVG rim)
  const ndotv = clamp(abs(dot(normalView, positionViewDirection)), 0.0, 1.0);
  const fresnel = pow(float(1.0).sub(ndotv), float(4.0));
  const softFresnel = pow(float(1.0).sub(ndotv), float(3.0));

  // Dual counter-scrolling ripple UVs for live animated reflective water
  const waterUv1 = scaledUv.add(vec2(t.mul(0.036), t.mul(0.024)));
  const waterUv2 = scaledUv.mul(float(1.43)).add(vec2(t.mul(-0.031), t.mul(0.041)));

  const albedoSample = isWater
    ? mix(texture(textures.albedo, waterUv1).rgb, texture(textures.albedo, waterUv2).rgb, float(0.5))
    : texture(textures.albedo, scaledUv).rgb;
  const ormSample = texture(textures.orm, scaledUv);
  const rawNormalSample = isWater
    ? mix(texture(textures.normal, waterUv1), texture(textures.normal, waterUv2), float(0.5))
    : texture(textures.normal, scaledUv);

  // 1. World-space anti-tiling macro noise (breaks up repetition across wide walls, cliffs & floors)
  const macroNoise = mx_noise_float(positionWorld.mul(float(0.18))).mul(0.5).add(0.5);
  const detailNoise = mx_noise_float(positionWorld.mul(float(0.62)).add(vec3(11.3, 4.7, 9.1)))
    .mul(0.5)
    .add(0.5);

  const macroTint =
    isWater || isGlass
      ? float(1.0)
      : mix(float(1.0), float(0.87).add(macroNoise.mul(0.26)), layerUniforms.macroVariation);

  // 2. Subtle multiplicative contact weathering near ground/corners (preserves crisp texture detail)
  const lowWallFactor = float(1.0).sub(smoothstep(float(0.04), float(1.15), positionWorld.y));
  const grimeNoise = smoothstep(float(0.38), float(0.86), detailNoise);
  const grimeScale =
    isWater || isGlass || isLava || isGoldRelic || isSlickIce
      ? float(0.0)
      : isStainedGlass
        ? float(0.12)
        : float(1.0);
  const grimeMask = clamp(
    lowWallFactor.mul(0.55).add(grimeNoise.mul(0.45)).mul(layerUniforms.grime).mul(grimeScale),
    0.0,
    0.45,
  );

  // 3. Rain wetness & upward-facing specular puddles (smooth mirror reflection where water pools)
  const upMask = smoothstep(float(0.65), float(0.95), normalWorld.y);
  const puddleField = smoothstep(
    float(0.72).sub(layerUniforms.wetness.mul(0.45)),
    float(0.88).sub(layerUniforms.wetness.mul(0.32)),
    macroNoise.mul(0.65).add(detailNoise.mul(0.35)),
  );
  const suppressRain = isWater || isGlass || isLava;
  const puddleMask = suppressRain
    ? float(0.0)
    : clamp(upMask.mul(puddleField).mul(layerUniforms.wetness), 0.0, 1.0);
  const dampFactor = suppressRain
    ? float(0.0)
    : clamp(layerUniforms.wetness.mul(0.52).add(puddleMask.mul(0.48)), 0.0, 1.0);

  // Porous non-metal surfaces darken naturally when wet
  const wetDarken = mix(float(1.0), float(0.72), dampFactor.mul(float(1.0).sub(ormSample.b)));

  // 4. Specialized AAA surface albedo composition
  let surfaceAlbedo = albedoSample.mul(macroTint).mul(wetDarken);

  // Volcanic lava fissure nodes (constructed lazily only for volcanic/magma_lava materials)
  const buildLavaNodes = () => {
    const flowDrift = vec3(t.mul(0.055), t.mul(0.025), t.mul(-0.042));
    const warp = mx_noise_vec3(positionWorld.mul(float(0.55)).add(flowDrift)).mul(0.42);
    const worley = mx_worley_noise_vec2(positionWorld.mul(float(0.46)).add(warp), float(0.95));
    const edgeDist = clamp(worley.y.sub(worley.x), 0.0, 1.0);

    // Secondary fine spiderweb cracks inside the cooled basalt plates
    const fineWorley = mx_worley_noise_vec2(
      positionWorld.mul(float(1.18)).sub(flowDrift.mul(0.7)).add(warp.mul(0.5)),
      float(0.92),
    );
    const fineDist = clamp(fineWorley.y.sub(fineWorley.x), 0.0, 1.0);

    const primaryCrack = float(1.0).sub(smoothstep(float(0.02), float(0.24), edgeDist));
    const secondaryCrack = float(1.0)
      .sub(smoothstep(float(0.01), float(0.11), fineDist))
      .mul(0.68);
    const fissureMask = clamp(primaryCrack.add(secondaryCrack), 0.0, 1.0);
    const coreMask = float(1.0).sub(smoothstep(float(0.0), float(0.095), edgeDist));
    const heatPulse = mx_noise_float(positionWorld.mul(float(0.42)).add(vec3(0.0, t.mul(0.22), 0.0)))
      .mul(0.28)
      .add(0.86);
    return { fissureMask, coreMask, heatPulse };
  };
  const lavaNodes = isLava ? buildLavaNodes() : null;

  if (isWater) {
    // True translucent reflective courtyard/pool water with Schlick Fresnel depth-to-sky transition
    mat.transparent = true;
    mat.opacity = 0.78;
    mat.side = THREE.DoubleSide;
    mat.depthWrite = false;

    const deepEmeraldNavy = vec3(0.031, 0.157, 0.204); // #082834 deep translucent absorption
    const grazingSkyReflect = vec3(0.46, 0.64, 0.74);
    const rippleShimmer = sin(positionWorld.x.mul(3.4).add(t.mul(1.9)))
      .mul(cos(positionWorld.z.mul(3.1).sub(t.mul(1.6))))
      .mul(0.04)
      .add(1.0);
    surfaceAlbedo = mix(deepEmeraldNavy, grazingSkyReflect, fresnel.mul(0.88)).mul(rippleShimmer);
    mat.opacityNode = clamp(float(0.64).add(fresnel.mul(0.32)), 0.62, 0.96);
  } else if (isGlass) {
    // Real transparent smoked architectural glass with crisp grazing Fresnel reflection
    mat.transparent = true;
    mat.opacity = 0.28;
    mat.side = THREE.DoubleSide;
    mat.depthWrite = false;

    const smokedGlassTint = vec3(0.114, 0.169, 0.208); // #1d2b35 architectural blue-smoke glass
    const grazingTint = vec3(0.48, 0.62, 0.72);
    const microTint = float(0.92).add(dot(albedoSample, vec3(0.33, 0.33, 0.34)).mul(0.16));
    surfaceAlbedo = mix(smokedGlassTint, grazingTint, fresnel.mul(0.75)).mul(microTint);
    mat.opacityNode = clamp(float(0.22).add(fresnel.mul(0.48)), 0.2, 0.72);
  } else if (lavaNodes) {
    // Cooled charred volcanic basalt crust with slowly flowing 3D Voronoi molten magma veins
    const darkBasalt = albedoSample.mul(vec3(0.52, 0.48, 0.46)).mul(macroTint);
    const moltenAlbedo = mix(vec3(0.32, 0.05, 0.01), vec3(0.95, 0.34, 0.04), lavaNodes.coreMask);
    surfaceAlbedo = mix(darkBasalt, moltenAlbedo, lavaNodes.fissureMask);
  } else if (isSlickIce && hasExternal) {
    // Sleek wet-honed obsidian-slate ice (replaces cartoon baby-blue on photoreal packs)
    const slateLuma = clamp(dot(albedoSample, vec3(0.299, 0.587, 0.114)), 0.0, 1.0);
    const obsidianIce = mix(
      vec3(slateLuma).mul(vec3(0.42, 0.58, 0.72)),
      albedoSample.mul(vec3(0.48, 0.68, 0.84)),
      float(0.28),
    );
    const icyFresnelSheen = vec3(0.24, 0.4, 0.52).mul(softFresnel).mul(0.55);
    surfaceAlbedo = obsidianIce.mul(macroTint).add(icyFresnelSheen);
  } else if (isHazard && hasExternal) {
    // Industrial weathered caution stripes painted over real scanned steel plate
    const stripePhase = fract(scaledUv.x.add(scaledUv.y).mul(2.4));
    const stripeMask = smoothstep(float(0.46), float(0.5), stripePhase).mul(
      float(1.0).sub(smoothstep(float(0.96), float(1.0), stripePhase)),
    );
    const paintWear = smoothstep(float(0.28), float(0.76), ormSample.g.mul(0.8).add(detailNoise.mul(0.4)));
    const cautionYellow = vec3(0.76, 0.54, 0.08).mul(float(0.85).add(detailNoise.mul(0.25)));
    const darkSteel = albedoSample.mul(vec3(0.46, 0.48, 0.52));
    surfaceAlbedo = mix(darkSteel, cautionYellow, stripeMask.mul(paintWear)).mul(macroTint);
  } else if (isGoldRelic && hasExternal) {
    // Antique forged hammered gold backed by scanned metallic micro-relief
    const goldBase = mix(vec3(0.68, 0.48, 0.15), vec3(0.94, 0.76, 0.34), clamp(dot(albedoSample, vec3(0.33, 0.33, 0.34)).mul(1.8), 0.0, 1.0));
    surfaceAlbedo = goldBase.mul(macroTint);
  } else if (isStainedGlass && hasExternal) {
    // Backlit Gothic stained glass backed by scanned leaded architectural tile grid
    const tileLuma = clamp(dot(albedoSample, vec3(0.299, 0.587, 0.114)), 0.0, 1.0);
    const leadMask = smoothstep(float(0.16), float(0.34), tileLuma);
    const jewelWave = sin(scaledUv.x.mul(3.14159).add(scaledUv.y.mul(1.57))).mul(0.5).add(0.5);
    const jewelColor = mix(
      vec3(0.14, 0.34, 0.72),
      mix(vec3(0.72, 0.16, 0.22), vec3(0.86, 0.62, 0.16), detailNoise),
      jewelWave,
    );
    surfaceAlbedo = mix(vec3(0.06, 0.06, 0.07), jewelColor, leadMask);
  }

  // Apply subtle multiplicative contact darkening grime (never flat muddy gray paint)
  const standardAlbedo = mix(
    surfaceAlbedo,
    surfaceAlbedo.mul(vec3(0.54, 0.52, 0.5)),
    grimeMask,
  );

  // 5. UrT Tactical Goggles (Night/Low-Light Green-Cyan Intensifier + crisp edge contrast)
  const tacAmount = clamp(layerUniforms.tacGoggles, 0.0, 1.0);
  const luma = clamp(dot(standardAlbedo, vec3(0.299, 0.587, 0.114)), 0.0, 1.0);
  const edgeRim = pow(float(1.0).sub(ndotv), float(2.4));
  const nvgSignal = clamp(
    luma.mul(0.82).add(ormSample.r.mul(0.18)).add(edgeRim.mul(0.38)),
    0.0,
    1.0,
  );
  const nvgDark = vec3(0.03, 0.14, 0.1);
  const nvgMid = vec3(0.12, 0.78, 0.52);
  const nvgBright = vec3(0.58, 1.0, 0.84);
  const nvgGrad = mix(
    mix(nvgDark, nvgMid, smoothstep(float(0.05), float(0.62), nvgSignal)),
    nvgBright,
    smoothstep(float(0.58), float(1.0), nvgSignal),
  );

  mat.colorNode = mix(standardAlbedo, nvgGrad, tacAmount);

  // 6. Ambient Occlusion (R)
  mat.aoNode = isWater || isGlass ? float(1.0) : ormSample.r;

  // Optional BSP baked lightmap sampled via secondary UV channel (uv1).
  if (options?.lightMap) {
    const lmIntensity = options.lightMapIntensity ?? 1.0;
    mat.lightMap = options.lightMap;
    mat.lightMapIntensity = lmIntensity;
    mat.lightMapNode = texture(options.lightMap, uv(1)).rgb.mul(float(lmIntensity));
  }

  // 7. Roughness (G) & Metalness (B) calibrated per surface physics class
  if (isWater) {
    mat.roughnessNode = float(0.04);
    mat.metalnessNode = float(0.06);
  } else if (isGlass) {
    mat.roughnessNode = float(0.05);
    mat.metalnessNode = float(0.1);
  } else if (isSlickIce && hasExternal) {
    // Low-roughness wet-honed obsidian ice (0.08..0.16)
    mat.roughnessNode = clamp(ormSample.g.mul(0.18).add(0.06), 0.08, 0.16);
    mat.metalnessNode = float(0.12);
  } else if (lavaNodes) {
    // Rough matte cooled basalt crust (~0.84) with smoother molten lava channels (~0.24)
    const basaltRough = clamp(ormSample.g.mul(0.85).add(0.14), 0.55, 0.96);
    mat.roughnessNode = mix(basaltRough, float(0.24), lavaNodes.fissureMask);
    mat.metalnessNode = float(0.0);
  } else if (isGoldRelic && hasExternal) {
    mat.roughnessNode = clamp(ormSample.g.mul(0.42).add(0.1), 0.16, 0.36);
    mat.metalnessNode = float(0.94);
  } else {
    const baseRough = clamp(
      ormSample.g
        .add(macroNoise.sub(0.5).mul(0.12).mul(layerUniforms.macroVariation))
        .add(grimeMask.mul(0.14)),
      0.05,
      0.98,
    );
    const dampRough = mix(baseRough, baseRough.mul(0.46), dampFactor);
    mat.roughnessNode = mix(dampRough, float(0.055), puddleMask);
    mat.metalnessNode = ormSample.b;
  }

  // 8. Tangent-space Normal Map (crisp directional relief; dual ripple wave on water; sleek on glass)
  if (isWater) {
    // Blend scanned surface normal detail with subtle dual-sine organic water ripples
    const waveX = sin(positionWorld.x.mul(4.2).add(t.mul(2.3)))
      .mul(cos(positionWorld.z.mul(3.6).sub(t.mul(1.8))))
      .mul(0.14);
    const waveY = cos(positionWorld.x.mul(3.3).sub(t.mul(1.7)))
      .mul(sin(positionWorld.z.mul(4.5).add(t.mul(2.1))))
      .mul(0.14);
    const rippleNormalSample = vec3(
      clamp(rawNormalSample.x.add(waveX), 0.0, 1.0),
      clamp(rawNormalSample.y.add(waveY), 0.0, 1.0),
      rawNormalSample.z,
    );
    const waterNormalStrength = layerUniforms.normalStrength.mul(0.32);
    mat.normalNode = normalMap(rippleNormalSample, vec2(waterNormalStrength, waterNormalStrength));
  } else if (isGlass) {
    const glassNormalStrength = float(0.06);
    mat.normalNode = normalMap(rawNormalSample, vec2(glassNormalStrength, glassNormalStrength));
  } else if (isSlickIce && hasExternal) {
    const iceNormalStrength = layerUniforms.normalStrength.mul(0.45);
    mat.normalNode = normalMap(rawNormalSample, vec2(iceNormalStrength, iceNormalStrength));
  } else {
    const effNormalStrength = layerUniforms.normalStrength.mul(
      float(1.0).sub(puddleMask.mul(0.88)),
    );
    mat.normalNode = normalMap(rawNormalSample, vec2(effNormalStrength, effNormalStrength));
  }

  // 9. Emissive composition (incandescent magma veins, subtle water caustics, backlit stained glass, NVG boost)
  const nvgEmissive = nvgGrad.mul(float(0.28).add(edgeRim.mul(0.32))).mul(tacAmount);

  if (lavaNodes) {
    // Incandescent volcanic magma fissures: deep ember crimson -> vivid orange #ff4500 -> molten gold #ffb020
    const magmaEdge = vec3(0.75, 0.08, 0.0);
    const magmaMid = vec3(1.0, 0.27, 0.0); // #ff4500
    const magmaHot = vec3(1.0, 0.69, 0.125); // #ffb020
    const fissureColor = mix(
      mix(magmaEdge, magmaMid, smoothstep(float(0.15), float(0.72), lavaNodes.fissureMask)),
      magmaHot,
      lavaNodes.coreMask,
    );
    const magmaGlow = fissureColor
      .mul(lavaNodes.fissureMask)
      .mul(float(2.4).add(lavaNodes.coreMask.mul(1.8)))
      .mul(lavaNodes.heatPulse);
    mat.emissiveNode = magmaGlow.add(nvgEmissive);
  } else if (isWater) {
    // Delicate underwater caustic shimmer — never bright opaque neon plastic
    const caustic = sin(positionWorld.x.mul(3.1).add(t.mul(2.1)))
      .mul(cos(positionWorld.z.mul(2.9).sub(t.mul(1.7))))
      .mul(0.5)
      .add(0.5);
    const causticGlow = vec3(0.03, 0.16, 0.2)
      .mul(float(0.12).add(pow(caustic, float(3.0)).mul(0.14)))
      .mul(float(1.0).sub(fresnel.mul(0.65)));
    mat.emissiveNode = causticGlow.add(nvgEmissive);
  } else if (isGlass) {
    mat.emissiveNode = nvgEmissive;
  } else if (isStainedGlass) {
    const rawLuma = clamp(dot(surfaceAlbedo, vec3(0.299, 0.587, 0.114)), 0.0, 1.0);
    const paneGlowMask = smoothstep(float(0.08), float(0.22), rawLuma);
    const glowStrength = float(slot.procedural.emissiveIntensity ?? 0.62);
    const glassGlow = surfaceAlbedo
      .mul(vec3(1.08, 1.02, 0.94))
      .mul(glowStrength)
      .mul(paneGlowMask);
    mat.emissiveNode = glassGlow.add(nvgEmissive);
  } else if (isGoldRelic) {
    const goldShimmer = sin(
      t.mul(2.2).add(positionWorld.x.mul(2.8)).add(positionWorld.y.mul(3.4)),
    )
      .mul(0.16)
      .add(0.95);
    const goldGlow = color(slot.procedural.emissiveColor ?? "#3d2806")
      .mul(float(slot.procedural.emissiveIntensity ?? 0.12))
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
