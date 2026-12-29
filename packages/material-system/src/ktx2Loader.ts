import * as THREE from "three";
import type { WebGPURenderer } from "three/webgpu";
import { KTX2Loader } from "three/addons/loaders/KTX2Loader.js";
import type { ExternalTextureLoader } from "./registry.js";

export interface Ktx2LoaderOptions {
  /**
   * Path or CDN URL prefix containing `basis_transcoder.js` and `basis_transcoder.wasm`.
   * Defaults to `"/basis/"`.
   */
  transcoderPath?: string;
  /** Number of Web Workers allocated for parallel Basis Universal transcoding (default: 4). */
  workerLimit?: number;
  /** Optional initialized Three.js WebGPU/WebGL renderer to immediately run `detectSupport()`. */
  renderer?: THREE.WebGLRenderer | WebGPURenderer;
  /** Anisotropic filtering level applied to loaded PBR textures (default: 8). */
  anisotropy?: number;
  /**
   * If true (default), non-`.ktx2` URLs (`.webp`, `.png`, `.jpg`) automatically load via
   * `THREE.TextureLoader`, allowing studio packs to mix Basis KTX2 and standard image assets.
   */
  fallbackToImageLoader?: boolean;
}

/**
 * Production-ready GPU-compressed KTX2 / Basis Universal texture loader implementing
 * `ExternalTextureLoader` for `MaterialRegistry`.
 *
 * Drop 2K/4K `.ktx2` albedo/normal/ORM textures into any `TexturePackManifest` `external` slot
 * and attach this loader once after `renderer.init()`:
 * ```ts
 * const ktx2 = new Ktx2ExternalTextureLoader({
 *   transcoderPath: "/basis/",
 *   renderer: engine.renderer,
 * });
 * registry.setExternalLoader(ktx2);
 * ```
 */
export class Ktx2ExternalTextureLoader implements ExternalTextureLoader {
  private readonly ktx2: KTX2Loader;
  private readonly fallbackLoader: THREE.TextureLoader;
  private readonly anisotropy: number;
  private readonly fallbackToImageLoader: boolean;
  private supportDetected = false;

  constructor(options: Ktx2LoaderOptions = {}) {
    this.ktx2 = new KTX2Loader();
    this.ktx2.setTranscoderPath(options.transcoderPath ?? "/basis/");
    this.ktx2.setWorkerLimit(options.workerLimit ?? 4);

    this.fallbackLoader = new THREE.TextureLoader();
    this.anisotropy = options.anisotropy ?? 8;
    this.fallbackToImageLoader = options.fallbackToImageLoader ?? true;

    if (options.renderer) {
      this.detectSupport(options.renderer);
    }
  }

  /**
   * Detects GPU compressed texture capabilities (BC7, ASTC, ETC2, etc.) from an initialized
   * `WebGPURenderer` or `WebGLRenderer`. Must be called before loading `.ktx2` textures.
   */
  detectSupport(renderer: THREE.WebGLRenderer | WebGPURenderer): this {
    this.ktx2.detectSupport(renderer);
    this.supportDetected = true;
    return this;
  }

  /** Updates the Basis Universal WASM transcoder directory path. */
  setTranscoderPath(path: string): this {
    this.ktx2.setTranscoderPath(path);
    return this;
  }

  /** Returns true once `detectSupport()` has configured hardware format targets. */
  isSupportDetected(): boolean {
    return this.supportDetected;
  }

  async load(url: string, isSrgb: boolean): Promise<THREE.Texture> {
    const cleanUrl = url.split(/[?#]/)[0]?.toLowerCase() ?? "";
    const isKtx2 = cleanUrl.endsWith(".ktx2") || cleanUrl.endsWith(".ktx");

    let tex: THREE.Texture;
    if (isKtx2) {
      if (!this.supportDetected) {
        throw new Error(
          `Ktx2ExternalTextureLoader: call detectSupport(renderer) before loading "${url}"`,
        );
      }
      tex = await this.ktx2.loadAsync(url);
    } else if (this.fallbackToImageLoader) {
      tex = await this.fallbackLoader.loadAsync(url);
    } else {
      throw new Error(
        `Ktx2ExternalTextureLoader: unsupported non-KTX2 URL "${url}" with fallback disabled`,
      );
    }

    tex.wrapS = THREE.RepeatWrapping;
    tex.wrapT = THREE.RepeatWrapping;
    tex.colorSpace = isSrgb ? THREE.SRGBColorSpace : THREE.NoColorSpace;
    tex.anisotropy = this.anisotropy;
    tex.needsUpdate = true;
    return tex;
  }

  /** Cleanly terminates Basis Universal Web Workers. */
  dispose(): void {
    this.ktx2.dispose();
  }
}
