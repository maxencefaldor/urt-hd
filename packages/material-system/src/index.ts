export {
  BrowserImageTextureLoader,
  type BrowserImageLoaderOptions,
} from "./browserImageLoader.js";
export {
  Ktx2ExternalTextureLoader,
  type Ktx2LoaderOptions,
} from "./ktx2Loader.js";
export { BUILTIN_TEXTURE_PACKS } from "./packs.js";
export { generateProceduralPbrSet, type GeneratedPbrTextureSet } from "./proceduralPbr.js";
export {
  MaterialRegistry,
  type ExternalTextureLoader,
  type MaterialUpgradeListener,
  type PackChangeListener,
} from "./registry.js";
export {
  buildModularTslMaterial,
  createSharedLayerUniforms,
  type SharedLayerUniforms,
  type TslMaterialOptions,
  type TslMaterialTextures,
} from "./tslMaterialFactory.js";
export {
  SURFACE_PHYSICS_CATALOG,
  getSurfacePhysicsMeta,
  type EnvironmentLightingPreset,
  type ExternalPbrSources,
  type FootstepClass,
  type MaterialLayerModifiers,
  type MaterialSlotDefinition,
  type ProceduralPattern,
  type ProceduralPbrSpec,
  type QualityTier,
  type SemanticMaterialId,
  type SurfacePhysicsMeta,
  type TexturePackManifest,
} from "./types.js";
