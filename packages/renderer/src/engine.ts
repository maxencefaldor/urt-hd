import * as THREE from "three";
import { MeshBasicNodeMaterial, PMREMGenerator, WebGPURenderer } from "three/webgpu";
import { color, mix, normalWorld, smoothstep } from "three/tsl";
import {
  MaterialRegistry,
  type EnvironmentLightingPreset,
} from "@urt-hd/material-system";
import { buildArenaScene, type ArenaDefinitionDto, type BuiltArenaScene } from "./arenaBuilder.js";
import { FpsCameraRig } from "./cameraRig.js";

export interface RenderEngineOptions {
  canvas: HTMLCanvasElement;
  registry: MaterialRegistry;
  baseFov?: number;
}

/**
 * Production Three.js WebGPU rendering engine with automatic WebGL2 fallback,
 * procedural HDR-like PMREM IBL environment lighting, crisp directional shadows,
 * and live synchronization with `MaterialRegistry` Texture Pack hot-swaps.
 */
export class RenderEngine {
  readonly renderer: WebGPURenderer;
  readonly scene: THREE.Scene;
  readonly cameraRig: FpsCameraRig;
  readonly registry: MaterialRegistry;

  private sunLight: THREE.DirectionalLight;
  private hemiLight: THREE.HemisphereLight;
  private fillLight: THREE.DirectionalLight;
  private skyMesh: THREE.Mesh;
  private pmrem: PMREMGenerator | null = null;
  private envRenderTarget: THREE.RenderTarget | null = null;
  private arenaScene: BuiltArenaScene | null = null;
  private unsubscribePack: (() => void) | null = null;
  private backendLabel = "WebGPU";
  private initialized = false;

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
    this.sunLight.shadow.bias = -0.0005;
    this.sunLight.shadow.normalBias = 0.03;
    this.scene.add(this.sunLight);

    // Hemisphere ambient sky/ground bounce
    this.hemiLight = new THREE.HemisphereLight("#c7dcf2", "#4f4a43", 0.95);
    this.scene.add(this.hemiLight);

    // Subtle cool opposite rim fill for crisp tactical silhouettes
    this.fillLight = new THREE.DirectionalLight("#90b8e8", 0.65);
    this.fillLight.position.set(-40, 28, -32);
    this.scene.add(this.fillLight);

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

  loadArena(arena: ArenaDefinitionDto): void {
    if (this.arenaScene) {
      this.scene.remove(this.arenaScene.group);
      this.arenaScene.dispose();
    }
    this.arenaScene = buildArenaScene(arena, this.registry);
    this.scene.add(this.arenaScene.group);
  }

  applyLightingPreset(preset: EnvironmentLightingPreset): void {
    this.sunLight.color.set(preset.sunColor);
    this.sunLight.intensity = preset.sunIntensity;
    this.sunLight.position
      .set(preset.sunDirection[0], preset.sunDirection[1], preset.sunDirection[2])
      .normalize()
      .multiplyScalar(72);

    this.hemiLight.color.set(preset.skyHorizon);
    this.hemiLight.groundColor.set(preset.groundBounce);
    this.hemiLight.intensity = preset.hemiIntensity;

    this.scene.fog = new THREE.FogExp2(preset.fogColor, preset.fogDensity);
    this.renderer.toneMappingExposure = preset.exposure;

    // Rebuild sky dome gradient material
    const oldSkyMat = this.skyMesh.material as THREE.Material;
    this.skyMesh.material = this.buildSkyMaterial(preset);
    oldSkyMat.dispose();

    // Synthesize matching PMREM IBL reflections for realistic PBR metals, wet puddles & ice
    if (this.pmrem) {
      const envScene = new THREE.Scene();
      const envSphere = new THREE.Mesh(
        new THREE.SphereGeometry(20, 24, 16),
        this.buildSkyMaterial(preset),
      );
      envScene.add(envSphere);

      // Add a bright sun disk inside the PMREM env so glossy puddles & steel catch sharp highlights
      const sunDisk = new THREE.Mesh(
        new THREE.SphereGeometry(2.2, 16, 12),
        new THREE.MeshBasicMaterial({ color: new THREE.Color(preset.sunColor).multiplyScalar(4.0) }),
      );
      sunDisk.position
        .set(preset.sunDirection[0], preset.sunDirection[1], preset.sunDirection[2])
        .normalize()
        .multiplyScalar(17);
      envScene.add(sunDisk);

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
    // Keep sky dome centered on camera so horizon is always infinitely far
    this.skyMesh.position.copy(this.cameraRig.camera.position);
    this.renderer.render(this.scene, this.cameraRig.camera);
  }

  dispose(): void {
    this.unsubscribePack?.();
    this.arenaScene?.dispose();
    this.envRenderTarget?.dispose();
    this.pmrem?.dispose();
    this.skyMesh.geometry.dispose();
    (this.skyMesh.material as THREE.Material).dispose();
    this.renderer.dispose();
  }

  private createSkyDome(preset: EnvironmentLightingPreset): THREE.Mesh {
    const geo = new THREE.SphereGeometry(220, 32, 20);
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
