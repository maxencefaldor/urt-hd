import * as THREE from "three";
import type { MeshStandardNodeMaterial } from "three/webgpu";
import { BUILTIN_TEXTURE_PACKS } from "./packs.js";
import { generateProceduralPbrSet } from "./proceduralPbr.js";
import {
  buildModularTslMaterial,
  createSharedLayerUniforms,
  type SharedLayerUniforms,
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
  material: MeshStandardNodeMaterial;
  textures: THREE.Texture[];
}

export type PackChangeListener = (pack: TexturePackManifest) => void;

/**
 * Central modular PBR Material Registry.
 * - Resolves SemanticMaterialIds ("concrete/urban_wall") -> compiled WebGPU/TSL NodeMaterials.
 * - Tracks every scene mesh bound to each semantic slot so swapping Texture Packs or
 *   Quality Tiers updates the entire arena instantaneously with zero page reload and clean VRAM disposal.
 * - Supports external KTX2 / PNG / WebP loaders alongside procedural high-res PBR packs.
 */
export class MaterialRegistry {
  private packs = new Map<string, TexturePackManifest>();
  private activePack: TexturePackManifest;
  private qualityTier: QualityTier;
  private modifiers: MaterialLayerModifiers;
  private uniforms: SharedLayerUniforms;

  private compiledSlots = new Map<string, CompiledSlotEntry>();
  private boundMeshes = new Map<string, Set<THREE.Mesh>>();
  private listeners = new Set<PackChangeListener>();
  private externalLoader?: ExternalTextureLoader;

  constructor(initialPackId = "urban-tactical-pbr", qualityTier: QualityTier = "high") {
    for (const pack of BUILTIN_TEXTURE_PACKS) {
      this.packs.set(pack.id, pack);
    }
    const found = this.packs.get(initialPackId) ?? BUILTIN_TEXTURE_PACKS[0]!;
    this.activePack = found;
    this.qualityTier = qualityTier;
    this.modifiers = { ...found.defaultModifiers };
    this.uniforms = createSharedLayerUniforms(this.modifiers);
  }

  /** Attach an optional KTX2/Basis Universal or CDN texture loader for external texture packs. */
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

  /** Resolves a semantic material ID and binds the mesh for automatic future pack hot-swaps. */
  bindMesh(mesh: THREE.Mesh, materialId: SemanticMaterialId): MeshStandardNodeMaterial {
    const mat = this.getMaterial(materialId);
    mesh.material = mat;
    let set = this.boundMeshes.get(materialId);
    if (!set) {
      set = new Set();
      this.boundMeshes.set(materialId, set);
    }
    set.add(mesh);
    return mat;
  }

  /** Returns (or lazily synthesizes) the live TSL NodeMaterial for a semantic slot. */
  getMaterial(materialId: SemanticMaterialId): MeshStandardNodeMaterial {
    const existing = this.compiledSlots.get(materialId);
    if (existing) {
      return existing.material;
    }

    const slot = this.resolveSlotDefinition(materialId);
    const entry = this.compileSlotSync(slot);
    this.compiledSlots.set(materialId, entry);

    // If the pack specifies external KTX2/WebP URLs and an external loader is attached, stream them in
    if (slot.external && this.externalLoader) {
      void this.upgradeSlotWithExternalTextures(materialId, slot);
    }

    return entry.material;
  }

  /** Hot-swaps the active Texture Pack across all bound arena meshes with clean GPU memory disposal. */
  applyPack(packId: string, applyDefaultModifiers = true): TexturePackManifest {
    const nextPack = this.packs.get(packId);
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
    for (const entry of this.compiledSlots.values()) {
      entry.material.dispose();
      for (const tex of entry.textures) {
        tex.dispose();
      }
    }
    this.compiledSlots.clear();
    this.boundMeshes.clear();
    this.listeners.clear();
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

  private compileSlotSync(slot: MaterialSlotDefinition): CompiledSlotEntry {
    const generated = generateProceduralPbrSet(slot.procedural, this.qualityTier);
    const material = buildModularTslMaterial(slot, generated, this.uniforms);
    return {
      material,
      textures: [generated.albedo, generated.normal, generated.orm],
    };
  }

  private async upgradeSlotWithExternalTextures(
    materialId: string,
    slot: MaterialSlotDefinition,
  ): Promise<void> {
    if (!slot.external || !this.externalLoader) return;
    const targetPackId = this.activePack.id;
    try {
      const generated = generateProceduralPbrSet(slot.procedural, this.qualityTier);
      const [albedo, normal, orm] = await Promise.all([
        this.externalLoader.load(slot.external.albedoUrl, true),
        slot.external.normalUrl
          ? this.externalLoader.load(slot.external.normalUrl, false)
          : Promise.resolve(generated.normal),
        slot.external.ormUrl
          ? this.externalLoader.load(slot.external.ormUrl, false)
          : Promise.resolve(generated.orm),
      ]);
      // Guard against pack swap during async download
      if (this.activePack.id !== targetPackId) {
        albedo.dispose();
        normal.dispose();
        orm.dispose();
        generated.albedo.dispose();
        return;
      }
      const upgradedMat = buildModularTslMaterial(slot, { albedo, normal, orm }, this.uniforms);
      const old = this.compiledSlots.get(materialId);
      this.compiledSlots.set(materialId, {
        material: upgradedMat,
        textures: [albedo, normal, orm],
      });
      const meshes = this.boundMeshes.get(materialId);
      if (meshes) {
        for (const m of meshes) {
          m.material = upgradedMat;
        }
      }
      if (old) {
        old.material.dispose();
        for (const t of old.textures) t.dispose();
      }
    } catch {
      // Gracefully keep procedural PBR fallback if external CDN asset is unreachable
    }
  }

  private rebuildAllBoundMaterials(): void {
    const oldEntries = Array.from(this.compiledSlots.values());
    this.compiledSlots.clear();

    for (const [materialId, meshes] of this.boundMeshes.entries()) {
      const freshMat = this.getMaterial(materialId);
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
