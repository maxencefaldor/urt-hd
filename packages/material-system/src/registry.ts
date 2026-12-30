import * as THREE from "three";
import type { MeshStandardNodeMaterial } from "three/webgpu";
import { BrowserImageTextureLoader } from "./browserImageLoader.js";
import { BUILTIN_TEXTURE_PACKS } from "./packs.js";
import { generateProceduralPbrSet } from "./proceduralPbr.js";
import {
  buildModularTslMaterial,
  createSharedLayerUniforms,
  type SharedLayerUniforms,
  type TslMaterialOptions,
} from "./tslMaterialFactory.js";
import type {
  EnvironmentLightingPreset,
  MaterialLayerModifiers,
  MaterialSlotDefinition,
  QualityTier,
  SemanticMaterialId,
  TexturePackManifest,
} from "./types.js";

export interface ExternalTextureLoader {
  load(url: string, isSrgb: boolean): Promise<THREE.Texture>;
}

interface CompiledSlotEntry {
  materialId: string;
  material: MeshStandardNodeMaterial;
  textures: THREE.Texture[];
  options?: TslMaterialOptions;
}

export type PackChangeListener = (pack: TexturePackManifest) => void;

export type MaterialUpgradeListener = (
  materialId: string,
  material: MeshStandardNodeMaterial,
  slotKey: string,
) => void;

/**
 * Legacy pack ID aliases so older map catalogs / saved preferences resolve seamlessly
 * to our streamlined 3-pack photogrammetry lineup without throwing on hot-swap.
 */
const LEGACY_PACK_ALIASES: Record<string, string> = {
  "citadel-royal-pbr": "photoreal-pbr",
  "urban-tactical-pbr": "photoreal-pbr",
  "desert-abbey-pbr": "photoreal-pbr",
};

function makeSlotKey(materialId: string, options?: TslMaterialOptions): string {
  if (!options?.lightMap) return materialId;
  const intensity = options.lightMapIntensity ?? 1.0;
  return `${materialId}::lm:${options.lightMap.uuid}:${intensity}`;
}

/**
 * Central modular PBR Material Registry.
 * - Resolves SemanticMaterialIds ("concrete/urban_wall") -> compiled WebGPU/TSL NodeMaterials.
 * - Automatically attaches `BrowserImageTextureLoader` in browser environments so Poly Haven
 *   CC0 photogrammetry PBR maps stream in with zero extra boilerplate.
 * - Tracks every scene mesh bound to each semantic slot (and optional BSP baked lightmap) so
 *   swapping Texture Packs or Quality Tiers updates the entire arena instantaneously with clean
 *   VRAM disposal.
 */
export class MaterialRegistry {
  private packs = new Map<string, TexturePackManifest>();
  private activePack: TexturePackManifest;
  private qualityTier: QualityTier;
  private modifiers: MaterialLayerModifiers;
  private uniforms: SharedLayerUniforms;

  private compiledSlots = new Map<string, CompiledSlotEntry>();
  private boundMeshes = new Map<string, Set<THREE.Mesh>>();
  private slotMetadata = new Map<string, { materialId: string; options?: TslMaterialOptions }>();
  private listeners = new Set<PackChangeListener>();
  private upgradeListeners = new Set<MaterialUpgradeListener>();
  private externalLoader?: ExternalTextureLoader;
  private generation = 0;

  constructor(initialPackId = "photoreal-pbr", qualityTier: QualityTier = "high") {
    for (const pack of BUILTIN_TEXTURE_PACKS) {
      this.packs.set(pack.id, pack);
    }
    const resolvedId = this.resolvePackId(initialPackId);
    const found = this.packs.get(resolvedId) ?? BUILTIN_TEXTURE_PACKS[0]!;
    this.activePack = found;
    this.qualityTier = qualityTier;
    this.modifiers = { ...found.defaultModifiers };
    this.uniforms = createSharedLayerUniforms(this.modifiers);

    // Auto-attach browser image loader so real Poly Haven CC0 photogrammetry PBR maps
    // stream automatically whenever a pack defines `external` channels.
    if (typeof window !== "undefined") {
      this.externalLoader = new BrowserImageTextureLoader({ anisotropy: 8 });
    }
  }

  /** Attach a custom external texture loader (e.g. `Ktx2ExternalTextureLoader` for Basis KTX2). */
  setExternalLoader(loader: ExternalTextureLoader): void {
    this.externalLoader = loader;
  }

  registerPack(manifest: TexturePackManifest): void {
    this.packs.set(manifest.id, manifest);
  }

  listPacks(): TexturePackManifest[] {
    return Array.from(this.packs.values());
  }

  getActivePack(): TexturePackManifest {
    return this.activePack;
  }

  getActiveLighting(): EnvironmentLightingPreset {
    return this.activePack.lighting;
  }

  getQualityTier(): QualityTier {
    return this.qualityTier;
  }

  getModifiers(): MaterialLayerModifiers {
    return { ...this.modifiers };
  }

  /** Live-updates TSL surface layer uniforms across every material in the scene (0 shader recompiles). */
  setModifiers(partial: Partial<MaterialLayerModifiers>): MaterialLayerModifiers {
    this.modifiers = { ...this.modifiers, ...partial };
    this.uniforms.wetness.value = this.modifiers.wetness;
    this.uniforms.grime.value = this.modifiers.grime;
    this.uniforms.macroVariation.value = this.modifiers.macroVariation;
    this.uniforms.normalStrength.value = this.modifiers.normalStrength;
    this.uniforms.tacGoggles.value = this.modifiers.tacGoggles;
    return this.getModifiers();
  }

  /** Convenience toggle/blend for UrT Tactical Goggles (0..1) with zero shader recompiles. */
  setTacGoggles(amount: number): void {
    const clamped = Math.max(0, Math.min(1, amount));
    if (this.modifiers.tacGoggles === clamped) return;
    this.modifiers.tacGoggles = clamped;
    this.uniforms.tacGoggles.value = clamped;
  }

  /** Updates the shared TSL time uniform (seconds) for animated materials (e.g. fountain water ripples). */
  updateTime(elapsedSec: number): void {
    this.uniforms.time.value = elapsedSec;
  }

  /** Returns the current shared TSL animation timestamp (seconds). */
  getTime(): number {
    return this.uniforms.time.value;
  }

  onPackChange(listener: PackChangeListener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  /**
   * Subscribes to async external PBR texture upgrades (e.g. Poly Haven 1K maps finishing decode)
   * so consumers such as BSP lightmap cloners can re-attach lightmaps immediately without waiting.
   */
  onMaterialUpgraded(listener: MaterialUpgradeListener): () => void {
    this.upgradeListeners.add(listener);
    return () => this.upgradeListeners.delete(listener);
  }

  /**
   * Resolves a semantic material ID and binds the mesh for automatic future pack hot-swaps
   * and async photogrammetry texture upgrades. Optionally binds a baked BSP lightmap (`uv1`).
   */
  bindMesh(
    mesh: THREE.Mesh,
    materialId: SemanticMaterialId,
    options?: TslMaterialOptions,
  ): MeshStandardNodeMaterial {
    const slotKey = makeSlotKey(materialId, options);
    const mat = this.getMaterial(materialId, options);
    mesh.material = mat;
    let set = this.boundMeshes.get(slotKey);
    if (!set) {
      set = new Set();
      this.boundMeshes.set(slotKey, set);
    }
    set.add(mesh);
    if (!this.slotMetadata.has(slotKey)) {
      this.slotMetadata.set(slotKey, { materialId, options });
    }
    return mat;
  }

  /** Returns (or lazily compiles) the live TSL NodeMaterial for a semantic slot. */
  getMaterial(
    materialId: SemanticMaterialId,
    options?: TslMaterialOptions,
  ): MeshStandardNodeMaterial {
    const slotKey = makeSlotKey(materialId, options);
    const existing = this.compiledSlots.get(slotKey);
    if (existing) {
      return existing.material;
    }

    const slot = this.resolveSlotDefinition(materialId);
    const entry = this.compileSlotSync(materialId, slot, options);
    this.compiledSlots.set(slotKey, entry);

    // Stream real scanned photogrammetry textures asynchronously onto the GPU when configured
    if (slot.external && this.externalLoader) {
      void this.upgradeSlotWithExternalTextures(slotKey, materialId, slot, options);
    }

    return entry.material;
  }

  /** Hot-swaps the active Texture Pack across all bound arena meshes with clean GPU memory disposal. */
  applyPack(packId: string, applyDefaultModifiers = true): TexturePackManifest {
    const resolvedId = this.resolvePackId(packId);
    const nextPack = this.packs.get(resolvedId);
    if (!nextPack) {
      throw new Error(`Unknown texture pack: ${packId}`);
    }
    this.activePack = nextPack;
    if (applyDefaultModifiers) {
      // Preserve active Tac Goggles state across hot texture-pack swaps
      const currentTac = this.modifiers.tacGoggles;
      this.setModifiers({ ...nextPack.defaultModifiers, tacGoggles: currentTac });
    }
    this.rebuildAllBoundMaterials();
    for (const listener of this.listeners) {
      listener(nextPack);
    }
    return nextPack;
  }

  /** Switches procedural/streaming texture resolution tier cleanly at runtime. */
  setQualityTier(tier: QualityTier): void {
    if (this.qualityTier === tier) return;
    this.qualityTier = tier;
    this.rebuildAllBoundMaterials();
  }

  dispose(): void {
    this.generation += 1;
    for (const entry of this.compiledSlots.values()) {
      entry.material.dispose();
      for (const tex of entry.textures) {
        tex.dispose();
      }
    }
    this.compiledSlots.clear();
    this.boundMeshes.clear();
    this.slotMetadata.clear();
    this.listeners.clear();
    this.upgradeListeners.clear();
  }

  private resolvePackId(packId: string): string {
    if (this.packs.has(packId)) return packId;
    return LEGACY_PACK_ALIASES[packId] ?? packId;
  }

  private resolveSlotDefinition(materialId: string): MaterialSlotDefinition {
    const direct = this.activePack.materials[materialId];
    if (direct) return direct;
    const fallback = this.activePack.materials["concrete/urban_wall"];
    if (fallback) return fallback;
    const first = Object.values(this.activePack.materials)[0];
    if (!first) {
      throw new Error(`Texture pack "${this.activePack.id}" defines no materials`);
    }
    return first;
  }

  private compileSlotSync(
    materialId: string,
    slot: MaterialSlotDefinition,
    options?: TslMaterialOptions,
  ): CompiledSlotEntry {
    // Use a fast low-res instant placeholder when external photogrammetry maps will stream right in
    const synthTier: QualityTier = slot.external && this.externalLoader ? "low" : this.qualityTier;
    const generated = generateProceduralPbrSet(slot.procedural, synthTier);
    const material = buildModularTslMaterial(slot, generated, this.uniforms, options);
    return {
      materialId,
      material,
      textures: [generated.albedo, generated.normal, generated.orm],
      options,
    };
  }

  private async upgradeSlotWithExternalTextures(
    slotKey: string,
    materialId: string,
    slot: MaterialSlotDefinition,
    options?: TslMaterialOptions,
  ): Promise<void> {
    if (!slot.external || !this.externalLoader) return;
    const targetGeneration = this.generation;
    const targetPackId = this.activePack.id;
    const needsFallback = !slot.external.normalUrl || !slot.external.ormUrl;

    try {
      const [albedo, loadedNormal, loadedOrm] = await Promise.all([
        this.externalLoader.load(slot.external.albedoUrl, true),
        slot.external.normalUrl
          ? this.externalLoader.load(slot.external.normalUrl, false)
          : Promise.resolve(null),
        slot.external.ormUrl
          ? this.externalLoader.load(slot.external.ormUrl, false)
          : Promise.resolve(null),
      ]);

      // Guard against pack swap, quality tier rebuild, or registry disposal during async fetch
      if (this.generation !== targetGeneration || this.activePack.id !== targetPackId) {
        albedo.dispose();
        loadedNormal?.dispose();
        loadedOrm?.dispose();
        return;
      }

      let normal = loadedNormal;
      let orm = loadedOrm;
      if (needsFallback && (!normal || !orm)) {
        const fallback = generateProceduralPbrSet(slot.procedural, this.qualityTier);
        fallback.albedo.dispose();
        if (normal) {
          fallback.normal.dispose();
        } else {
          normal = fallback.normal;
        }
        if (orm) {
          fallback.orm.dispose();
        } else {
          orm = fallback.orm;
        }
      }

      const upgradedMat = buildModularTslMaterial(
        slot,
        { albedo, normal: normal!, orm: orm! },
        this.uniforms,
        options,
      );

      const old = this.compiledSlots.get(slotKey);
      // Preserve direct `mat.lightMap` assignment if caller attached one after bindMesh()
      if (!options?.lightMap && old?.material.lightMap) {
        upgradedMat.lightMap = old.material.lightMap;
        upgradedMat.lightMapIntensity = old.material.lightMapIntensity;
      }

      this.compiledSlots.set(slotKey, {
        materialId,
        material: upgradedMat,
        textures: [albedo, normal!, orm!],
        options,
      });

      const meshes = this.boundMeshes.get(slotKey);
      if (meshes) {
        for (const m of meshes) {
          m.material = upgradedMat;
        }
      }
      for (const listener of this.upgradeListeners) {
        listener(materialId, upgradedMat, slotKey);
      }
      if (old) {
        old.material.dispose();
        for (const t of old.textures) t.dispose();
      }
    } catch {
      // Gracefully keep procedural PBR fallback if external asset cannot be fetched
    }
  }

  private rebuildAllBoundMaterials(): void {
    this.generation += 1;
    const oldEntries = Array.from(this.compiledSlots.values());
    this.compiledSlots.clear();

    for (const [slotKey, meshes] of this.boundMeshes.entries()) {
      const meta = this.slotMetadata.get(slotKey);
      const materialId = meta?.materialId ?? slotKey;
      const freshMat = this.getMaterial(materialId, meta?.options);
      for (const mesh of meshes) {
        mesh.material = freshMat;
      }
    }

    for (const old of oldEntries) {
      old.material.dispose();
      for (const tex of old.textures) {
        tex.dispose();
      }
    }
  }
}
