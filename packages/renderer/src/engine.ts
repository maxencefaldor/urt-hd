import * as THREE from "three";
import { RGBELoader } from "three/addons/loaders/RGBELoader.js";
import { MeshBasicNodeMaterial, PMREMGenerator, WebGPURenderer } from "three/webgpu";
import { color, mix, normalWorld, smoothstep } from "three/tsl";
import {
  MaterialRegistry,
  type EnvironmentLightingPreset,
} from "@urt-hd/material-system";

export type LightingPresetWithHdri = EnvironmentLightingPreset & {
  /** Optional Poly Haven / CC0 equirectangular `.hdr` skybox & IBL environment map URL. */
  hdriUrl?: string;
};
import {
  buildArenaScene,
  buildBspArenaScene,
  type ArenaDefinitionDto,
  type BuildBspArenaOptions,
  type BuiltArenaScene,
  type LoadedBspMapDto,
} from "./arenaBuilder.js";
import { FpsCameraRig } from "./cameraRig.js";
import { CharacterManager } from "./characterRenderer.js";
import { CombatVfxManager } from "./combatVfx.js";
import { simToRenderPos } from "./coords.js";
import { WeaponViewmodelRig } from "./viewmodel.js";

export interface RenderEngineOptions {
  canvas: HTMLCanvasElement;
  registry: MaterialRegistry;
  baseFov?: number;
}

/**
 * Production Three.js WebGPU rendering engine with automatic WebGL2 fallback,
 * procedural HDR-like PMREM IBL environment lighting, crisp directional shadows,
 * live synchronization with `MaterialRegistry` Texture Pack hot-swaps,
 * first-person procedural PBR weapon viewmodels, articulated tactical operators,
 * and pooled combat VFX (tracers, bullet decals, projectiles & volumetric smoke).
 */
export class RenderEngine {
  readonly renderer: WebGPURenderer;
  readonly scene: THREE.Scene;
  readonly cameraRig: FpsCameraRig;
  readonly registry: MaterialRegistry;
  readonly viewmodel: WeaponViewmodelRig;
  readonly characters: CharacterManager;
  readonly vfx: CombatVfxManager;

  private sunLight: THREE.DirectionalLight;
  private hemiLight: THREE.HemisphereLight;
  private fillLight: THREE.DirectionalLight;
  private bounceLight: THREE.DirectionalLight;
  private skyMesh: THREE.Mesh;
  private pmrem: PMREMGenerator | null = null;
  private envRenderTarget: THREE.RenderTarget | null = null;
  private rgbeLoader: RGBELoader | null = null;
  private hdriBackgroundTexture: THREE.DataTexture | null = null;
  private activeHdriUrl: string | null = null;
  private hdriLoadGen = 0;
  private disposed = false;
  private arenaScene: BuiltArenaScene | null = null;
  private unsubscribePack: (() => void) | null = null;
  private backendLabel = "WebGPU";
  private initialized = false;
  private startTimeMs = typeof performance !== "undefined" ? performance.now() : Date.now();
  private lastSyncedTacGoggles = -1;
  private baseFogColor = new THREE.Color("#b8cde3");
  private readonly nvgFogColor = new THREE.Color("#0c2e22");
  private readonly sunDirection = new THREE.Vector3(0.55, 0.78, 0.35).normalize();
  private sunDistance = 72;
  private followCameraShadow = false;
  private readonly shadowAnchor = new THREE.Vector3(0, 0, 0);
  private readonly _boundsSize = new THREE.Vector3();
  private readonly _boundsCenter = new THREE.Vector3();

  constructor(opts: RenderEngineOptions) {
    this.registry = opts.registry;
    this.renderer = new WebGPURenderer({
      canvas: opts.canvas,
      antialias: true,
      powerPreference: "high-performance",
    });
    this.renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    this.renderer.toneMapping = THREE.ACESFilmicToneMapping;
    this.renderer.toneMappingExposure = 1.08;
    this.renderer.shadowMap.enabled = true;
    this.renderer.shadowMap.type = THREE.PCFShadowMap;

    this.scene = new THREE.Scene();

    const width = Math.max(1, opts.canvas.clientWidth || window.innerWidth);
    const height = Math.max(1, opts.canvas.clientHeight || window.innerHeight);
    this.renderer.setSize(width, height, false);

    this.cameraRig = new FpsCameraRig(width / height, opts.baseFov ?? 100);
    // Add camera to scene so the attached First-Person WeaponViewmodelRig renders!
    this.scene.add(this.cameraRig.camera);

    // Phase 2 Combat Rendering Subsystems
    this.viewmodel = new WeaponViewmodelRig(this.cameraRig.camera, "lr300");
    this.characters = new CharacterManager(this.scene);
    this.vfx = new CombatVfxManager(this.scene);

    // Primary directional sunlight with high-res shadow frustum covering the calibration yard
    this.sunLight = new THREE.DirectionalLight("#fff4e2", 3.0);
    this.sunLight.castShadow = true;
    this.sunLight.shadow.mapSize.set(2048, 2048);
    this.sunLight.shadow.camera.near = 2;
    this.sunLight.shadow.camera.far = 160;
    const d = 52;
    this.sunLight.shadow.camera.left = -d;
    this.sunLight.shadow.camera.right = d;
    this.sunLight.shadow.camera.top = d;
    this.sunLight.shadow.camera.bottom = -d;
    this.sunLight.shadow.bias = -0.00045;
    this.sunLight.shadow.normalBias = 0.028;
    this.scene.add(this.sunLight);
    this.scene.add(this.sunLight.target);

    // Hemisphere ambient sky/ground bounce
    this.hemiLight = new THREE.HemisphereLight("#c7dcf2", "#4f4a43", 0.95);
    this.scene.add(this.hemiLight);

    // Cool opposite sky rim fill for crisp architectural & tactical silhouettes
    this.fillLight = new THREE.DirectionalLight("#90b8e8", 0.68);
    this.fillLight.position.set(-40, 28, -32);
    this.scene.add(this.fillLight);

    // Subtle warm opposing travertine bounce light so shadowed castle interiors & vaults stay richly readable
    this.bounceLight = new THREE.DirectionalLight("#b89c7a", 0.42);
    this.bounceLight.position.set(-28, -12, 34);
    this.scene.add(this.bounceLight);

    // Procedural TSL Sky Dome (works natively on WebGPU + WebGL2)
    this.skyMesh = this.createSkyDome(this.registry.getActiveLighting());
    this.scene.add(this.skyMesh);
  }

  async init(): Promise<string> {
    if (this.initialized) return this.backendLabel;
    await this.renderer.init();
    this.initialized = true;

    const backend = (this.renderer as unknown as { backend?: { isWebGPUBackend?: boolean } })
      .backend;
    this.backendLabel = backend?.isWebGPUBackend ? "WebGPU" : "WebGL2";

    this.pmrem = new PMREMGenerator(this.renderer);
    this.applyLightingPreset(this.registry.getActiveLighting());

    this.unsubscribePack = this.registry.onPackChange((pack) => {
      this.applyLightingPreset(pack.lighting);
    });

    return this.backendLabel;
  }

  getBackendLabel(): string {
    return this.backendLabel;
  }

  /**
   * Synchronizes UrT Tactical Goggles (0..1) simultaneously across all world TSL materials,
   * character thermal highlights, first-person weapon viewmodel, and distance fog.
   */
  setTacGoggles(amount: number): void {
    const clamped = Math.max(0, Math.min(1, amount));
    this.registry.setTacGoggles(clamped);
    this.syncTacGogglesState(clamped);
  }

  loadArena(arena: ArenaDefinitionDto): void {
    if (this.arenaScene) {
      this.scene.remove(this.arenaScene.group);
      this.arenaScene.dispose();
    }
    this.vfx.clearAll();
    this.arenaScene = buildArenaScene(arena, this.registry);
    this.scene.add(this.arenaScene.group);
    this.configureShadowFrustumForArena(this.arenaScene.bounds, false);
  }

  /**
   * Loads a compiled Quake III / Urban Terror IBSP v46 map (`LoadedBspMapDto`) directly into
   * the WebGPU scene with dynamic shadow-frustum sizing and full MaterialRegistry hot-swap support.
   */
  loadBspMap(bsp: LoadedBspMapDto, options?: BuildBspArenaOptions): void {
    if (this.arenaScene) {
      this.scene.remove(this.arenaScene.group);
      this.arenaScene.dispose();
    }
    this.vfx.clearAll();
    this.arenaScene = buildBspArenaScene(bsp, this.registry, options);
    this.scene.add(this.arenaScene.group);
    const spawnFocus = simToRenderPos(bsp.spawn_pos.x, bsp.spawn_pos.y, bsp.spawn_pos.z);
    this.configureShadowFrustumForArena(this.arenaScene.bounds, true, spawnFocus);
  }

  /** Toggles visibility of subtle glowing cyan teleporter portal markers on BSP maps. */
  setTeleportersVisible(visible: boolean): void {
    if (this.arenaScene?.teleporterGroup) {
      this.arenaScene.teleporterGroup.visible = visible;
    }
  }

  applyLightingPreset(preset: LightingPresetWithHdri): void {
    this.sunLight.color.set(preset.sunColor);
    this.sunLight.intensity = preset.sunIntensity;
    this.sunDirection
      .set(preset.sunDirection[0], preset.sunDirection[1], preset.sunDirection[2])
      .normalize();
    this.updateSunLightPlacement();

    this.hemiLight.color.set(preset.skyHorizon);
    this.hemiLight.groundColor.set(preset.groundBounce);
    this.hemiLight.intensity = preset.hemiIntensity;

    // Orient cool sky fill opposite sun azimuth and warm architectural ground bounce to keep interiors readable
    const skyFillColor = new THREE.Color(preset.skyTop).lerp(new THREE.Color(preset.skyHorizon), 0.55);
    this.fillLight.color.copy(skyFillColor);
    this.fillLight.intensity = Math.max(0.45, preset.hemiIntensity * 0.62);
    this.fillLight.position.set(
      -this.sunDirection.x * 48,
      Math.max(18, this.sunDirection.y * 36),
      -this.sunDirection.z * 48,
    );

    const warmBounceColor = new THREE.Color(preset.groundBounce).lerp(
      new THREE.Color(preset.sunColor),
      0.38,
    );
    this.bounceLight.color.copy(warmBounceColor);
    this.bounceLight.intensity = Math.max(0.28, preset.hemiIntensity * 0.38);
    this.bounceLight.position.set(
      -this.sunDirection.x * 32 + this.sunDirection.z * 18,
      10,
      -this.sunDirection.z * 32 - this.sunDirection.x * 18,
    );

    this.baseFogColor.set(preset.fogColor);
    const fog = new THREE.FogExp2(preset.fogColor, preset.fogDensity);
    const tac = this.registry.getModifiers().tacGoggles;
    if (tac > 0.001) {
      fog.color.lerp(this.nvgFogColor, tac * 0.85);
    }
    this.scene.fog = fog;
    this.renderer.toneMappingExposure = preset.exposure;

    // Rebuild procedural TSL sky dome gradient material (used directly or as instant 0ms fallback while HDRI streams)
    const oldSkyMat = this.skyMesh.material as THREE.Material;
    this.skyMesh.material = this.buildSkyMaterial(preset);
    oldSkyMat.dispose();

    const nextHdriUrl = preset.hdriUrl?.trim() || null;

    // Fast path: requested HDRI skybox is already active on GPU
    if (nextHdriUrl && nextHdriUrl === this.activeHdriUrl && this.hdriBackgroundTexture) {
      this.scene.background = this.hdriBackgroundTexture;
      this.skyMesh.visible = false;
      return;
    }

    // Cancel any in-flight HDRI fetch and release prior photographic HDRI texture if switching away
    const loadGen = ++this.hdriLoadGen;
    if (this.hdriBackgroundTexture) {
      if (this.scene.background === this.hdriBackgroundTexture) {
        this.scene.background = null;
      }
      this.hdriBackgroundTexture.dispose();
      this.hdriBackgroundTexture = null;
      this.activeHdriUrl = null;
    }
    this.skyMesh.visible = true;

    // Instant 0ms fallback: synthesize procedural PMREM IBL immediately so first frames look rich
    this.applyProceduralPmrem(preset);

    // If preset defines a real equirectangular `.hdr` skybox (e.g. Poly Haven CC0), stream it in via RGBELoader
    if (nextHdriUrl) {
      void this.loadHdriEnvironment(nextHdriUrl, loadGen);
    }
  }

  private applyProceduralPmrem(preset: EnvironmentLightingPreset): void {
    if (!this.pmrem) return;
    const envScene = new THREE.Scene();
    const envSphere = new THREE.Mesh(
      new THREE.SphereGeometry(20, 24, 16),
      this.buildSkyMaterial(preset),
    );
    envScene.add(envSphere);

    // Add a bright sun disk & warm bounce glow inside PMREM so polished marble, water & gold gleam
    const sunDisk = new THREE.Mesh(
      new THREE.SphereGeometry(2.4, 16, 12),
      new THREE.MeshBasicMaterial({ color: new THREE.Color(preset.sunColor).multiplyScalar(4.4) }),
    );
    sunDisk.position
      .set(preset.sunDirection[0], preset.sunDirection[1], preset.sunDirection[2])
      .normalize()
      .multiplyScalar(17);
    envScene.add(sunDisk);

    const horizonHalo = new THREE.Mesh(
      new THREE.SphereGeometry(5.5, 16, 12),
      new THREE.MeshBasicMaterial({ color: new THREE.Color(preset.skyHorizon).multiplyScalar(1.35) }),
    );
    horizonHalo.position
      .set(preset.sunDirection[0], Math.max(0.12, preset.sunDirection[1] * 0.35), preset.sunDirection[2])
      .normalize()
      .multiplyScalar(17.5);
    envScene.add(horizonHalo);

    const nextEnv = this.pmrem.fromScene(envScene, 0.04);
    if (this.envRenderTarget) {
      this.envRenderTarget.dispose();
    }
    this.envRenderTarget = nextEnv;
    this.scene.environment = nextEnv.texture;

    envSphere.geometry.dispose();
    (envSphere.material as THREE.Material).dispose();
    sunDisk.geometry.dispose();
    (sunDisk.material as THREE.Material).dispose();
    horizonHalo.geometry.dispose();
    (horizonHalo.material as THREE.Material).dispose();
  }

  private async loadHdriEnvironment(hdriUrl: string, loadGen: number): Promise<void> {
    if (!this.rgbeLoader) {
      this.rgbeLoader = new RGBELoader();
      this.rgbeLoader.setDataType(THREE.HalfFloatType);
    }

    try {
      const hdrTex = await this.rgbeLoader.loadAsync(hdriUrl);
      if (this.disposed || loadGen !== this.hdriLoadGen) {
        hdrTex.dispose();
        return;
      }

      hdrTex.mapping = THREE.EquirectangularReflectionMapping;
      hdrTex.minFilter = THREE.LinearFilter;
      hdrTex.magFilter = THREE.LinearFilter;
      hdrTex.needsUpdate = true;

      if (this.pmrem) {
        const nextEnv = this.pmrem.fromEquirectangular(hdrTex);
        if (this.envRenderTarget) {
          this.envRenderTarget.dispose();
        }
        this.envRenderTarget = nextEnv;
        this.scene.environment = nextEnv.texture;
      } else {
        this.scene.environment = hdrTex;
      }

      this.hdriBackgroundTexture = hdrTex;
      this.activeHdriUrl = hdriUrl;
      this.scene.background = hdrTex;
      this.skyMesh.visible = false;

      // Sync current Tac Goggles sky dimming if NVG is already active
      const tac = this.registry.getModifiers().tacGoggles;
      this.scene.backgroundIntensity = THREE.MathUtils.lerp(1.0, 0.25, tac);
    } catch {
      // Keep procedural TSL sky dome + PMREM fallback gracefully if HDRI URL is unreachable
    }
  }

  resize(width: number, height: number): void {
    const w = Math.max(1, width);
    const h = Math.max(1, height);
    this.renderer.setSize(w, h, false);
    this.cameraRig.resize(w, h);
  }

  render(): void {
    if (!this.initialized) return;

    // Advance live TSL material shaders (fountain water ripples, gold shimmer) & dynamic arena props
    // (flickering castle braziers, pulsing crystals, rotating golden UrT Relic, swaying banners)
    const nowSec =
      ((typeof performance !== "undefined" ? performance.now() : Date.now()) - this.startTimeMs) *
      0.001;
    this.registry.updateTime(nowSec);
    this.arenaScene?.update?.(nowSec);

    // Keep Tac Goggles synced even if modified directly via registry.setModifiers()
    const tac = this.registry.getModifiers().tacGoggles;
    if (Math.abs(tac - this.lastSyncedTacGoggles) > 1e-4) {
      this.syncTacGogglesState(tac);
    }

    // Keep health bars and volumetric smoke puffs camera-aligned
    this.characters.orientBillboards(this.cameraRig.camera);
    this.vfx.orientBillboards(this.cameraRig.camera);

    // On large multi-hall BSP jump maps, recenter the directional shadow frustum when the
    // player traverses > 16m (or teleports across rooms), quantized to 4m to eliminate shimmer.
    if (this.followCameraShadow) {
      const camPos = this.cameraRig.camera.position;
      const dx = camPos.x - this.shadowAnchor.x;
      const dy = camPos.y - this.shadowAnchor.y;
      const dz = camPos.z - this.shadowAnchor.z;
      if (dx * dx + dy * dy + dz * dz > 16 * 16) {
        this.shadowAnchor.set(
          Math.round(camPos.x / 4) * 4,
          Math.round(camPos.y / 4) * 4,
          Math.round(camPos.z / 4) * 4,
        );
        this.updateSunLightPlacement();
      }
    }

    // Keep sky dome centered on camera so horizon is always infinitely far
    this.skyMesh.position.copy(this.cameraRig.camera.position);
    this.renderer.render(this.scene, this.cameraRig.camera);
  }

  dispose(): void {
    this.disposed = true;
    this.hdriLoadGen++;
    this.unsubscribePack?.();
    this.viewmodel.dispose();
    this.characters.dispose();
    this.vfx.dispose();
    this.arenaScene?.dispose();
    if (this.hdriBackgroundTexture) {
      if (this.scene.background === this.hdriBackgroundTexture) {
        this.scene.background = null;
      }
      this.hdriBackgroundTexture.dispose();
      this.hdriBackgroundTexture = null;
      this.activeHdriUrl = null;
    }
    this.scene.environment = null;
    this.envRenderTarget?.dispose();
    this.pmrem?.dispose();
    this.skyMesh.geometry.dispose();
    (this.skyMesh.material as THREE.Material).dispose();
    this.renderer.dispose();
  }

  private syncTacGogglesState(amount: number): void {
    this.lastSyncedTacGoggles = amount;
    this.characters.setTacGoggles(amount);
    this.viewmodel.setTacGoggles(amount);
    this.scene.backgroundIntensity = THREE.MathUtils.lerp(1.0, 0.25, amount);
    if (this.scene.fog instanceof THREE.FogExp2) {
      this.scene.fog.color.copy(this.baseFogColor).lerp(this.nvgFogColor, amount * 0.85);
    }
  }

  private configureShadowFrustumForArena(
    bounds: THREE.Box3 | undefined,
    isBsp: boolean,
    initialFocus?: THREE.Vector3,
  ): void {
    const shadowCam = this.sunLight.shadow.camera;

    if (!isBsp) {
      let halfExtent = 52;
      let farPlane = 160;
      this.sunDistance = 72;
      this.followCameraShadow = false;
      this.shadowAnchor.set(0, 0, 0);

      if (bounds && !bounds.isEmpty()) {
        bounds.getSize(this._boundsSize);
        const maxSpan = Math.max(this._boundsSize.x, this._boundsSize.y, this._boundsSize.z);
        if (maxSpan > 104) {
          halfExtent = Math.min(120, Math.ceil(maxSpan * 0.56));
          this.sunDistance = Math.max(72, Math.ceil(maxSpan * 0.85));
          farPlane = Math.ceil(this.sunDistance * 2 + maxSpan * 0.6);
          bounds.getCenter(this.shadowAnchor);
        }
      }

      shadowCam.left = -halfExtent;
      shadowCam.right = halfExtent;
      shadowCam.top = halfExtent;
      shadowCam.bottom = -halfExtent;
      shadowCam.near = 2;
      shadowCam.far = farPlane;
      this.sunLight.shadow.bias = -0.00045;
      this.sunLight.shadow.normalBias = 0.028;
      shadowCam.updateProjectionMatrix();
      this.updateSunLightPlacement();
      return;
    }

    let halfExtent = 128;
    let nearPlane = 4;
    let farPlane = 640;
    this.sunDistance = 240;
    this.followCameraShadow = true;

    if (bounds && !bounds.isEmpty()) {
      bounds.getSize(this._boundsSize);
      bounds.getCenter(this._boundsCenter);
      const maxSpan = Math.max(this._boundsSize.x, this._boundsSize.y, this._boundsSize.z);
      const verticalSpan = this._boundsSize.y;

      if (maxSpan <= 260) {
        // Medium BSP map: cover the entire map statically in a single crisp frustum.
        halfExtent = Math.max(64, Math.ceil(maxSpan * 0.58));
        this.sunDistance = Math.max(120, Math.ceil(maxSpan * 0.85));
        nearPlane = 2;
        farPlane = Math.ceil(this.sunDistance * 2 + maxSpan * 0.75);
        this.followCameraShadow = false;
        this.shadowAnchor.copy(this._boundsCenter);
      } else {
        // Large multi-hall BSP jump map (e.g. ut42_bstjumps_u2 spanning 300-900m):
        // keep a high-resolution 260m shadow volume centered on the player's current hall.
        halfExtent = 130;
        this.sunDistance = Math.min(340, Math.max(180, Math.ceil(verticalSpan * 0.9 + halfExtent * 0.5)));
        nearPlane = 4;
        farPlane = Math.ceil(this.sunDistance * 2 + verticalSpan + halfExtent);
        this.followCameraShadow = true;
        this.shadowAnchor.copy(initialFocus ?? this._boundsCenter);
      }
    } else if (initialFocus) {
      this.shadowAnchor.copy(initialFocus);
    }

    shadowCam.left = -halfExtent;
    shadowCam.right = halfExtent;
    shadowCam.top = halfExtent;
    shadowCam.bottom = -halfExtent;
    shadowCam.near = nearPlane;
    shadowCam.far = farPlane;
    this.sunLight.shadow.bias = -0.0006;
    this.sunLight.shadow.normalBias = 0.05;
    shadowCam.updateProjectionMatrix();
    this.updateSunLightPlacement();
  }

  private updateSunLightPlacement(): void {
    this.sunLight.target.position.copy(this.shadowAnchor);
    this.sunLight.position
      .copy(this.shadowAnchor)
      .addScaledVector(this.sunDirection, this.sunDistance);
    this.sunLight.target.updateMatrixWorld();
  }

  private createSkyDome(preset: EnvironmentLightingPreset): THREE.Mesh {
    const geo = new THREE.SphereGeometry(750, 32, 20);
    const mat = this.buildSkyMaterial(preset);
    const mesh = new THREE.Mesh(geo, mat);
    mesh.frustumCulled = false;
    return mesh;
  }

  private buildSkyMaterial(preset: EnvironmentLightingPreset): MeshBasicNodeMaterial {
    const mat = new MeshBasicNodeMaterial();
    mat.side = THREE.BackSide;
    mat.depthWrite = false;
    mat.fog = false;

    // For a BackSide sphere, normalWorld points inward; negate Y so zenith = +1
    const up = normalWorld.y.negate();
    const skyMix = smoothstep(-0.05, 0.55, up);
    const groundMix = smoothstep(-0.45, 0.02, up);

    const lower = mix(color(preset.groundBounce), color(preset.skyHorizon), groundMix);
    mat.colorNode = mix(lower, color(preset.skyTop), skyMix);
    return mat;
  }
}
