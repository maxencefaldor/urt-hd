import * as THREE from "three";
import type { ExternalTextureLoader } from "./registry.js";

export interface BrowserImageLoaderOptions {
  /** Anisotropic filtering level applied to loaded PBR textures (default: 8). */
  anisotropy?: number;
  /** Optional cross-origin attribute passed to `THREE.TextureLoader` (default: `"anonymous"`). */
  crossOrigin?: string;
}

/**
 * Zero-boilerplate browser image PBR texture loader powered by `THREE.TextureLoader`.
 * Automatically attached by `MaterialRegistry` when `typeof window !== "undefined"` so
 * Poly Haven CC0 photogrammetry maps (`diff.jpg`, `nor_gl.jpg`, `arm.jpg`) stream in
 * automatically with proper tiling, mipmapping, anisotropic filtering, and color spaces:
 *  - Albedo (`isSrgb = true`)  -> `THREE.SRGBColorSpace`
 *  - Normal / ORM (`false`)    -> `THREE.NoColorSpace` (linear data)
 *
 * Deduplicates concurrent/repeat network fetches per URL at the decoded-image level while
 * returning an independent `THREE.Texture` per call so per-slot GPU disposal is always safe.
 */
export class BrowserImageTextureLoader implements ExternalTextureLoader {
  private readonly loader: THREE.TextureLoader;
  private readonly anisotropy: number;
  private readonly imageCache = new Map<string, Promise<unknown>>();

  constructor(options: BrowserImageLoaderOptions = {}) {
    this.loader = new THREE.TextureLoader();
    this.loader.setCrossOrigin(options.crossOrigin ?? "anonymous");
    this.anisotropy = options.anisotropy ?? 8;
  }

  async load(url: string, isSrgb: boolean): Promise<THREE.Texture> {
    let imagePromise = this.imageCache.get(url);
    if (!imagePromise) {
      imagePromise = this.loader
        .loadAsync(url)
        .then((loadedTex) => loadedTex.image as unknown)
        .catch((err) => {
          this.imageCache.delete(url);
          throw err;
        });
      this.imageCache.set(url, imagePromise);
    }

    const image = await imagePromise;
    const tex = new THREE.Texture(image as TexImageSource);
    tex.wrapS = THREE.RepeatWrapping;
    tex.wrapT = THREE.RepeatWrapping;
    tex.colorSpace = isSrgb ? THREE.SRGBColorSpace : THREE.NoColorSpace;
    tex.anisotropy = this.anisotropy;
    tex.generateMipmaps = true;
    tex.minFilter = THREE.LinearMipmapLinearFilter;
    tex.magFilter = THREE.LinearFilter;
    tex.needsUpdate = true;
    return tex;
  }

  /** Clears the in-memory decoded image cache (already-created GPU textures remain unaffected). */
  clearCache(): void {
    this.imageCache.clear();
  }
}
