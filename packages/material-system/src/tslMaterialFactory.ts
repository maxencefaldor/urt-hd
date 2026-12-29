import * as THREE from "three";
import { MeshStandardNodeMaterial } from "three/webgpu";
import {
  clamp,
  color,
  float,
  mix,
  mx_noise_float,
  normalMap,
  normalWorld,
  positionWorld,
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
  };
}

export type SharedLayerUniforms = ReturnType<typeof createSharedLayerUniforms>;

export interface TslMaterialTextures {
  albedo: THREE.Texture;
  normal: THREE.Texture;
  orm: THREE.Texture;
}

/**
 * Builds a modular Three.js TSL NodeMaterial (compiles cleanly to WGSL on WebGPU
 * and GLSL on WebGL2 fallback) featuring:
 *  - World-space metric UV scaling (zero texture stretching across arbitrary brush sizes)
 *  - Anti-tiling macro variation via MaterialX 3D world-space noise
 *  - Architectural grime/weathering layer near ground contact
 *  - Rain wetness & specular puddle pooling on upward-facing surfaces
 *  - Full PBR ORM (AO / Roughness / Metalness) + Tangent-Space Normal Map
 */
export function buildModularTslMaterial(
  slot: MaterialSlotDefinition,
  textures: TslMaterialTextures,
  layerUniforms: SharedLayerUniforms,
): MeshStandardNodeMaterial {
  const mat = new MeshStandardNodeMaterial();
  mat.name = slot.id;

  const tileScale = 1.0 / Math.max(0.25, slot.external?.tileMeters ?? slot.procedural.tileMeters);
  const scaledUv = uv().mul(float(tileScale));

  const albedoSample = texture(textures.albedo, scaledUv).rgb;
  const ormSample = texture(textures.orm, scaledUv);
  const normalSample = texture(textures.normal, scaledUv);

  // 1. World-space anti-tiling macro noise (breaks up repetition on large walls/floors)
  const macroNoise = mx_noise_float(positionWorld.mul(float(0.18))).mul(0.5).add(0.5);
  const detailNoise = mx_noise_float(positionWorld.mul(float(0.62)).add(vec3(11.3, 4.7, 9.1)))
    .mul(0.5)
    .add(0.5);

  const macroTint = mix(
    float(1.0),
    float(0.84).add(macroNoise.mul(0.32)),
    layerUniforms.macroVariation,
  );

  // 2. Architectural grime near ground level (y < 1.2m) + world noise blotches
  const lowWallFactor = float(1.0).sub(smoothstep(float(0.05), float(1.35), positionWorld.y));
  const grimeNoise = smoothstep(float(0.35), float(0.85), detailNoise);
  const grimeMask = clamp(
    lowWallFactor.mul(0.65).add(grimeNoise.mul(0.35)).mul(layerUniforms.grime),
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
  const puddleMask = clamp(upMask.mul(puddleField).mul(layerUniforms.wetness), 0.0, 1.0);
  const dampFactor = clamp(layerUniforms.wetness.mul(0.55).add(puddleMask.mul(0.45)), 0.0, 1.0);

  // Porous surfaces darken cleanly when wet
  const wetDarken = mix(float(1.0), float(0.68), dampFactor.mul(float(1.0).sub(ormSample.b)));

  // Compose final PBR channels
  const tintedAlbedo = albedoSample.mul(macroTint).mul(wetDarken);
  mat.colorNode = mix(tintedAlbedo, grimeColor, grimeMask.mul(0.55));

  // AO (R), Roughness (G) modulated by macro variation, grime, and rain puddles
  mat.aoNode = ormSample.r;
  const baseRough = clamp(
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
  const effNormalStrength = layerUniforms.normalStrength.mul(
    float(1.0).sub(puddleMask.mul(0.88)),
  );
  mat.normalNode = normalMap(normalSample, vec2(effNormalStrength, effNormalStrength));

  if (slot.procedural.emissiveColor && slot.procedural.emissiveIntensity) {
    mat.emissiveNode = color(slot.procedural.emissiveColor).mul(
      float(slot.procedural.emissiveIntensity),
    );
  }

  return mat;
}
