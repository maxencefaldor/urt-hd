export type SemanticMaterialId =
  | "concrete/floor_grid"
  | "concrete/urban_wall"
  | "concrete/platform_clean"
  | "asphalt/slide_lane"
  | "metal/walljump_panel"
  | "metal/trim_dark"
  | "metal/brushed_steel"
  | "wood/crate_military"
  | "wood/tree_bark"
  | "brick/industrial"
  | "hazard/stripe"
  | "ice/slick_pad"
  | "ladder/steel_rung"
  | "sandstone/abbey_stone"
  | "plaster/mediterranean_stucco"
  | "rock/canyon_cliff"
  | "foliage/mediterranean"
  | "volcanic/magma_lava"
  | "glass/architectural"
  | "tile/ceramic_architectural"
  | "fabric/awning"
  | "castle/ashlar_limestone"
  | "castle/cobblestone"
  | "castle/marble_tile"
  | "castle/oak_timber"
  | "castle/terracotta_roof"
  | "castle/crimson_banner"
  | "castle/stained_glass"
  | "castle/water_basin"
  | "castle/gold_relic"
  | "castle/moss_stone"
  | (string & {});

export type FootstepClass = "concrete" | "metal" | "wood" | "asphalt" | "brick" | "ice" | "sandstone";

export type QualityTier = "low" | "medium" | "high" | "ultra";

export interface SurfacePhysicsMeta {
  footstepClass: FootstepClass;
  penetrationMultiplier: number;
  decalType: "stone" | "metal" | "wood" | "ice";
}

/**
 * Live GPU uniform modifiers composed inside our TSL node material graph.
 * Adjusting these updates every surface in the arena at full framerate with zero shader rebuilds.
 */
export interface MaterialLayerModifiers {
  /** Rain wetness & upward-facing puddle mask (0..1). */
  wetness: number;
  /** Architectural weathering & macro grime blend (0..1). */
  grime: number;
  /** Anti-tiling macro tonal/roughness variation (0..1). */
  macroVariation: number;
  /** Tangent-space normal map intensity (0..2). */
  normalStrength: number;
  /** UrT Tactical Night/Low-Light Goggles green-cyan intensifier (0..1). */
  tacGoggles: number;
}

export type ProceduralPattern =
  | "concrete_grid"
  | "concrete_wall"
  | "concrete_clean"
  | "asphalt"
  | "metal_walljump"
  | "metal_trim"
  | "brushed_steel"
  | "wood_crate"
  | "tree_bark"
  | "brick"
  | "hazard_stripe"
  | "ice_slick"
  | "ladder_rung"
  | "abbey_sandstone"
  | "stucco_plaster"
  | "rock_cliff"
  | "foliage"
  | "volcanic_lava"
  | "glass_architectural"
  | "ceramic_tile"
  | "fabric_canvas"
  | "castle_ashlar"
  | "castle_cobble"
  | "castle_marble"
  | "castle_oak"
  | "castle_terracotta"
  | "castle_banner"
  | "castle_stained_glass"
  | "castle_water"
  | "castle_gold"
  | "castle_moss_stone";

export interface ProceduralPbrSpec {
  pattern: ProceduralPattern;
  baseColor: string;
  secondaryColor: string;
  accentColor: string;
  roughnessBase: number;
  roughnessVariance: number;
  metalnessBase: number;
  bumpDepth: number;
  /** World-space meters per single texture tile (e.g., 2.0m = 64 QU). */
  tileMeters: number;
  /** Optional subtle emissive tint for futuristic/noir packs. */
  emissiveColor?: string;
  emissiveIntensity?: number;
}

/**
 * External GPU-compressed PBR channels (KTX2/Basis Universal or WebP/PNG).
 * When provided on a material slot, the registry streams these directly onto the GPU
 * instead of synthesizing procedural PBR textures.
 */
export interface ExternalPbrSources {
  albedoUrl: string;
  normalUrl?: string;
  /** Packed ORM texture: R = Ambient Occlusion, G = Roughness, B = Metallic. */
  ormUrl?: string;
  tileMeters: number;
}

export interface MaterialSlotDefinition {
  id: SemanticMaterialId;
  displayName: string;
  procedural: ProceduralPbrSpec;
  external?: ExternalPbrSources;
}

export interface EnvironmentLightingPreset {
  skyTop: string;
  skyHorizon: string;
  groundBounce: string;
  sunColor: string;
  sunIntensity: number;
  sunDirection: [number, number, number];
  hemiIntensity: number;
  fogColor: string;
  fogDensity: number;
  exposure: number;
  /** Optional equirectangular Radiance HDR (`.hdr`) skybox & PMREM IBL URL (e.g. Poly Haven CC0). */
  hdriUrl?: string;
}

export interface TexturePackManifest {
  id: string;
  name: string;
  tagline: string;
  author: string;
  version: string;
  defaultModifiers: MaterialLayerModifiers;
  lighting: EnvironmentLightingPreset;
  materials: Record<string, MaterialSlotDefinition>;
}

/**
 * Canonical physics/audio metadata per semantic material ID.
 * Completely independent of whichever visual Texture Pack a player activates.
 */
export const SURFACE_PHYSICS_CATALOG: Record<string, SurfacePhysicsMeta> = {
  "concrete/floor_grid": { footstepClass: "concrete", penetrationMultiplier: 0.35, decalType: "stone" },
  "concrete/urban_wall": { footstepClass: "concrete", penetrationMultiplier: 0.25, decalType: "stone" },
  "concrete/platform_clean": { footstepClass: "concrete", penetrationMultiplier: 0.35, decalType: "stone" },
  "asphalt/slide_lane": { footstepClass: "asphalt", penetrationMultiplier: 0.3, decalType: "stone" },
  "metal/walljump_panel": { footstepClass: "metal", penetrationMultiplier: 0.5, decalType: "metal" },
  "metal/trim_dark": { footstepClass: "metal", penetrationMultiplier: 0.45, decalType: "metal" },
  "metal/brushed_steel": { footstepClass: "metal", penetrationMultiplier: 0.42, decalType: "metal" },
  "wood/crate_military": { footstepClass: "wood", penetrationMultiplier: 0.85, decalType: "wood" },
  "wood/tree_bark": { footstepClass: "wood", penetrationMultiplier: 0.65, decalType: "wood" },
  "brick/industrial": { footstepClass: "brick", penetrationMultiplier: 0.4, decalType: "stone" },
  "hazard/stripe": { footstepClass: "metal", penetrationMultiplier: 0.55, decalType: "metal" },
  "ice/slick_pad": { footstepClass: "ice", penetrationMultiplier: 0.65, decalType: "ice" },
  "ladder/steel_rung": { footstepClass: "metal", penetrationMultiplier: 0.78, decalType: "metal" },
  "sandstone/abbey_stone": { footstepClass: "sandstone", penetrationMultiplier: 0.3, decalType: "stone" },
  "plaster/mediterranean_stucco": { footstepClass: "concrete", penetrationMultiplier: 0.38, decalType: "stone" },
  "rock/canyon_cliff": { footstepClass: "sandstone", penetrationMultiplier: 0.22, decalType: "stone" },
  "foliage/mediterranean": { footstepClass: "wood", penetrationMultiplier: 0.96, decalType: "wood" },
  "volcanic/magma_lava": { footstepClass: "sandstone", penetrationMultiplier: 0.2, decalType: "stone" },
  "glass/architectural": { footstepClass: "ice", penetrationMultiplier: 0.92, decalType: "ice" },
  "tile/ceramic_architectural": { footstepClass: "concrete", penetrationMultiplier: 0.36, decalType: "stone" },
  "fabric/awning": { footstepClass: "wood", penetrationMultiplier: 0.98, decalType: "wood" },
  "castle/ashlar_limestone": { footstepClass: "sandstone", penetrationMultiplier: 0.24, decalType: "stone" },
  "castle/cobblestone": { footstepClass: "concrete", penetrationMultiplier: 0.28, decalType: "stone" },
  "castle/marble_tile": { footstepClass: "concrete", penetrationMultiplier: 0.3, decalType: "stone" },
  "castle/oak_timber": { footstepClass: "wood", penetrationMultiplier: 0.72, decalType: "wood" },
  "castle/terracotta_roof": { footstepClass: "brick", penetrationMultiplier: 0.48, decalType: "stone" },
  "castle/crimson_banner": { footstepClass: "wood", penetrationMultiplier: 0.95, decalType: "wood" },
  "castle/stained_glass": { footstepClass: "ice", penetrationMultiplier: 0.88, decalType: "ice" },
  "castle/water_basin": { footstepClass: "ice", penetrationMultiplier: 0.95, decalType: "ice" },
  "castle/gold_relic": { footstepClass: "metal", penetrationMultiplier: 0.4, decalType: "metal" },
  "castle/moss_stone": { footstepClass: "sandstone", penetrationMultiplier: 0.26, decalType: "stone" },
};

export function getSurfacePhysicsMeta(materialId: string): SurfacePhysicsMeta {
  return (
    SURFACE_PHYSICS_CATALOG[materialId] ?? {
      footstepClass: "concrete",
      penetrationMultiplier: 0.35,
      decalType: "stone",
    }
  );
}
