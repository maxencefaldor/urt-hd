export {
  buildArenaScene,
  buildBspArenaScene,
  type ArenaBrushDto,
  type ArenaBrushShape,
  type ArenaDefinitionDto,
  type ArenaLandmarkDto,
  type ArenaLandmarkKind,
  type ArenaPointLightDto,
  type ArenaPointLightKind,
  type BspAabbDto,
  type BspLiquidVolumeDto,
  type BspLoadStatsDto,
  type BspMaterialMeshDto,
  type BspSpawnPointDto,
  type BspTeleporterDto,
  type BspTriggerHurtDto,
  type BuildBspArenaOptions,
  type BuiltArenaScene,
  type LoadedBspMapDto,
} from "./arenaBuilder.js";
export { FpsCameraRig, type CameraPoseSample } from "./cameraRig.js";
export {
  CharacterManager,
  type CharacterSnapshot,
  type CharacterTeam,
} from "./characterRenderer.js";
export {
  CombatVfxManager,
  type DecalSurfaceKind,
  type ImpactOptions,
  type ImpactSurfaceKind,
  type ProjectileKind,
  type ProjectileSnapshot,
  type SmokeCloudSnapshot,
  type TracerOptions,
} from "./combatVfx.js";
export {
  QU_PER_METER,
  QU_TO_METERS,
  applySimCameraOrientation,
  simToRenderDir,
  simToRenderPos,
  type SimVec3,
} from "./coords.js";
export {
  RenderEngine,
  type LightingPresetWithHdri,
  type RenderEngineOptions,
  type UnderwaterLiquidKind,
} from "./engine.js";
export {
  WeaponViewmodelRig,
  normalizeWeaponId,
  type ViewmodelUpdateState,
  type WeaponId,
} from "./viewmodel.js";
