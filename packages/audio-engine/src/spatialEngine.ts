import { createTacticalNoiseBank, type TacticalNoiseBank } from "./noiseBuffers.js";
import { TacticalSynthesizer } from "./synthesizer.js";
import {
  DEFAULT_AUDIO_SETTINGS,
  type AudioEngineState,
  type AudioSettings,
  type AudioVec3,
  type FootstepSurface,
  type SpatialSoundOptions,
  type TacticalAudioEngineOptions,
  type WallJumpChainIndex,
  type WeaponAudioArchetype,
} from "./types.js";

/** Exact scale bridge matching @urt-hd/renderer: 32 Quake Units = 1.0 meter. */
const QU_TO_METERS = 1.0 / 32.0;

const AUTO_UNLOCK_EVENTS: readonly (keyof WindowEventMap)[] = [
  "pointerdown",
  "touchstart",
  "keydown",
  "click",
];

interface WindowWithWebkitAudio extends Window {
  AudioContext?: typeof AudioContext;
  webkitAudioContext?: typeof AudioContext;
}

function clamp(value: number, min: number, max: number): number {
  if (!Number.isFinite(value)) return min;
  return value < min ? min : value > max ? max : value;
}

/**
 * Converts a Quake III / Urban Terror Z-up simulation position (in QU)
 * into right-handed Y-up meters for Web Audio 3D spatialization.
 */
export function simPositionToAudioVec3(
  xQu: number,
  yQu: number,
  zQu: number,
  out: AudioVec3 = { x: 0, y: 0, z: 0 },
): AudioVec3 {
  out.x = xQu * QU_TO_METERS;
  out.y = zQu * QU_TO_METERS;
  out.z = -yQu * QU_TO_METERS;
  return out;
}

interface RoutedDestination {
  node: AudioNode;
  reverbSend: AudioNode | null;
  spatialized: boolean;
  onEnded?: () => void;
}

/**
 * Production-grade, zero-dependency Web Audio API 3D Spatial Tactical Audio Engine
 * built for Urban Terror HD.
 *
 * Features:
 * - Lazy `AudioContext` creation & user-gesture unlock (iOS Safari + Chrome autoplay compliant)
 * - Master `DynamicsCompressorNode` brickwall-style limiter preventing clipping during heavy combat
 * - Shared subtle urban slapback convolver bus for outdoor ballistic authenticity
 * - Full HRTF 3D spatialization (`PannerNode`) & `AudioListener` orientation sync (Y-up & UrT Sim pose)
 * - Pre-baked reusable noise buffers & zero-GC continuous movement foley (powerslide & wind rush)
 */
export class TacticalAudioEngine {
  private settings: AudioSettings;
  private readonly enableUrbanReverb: boolean;

  private ctx: AudioContext | null = null;
  private noiseBank: TacticalNoiseBank | null = null;
  private synth: TacticalSynthesizer | null = null;

  private sfxGain: GainNode | null = null;
  private masterGain: GainNode | null = null;
  private limiter: DynamicsCompressorNode | null = null;
  private reverbSend: GainNode | null = null;
  private reverbConvolver: ConvolverNode | null = null;
  private reverbWetGain: GainNode | null = null;

  private autoUnlockAttached = false;
  private disposed = false;

  // Cached listener pose in Y-up meters so orientation syncs immediately upon lazy unlock
  private readonly listenerPos: AudioVec3 = { x: 0, y: 1.7, z: 0 };
  private readonly listenerFwd: AudioVec3 = { x: 1, y: 0, z: 0 };
  private readonly listenerUp: AudioVec3 = { x: 0, y: 1, z: 0 };

  constructor(options: TacticalAudioEngineOptions = {}) {
    this.settings = {
      masterVolume: clamp(
        options.settings?.masterVolume ?? DEFAULT_AUDIO_SETTINGS.masterVolume,
        0,
        1,
      ),
      sfxVolume: clamp(
        options.settings?.sfxVolume ?? DEFAULT_AUDIO_SETTINGS.sfxVolume,
        0,
        1,
      ),
      muted: options.settings?.muted ?? DEFAULT_AUDIO_SETTINGS.muted,
    };
    this.enableUrbanReverb = options.enableUrbanReverb ?? true;

    if (options.autoUnlock !== false) {
      this.attachAutoUnlockListeners();
    }
  }

  // ───────────────────────────────────────────────────────────────────────────
  // Lifecycle & Autoplay Unlock
  // ───────────────────────────────────────────────────────────────────────────

  /** Current lifecycle state of the Web Audio context. */
  getState(): AudioEngineState {
    if (this.disposed) return "closed";
    if (!this.ctx) return "uninitialized";
    if (this.ctx.state === "running") return "running";
    if (this.ctx.state === "closed") return "closed";
    return "suspended";
  }

  /** True when the underlying `AudioContext` is initialized and actively rendering audio. */
  isUnlocked(): boolean {
    return !this.disposed && this.ctx !== null && this.ctx.state === "running";
  }

  /**
   * Lazily initializes and unlocks the Web Audio context.
   * Safe to call multiple times or directly inside pointer/key/touch handlers on mobile Safari & Chrome.
   */
  async unlock(): Promise<boolean> {
    if (this.disposed) return false;
    const ctx = this.ensureContext();
    if (!ctx) return false;

    if (ctx.state === "running") {
      this.detachAutoUnlockListeners();
      return true;
    }

    try {
      // Silent 1-sample playback trick guarantees iOS Safari WebKit audio unlock inside gesture
      if (this.noiseBank) {
        const silent = ctx.createBufferSource();
        silent.buffer = this.noiseBank.silentUnlockBuffer;
        silent.connect(ctx.destination);
        silent.start(0);
      }
      await ctx.resume();
    } catch {
      return false;
    }

    const running = (ctx.state as AudioContextState) === "running";
    if (running) {
      this.detachAutoUnlockListeners();
      this.applyListenerPoseToContext();
      this.applyMixGains(true);
    }
    return running;
  }

  /** Temporarily suspends audio rendering (e.g. when tab is hidden or game is paused). */
  async suspend(): Promise<void> {
    if (this.disposed || !this.ctx || this.ctx.state !== "running") return;
    // Silence continuous loops smoothly before suspending
    this.synth?.updatePowerslide(false, 0);
    this.synth?.updateWindRush(0);
    try {
      await this.ctx.suspend();
    } catch {
      // Ignore browser state race
    }
  }

  /** Resumes a previously suspended AudioContext. */
  async resume(): Promise<boolean> {
    return this.unlock();
  }

  /**
   * Cleanly tears down all continuous voices, DSP nodes, DOM unlock listeners, and closes the AudioContext.
   */
  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.detachAutoUnlockListeners();

    this.synth?.dispose();
    this.synth = null;

    this.safeDisconnect(this.reverbSend);
    this.safeDisconnect(this.reverbConvolver);
    this.safeDisconnect(this.reverbWetGain);
    this.safeDisconnect(this.sfxGain);
    this.safeDisconnect(this.masterGain);
    this.safeDisconnect(this.limiter);

    this.reverbSend = null;
    this.reverbConvolver = null;
    this.reverbWetGain = null;
    this.sfxGain = null;
    this.masterGain = null;
    this.limiter = null;
    this.noiseBank = null;

    if (this.ctx) {
      const closing = this.ctx;
      this.ctx = null;
      if (closing.state !== "closed") {
        closing.close().catch(() => {});
      }
    }
  }

  // ───────────────────────────────────────────────────────────────────────────
  // Mix Controls (Volume & Mute)
  // ───────────────────────────────────────────────────────────────────────────

  getSettings(): AudioSettings {
    return { ...this.settings };
  }

  updateSettings(partial: Partial<AudioSettings>): AudioSettings {
    if (partial.masterVolume !== undefined) {
      this.settings.masterVolume = clamp(partial.masterVolume, 0, 1);
    }
    if (partial.sfxVolume !== undefined) {
      this.settings.sfxVolume = clamp(partial.sfxVolume, 0, 1);
    }
    if (partial.muted !== undefined) {
      this.settings.muted = Boolean(partial.muted);
    }
    this.applyMixGains(false);
    return this.getSettings();
  }

  setMasterVolume(volume: number): void {
    this.settings.masterVolume = clamp(volume, 0, 1);
    this.applyMixGains(false);
  }

  setSfxVolume(volume: number): void {
    this.settings.sfxVolume = clamp(volume, 0, 1);
    this.applyMixGains(false);
  }

  setMuted(muted: boolean): void {
    this.settings.muted = Boolean(muted);
    this.applyMixGains(false);
  }

  toggleMute(): boolean {
    this.settings.muted = !this.settings.muted;
    this.applyMixGains(false);
    return this.settings.muted;
  }

  // ───────────────────────────────────────────────────────────────────────────
  // 3D Listener Orientation Sync
  // ───────────────────────────────────────────────────────────────────────────

  /**
   * Synchronizes the Web Audio 3D `AudioListener` position and orientation
   * in standard right-handed Y-up meters (matching Three.js world space).
   */
  updateListener(
    position: Readonly<AudioVec3>,
    forward: Readonly<AudioVec3>,
    up: Readonly<AudioVec3> = { x: 0, y: 1, z: 0 },
  ): void {
    if (this.disposed) return;

    this.listenerPos.x = Number.isFinite(position.x) ? position.x : 0;
    this.listenerPos.y = Number.isFinite(position.y) ? position.y : 0;
    this.listenerPos.z = Number.isFinite(position.z) ? position.z : 0;

    const fwdLen = Math.hypot(forward.x, forward.y, forward.z);
    if (fwdLen > 1e-6) {
      this.listenerFwd.x = forward.x / fwdLen;
      this.listenerFwd.y = forward.y / fwdLen;
      this.listenerFwd.z = forward.z / fwdLen;
    }

    const upLen = Math.hypot(up.x, up.y, up.z);
    if (upLen > 1e-6) {
      this.listenerUp.x = up.x / upLen;
      this.listenerUp.y = up.y / upLen;
      this.listenerUp.z = up.z / upLen;
    }

    this.applyListenerPoseToContext();
  }

  /**
   * Zero-allocation convenience method syncing the Web Audio 3D listener directly from
   * UrT HD's Quake III Z-up simulation coordinates (`xQu, yQu, zQu` in QU, `yaw/pitch/roll` in radians).
   */
  updateListenerFromSimPose(
    xQu: number,
    yQu: number,
    zQu: number,
    yaw: number,
    pitch: number,
    roll = 0,
  ): void {
    if (this.disposed) return;

    this.listenerPos.x = Number.isFinite(xQu) ? xQu * QU_TO_METERS : 0;
    this.listenerPos.y = Number.isFinite(zQu) ? zQu * QU_TO_METERS : 0;
    this.listenerPos.z = Number.isFinite(yQu) ? -yQu * QU_TO_METERS : 0;

    const sy = Math.sin(yaw);
    const cy = Math.cos(yaw);
    const sp = Math.sin(pitch);
    const cp = Math.cos(pitch);

    // Matches @urt-hd/renderer coords.ts: Sim (+X fwd, +Y left, +Z up) -> Y-up (+X fwd, +Y up, -Z left)
    const fx = cp * cy;
    const fy = sp;
    const fz = -cp * sy;

    // Right vector in Y-up space: (sy, 0, cy)
    const rx0 = sy;
    const rz0 = cy;

    // Right-handed up0 = right0 x forward
    const ux0 = -rz0 * fy;
    const uy0 = rz0 * fx - rx0 * fz;
    const uz0 = rx0 * fy;

    this.listenerFwd.x = fx;
    this.listenerFwd.y = fy;
    this.listenerFwd.z = fz;

    if (Math.abs(roll) > 1e-5) {
      const cr = Math.cos(roll);
      const sr = Math.sin(roll);
      this.listenerUp.x = ux0 * cr - rx0 * sr;
      this.listenerUp.y = uy0 * cr;
      this.listenerUp.z = uz0 * cr - rz0 * sr;
    } else {
      this.listenerUp.x = ux0;
      this.listenerUp.y = uy0;
      this.listenerUp.z = uz0;
    }

    this.applyListenerPoseToContext();
  }

  // ───────────────────────────────────────────────────────────────────────────
  // Footsteps & Movement Foley
  // ───────────────────────────────────────────────────────────────────────────

  playFootstep(
    surface: FootstepSurface,
    intensity = 1.0,
    spatial?: SpatialSoundOptions,
  ): void {
    const synth = this.getReadySynthesizer();
    if (!synth) return;
    const route = this.resolveRoute(spatial, 2.5, 42, 1.35);
    synth.playFootstep(surface, intensity, route.node, route.onEnded);
  }

  playJump(spatial?: SpatialSoundOptions): void {
    const synth = this.getReadySynthesizer();
    if (!synth) return;
    const route = this.resolveRoute(spatial, 2.0, 28, 1.4);
    synth.playJump(route.node, route.onEnded);
  }

  playWallJump(chainIndex: WallJumpChainIndex, spatial?: SpatialSoundOptions): void {
    const synth = this.getReadySynthesizer();
    if (!synth) return;
    const route = this.resolveRoute(spatial, 3.0, 45, 1.25);
    synth.playWallJump(chainIndex, route.node, route.onEnded);
  }

  playLand(
    impactSpeed: number,
    surface: FootstepSurface,
    spatial?: SpatialSoundOptions,
  ): void {
    const synth = this.getReadySynthesizer();
    if (!synth) return;
    const route = this.resolveRoute(spatial, 3.0, 48, 1.3);
    synth.playLand(impactSpeed, surface, route.node, route.onEnded);
  }

  playLedgeGrab(spatial?: SpatialSoundOptions): void {
    const synth = this.getReadySynthesizer();
    if (!synth) return;
    const route = this.resolveRoute(spatial, 2.0, 26, 1.4);
    synth.playLedgeGrab(route.node, route.onEnded);
  }

  /**
   * Frame-updated zero-GC powerslide friction loop.
   * @param active True while the player is powersliding on ground.
   * @param speed Current horizontal speed in Quake/UrT Units Per Second (UPS).
   */
  updatePowerslide(active: boolean, speed: number): void {
    const synth = this.getReadySynthesizer();
    if (!synth) return;
    synth.updatePowerslide(active, speed);
  }

  /**
   * Frame-updated zero-GC high-speed wind rush loop (smoothly fades in above 360 UPS).
   * @param horizontalSpeed Current horizontal speed in UPS.
   */
  updateWindRush(horizontalSpeed: number): void {
    const synth = this.getReadySynthesizer();
    if (!synth) return;
    synth.updateWindRush(horizontalSpeed);
  }

  // ───────────────────────────────────────────────────────────────────────────
  // Weapon & Combat Audio
  // ───────────────────────────────────────────────────────────────────────────

  playWeaponFire(
    archetype: WeaponAudioArchetype,
    silenced = false,
    spatial?: SpatialSoundOptions,
  ): void {
    const synth = this.getReadySynthesizer();
    if (!synth) return;
    const isQuiet = silenced || archetype === "silenced" || archetype === "knife";
    const route = this.resolveRoute(
      spatial,
      isQuiet ? 3.5 : 8.5,
      isQuiet ? 38 : 160,
      isQuiet ? 1.5 : 0.9,
    );
    synth.playWeaponFire(
      archetype,
      silenced,
      route.node,
      route.reverbSend,
      route.onEnded,
    );
  }

  playDryFire(spatial?: SpatialSoundOptions): void {
    const synth = this.getReadySynthesizer();
    if (!synth) return;
    const route = this.resolveRoute(spatial, 1.5, 18, 1.6);
    synth.playDryFire(route.node, route.onEnded);
  }

  playReload(spatial?: SpatialSoundOptions): void {
    const synth = this.getReadySynthesizer();
    if (!synth) return;
    const route = this.resolveRoute(spatial, 2.0, 24, 1.5);
    synth.playReload(route.node, route.onEnded);
  }

  playWeaponSwitch(spatial?: SpatialSoundOptions): void {
    const synth = this.getReadySynthesizer();
    if (!synth) return;
    const route = this.resolveRoute(spatial, 1.8, 20, 1.5);
    synth.playWeaponSwitch(route.node, route.onEnded);
  }

  /** Plays crisp competitive hit-marker tick / metallic headshot dink (always non-spatialized). */
  playHitMarker(headshot: boolean, kill: boolean): void {
    const synth = this.getReadySynthesizer();
    if (!synth || !this.sfxGain) return;
    synth.playHitMarker(headshot, kill, this.sfxGain);
  }

  playExplosion(distanceMeters: number, spatial?: SpatialSoundOptions): void {
    const synth = this.getReadySynthesizer();
    if (!synth) return;
    const resolvedDist = this.resolveDistanceMeters(distanceMeters, spatial?.position);
    const route = this.resolveRoute(spatial, 12.0, 240, 0.85);
    synth.playExplosion(
      resolvedDist,
      route.node,
      route.reverbSend,
      route.spatialized,
      route.onEnded,
    );
  }

  playSmokeHiss(distanceMeters: number, spatial?: SpatialSoundOptions): void {
    const synth = this.getReadySynthesizer();
    if (!synth) return;
    const resolvedDist = this.resolveDistanceMeters(distanceMeters, spatial?.position);
    const route = this.resolveRoute(spatial, 4.5, 75, 1.2);
    synth.playSmokeHiss(resolvedDist, route.node, route.spatialized, route.onEnded);
  }

  playGrenadeBounce(spatial?: SpatialSoundOptions): void {
    const synth = this.getReadySynthesizer();
    if (!synth) return;
    const route = this.resolveRoute(spatial, 3.0, 48, 1.35);
    synth.playGrenadeBounce(route.node, route.onEnded);
  }

  playBandage(spatial?: SpatialSoundOptions): void {
    const synth = this.getReadySynthesizer();
    if (!synth) return;
    const route = this.resolveRoute(spatial, 1.8, 18, 1.6);
    synth.playBandage(route.node, route.onEnded);
  }

  /** Plays local player trauma feedback & optional UrT bleeding heartbeat cue (non-spatialized). */
  playDamageHurt(bleeding: boolean): void {
    const synth = this.getReadySynthesizer();
    if (!synth || !this.sfxGain) return;
    synth.playDamageHurt(bleeding, this.sfxGain);
  }

  // ───────────────────────────────────────────────────────────────────────────
  // Internal Graph & Spatial Plumbing
  // ───────────────────────────────────────────────────────────────────────────

  private ensureContext(): AudioContext | null {
    if (this.disposed) return null;
    if (this.ctx) return this.ctx;
    if (typeof window === "undefined") return null;

    const win = window as WindowWithWebkitAudio;
    const AudioCtxCtor = globalThis.AudioContext ?? win.AudioContext ?? win.webkitAudioContext;
    if (!AudioCtxCtor) return null;

    let created: AudioContext;
    try {
      created = new AudioCtxCtor({ latencyHint: "interactive" });
    } catch {
      try {
        created = new AudioCtxCtor();
      } catch {
        return null;
      }
    }

    this.ctx = created;
    this.buildMasterGraph(created);
    return created;
  }

  private buildMasterGraph(ctx: AudioContext): void {
    this.noiseBank = createTacticalNoiseBank(ctx);

    // Master brickwall-style limiter prevents harsh clipping during HE blasts + LMG bursts
    const limiter = ctx.createDynamicsCompressor();
    limiter.threshold.setValueAtTime(-8, ctx.currentTime);
    limiter.knee.setValueAtTime(10, ctx.currentTime);
    limiter.ratio.setValueAtTime(12, ctx.currentTime);
    limiter.attack.setValueAtTime(0.002, ctx.currentTime);
    limiter.release.setValueAtTime(0.12, ctx.currentTime);
    limiter.connect(ctx.destination);
    this.limiter = limiter;

    const masterGain = ctx.createGain();
    masterGain.connect(limiter);
    this.masterGain = masterGain;

    const sfxGain = ctx.createGain();
    sfxGain.connect(masterGain);
    this.sfxGain = sfxGain;

    // Shared urban early-reflection slapback send (single ConvolverNode for all guns/blasts)
    if (this.enableUrbanReverb && typeof ctx.createConvolver === "function") {
      try {
        const reverbSend = ctx.createGain();
        reverbSend.gain.setValueAtTime(1.0, ctx.currentTime);

        const convolver = ctx.createConvolver();
        convolver.normalize = false;
        convolver.buffer = this.noiseBank.urbanTailIr;

        const reverbWetGain = ctx.createGain();
        reverbWetGain.gain.setValueAtTime(0.24, ctx.currentTime);

        reverbSend.connect(convolver);
        convolver.connect(reverbWetGain);
        reverbWetGain.connect(sfxGain);

        this.reverbSend = reverbSend;
        this.reverbConvolver = convolver;
        this.reverbWetGain = reverbWetGain;
      } catch {
        this.reverbSend = null;
        this.reverbConvolver = null;
        this.reverbWetGain = null;
      }
    }

    this.synth = new TacticalSynthesizer(ctx, this.noiseBank, sfxGain, this.reverbSend);
    this.applyMixGains(true);
    this.applyListenerPoseToContext();
  }

  private getReadySynthesizer(): TacticalSynthesizer | null {
    if (this.disposed) return null;
    if (!this.ctx || !this.synth) return null;
    if (this.ctx.state === "suspended") {
      // Non-blocking opportunistic resume if triggered inside a user interaction
      this.ctx.resume().catch(() => {});
      return null;
    }
    if (this.ctx.state !== "running") return null;
    return this.synth;
  }

  private resolveRoute(
    spatial: SpatialSoundOptions | undefined,
    defaultRefDist: number,
    defaultMaxDist: number,
    defaultRolloff: number,
  ): RoutedDestination {
    const fallbackNode = this.sfxGain ?? this.ctx!.destination;
    const ctx = this.ctx;
    if (!ctx || !spatial) {
      return { node: fallbackNode, reverbSend: this.reverbSend, spatialized: false };
    }

    const customGain =
      spatial.gain !== undefined && Math.abs(spatial.gain - 1.0) > 1e-4
        ? clamp(spatial.gain, 0, 2.0)
        : null;

    if (!spatial.position) {
      if (customGain === null) {
        return { node: fallbackNode, reverbSend: this.reverbSend, spatialized: false };
      }
      const gainNode = ctx.createGain();
      gainNode.gain.setValueAtTime(customGain, ctx.currentTime);
      gainNode.connect(fallbackNode);
      return {
        node: gainNode,
        reverbSend: this.reverbSend,
        spatialized: false,
        onEnded: () => this.safeDisconnect(gainNode),
      };
    }

    const refDistance = clamp(spatial.refDistance ?? defaultRefDist, 0.1, 100);
    const maxDistance = clamp(spatial.maxDistance ?? defaultMaxDist, 1, 1000);
    const rolloffFactor = clamp(spatial.rolloffFactor ?? defaultRolloff, 0, 10);

    const panner = ctx.createPanner();
    panner.panningModel = "HRTF";
    panner.distanceModel = "inverse";
    panner.refDistance = refDistance;
    panner.maxDistance = maxDistance;
    panner.rolloffFactor = rolloffFactor;
    panner.coneInnerAngle = 360;
    panner.coneOuterAngle = 360;
    panner.coneOuterGain = 1;

    const px = Number.isFinite(spatial.position.x) ? spatial.position.x : 0;
    const py = Number.isFinite(spatial.position.y) ? spatial.position.y : 0;
    const pz = Number.isFinite(spatial.position.z) ? spatial.position.z : 0;
    const now = ctx.currentTime;

    if (panner.positionX !== undefined) {
      panner.positionX.setValueAtTime(px, now);
      panner.positionY.setValueAtTime(py, now);
      panner.positionZ.setValueAtTime(pz, now);
    } else {
      panner.setPosition(px, py, pz);
    }

    // Distance-attenuate shared reverb send so faraway shots don't flood the urban tail bus
    let spatialReverbNode: GainNode | null = null;
    if (this.reverbSend) {
      const dist = Math.hypot(
        px - this.listenerPos.x,
        py - this.listenerPos.y,
        pz - this.listenerPos.z,
      );
      const clampedDist = Math.max(refDistance, Math.min(dist, maxDistance));
      const invGain =
        refDistance / (refDistance + rolloffFactor * (clampedDist - refDistance));
      const wetScale = clamp(invGain * (customGain ?? 1.0), 0.02, 1.2);
      spatialReverbNode = ctx.createGain();
      spatialReverbNode.gain.setValueAtTime(wetScale, now);
      spatialReverbNode.connect(this.reverbSend);
    }

    if (customGain !== null) {
      const gainNode = ctx.createGain();
      gainNode.gain.setValueAtTime(customGain, now);
      panner.connect(gainNode);
      gainNode.connect(fallbackNode);
      return {
        node: panner,
        reverbSend: spatialReverbNode,
        spatialized: true,
        onEnded: () => {
          this.safeDisconnect(panner);
          this.safeDisconnect(gainNode);
          this.safeDisconnect(spatialReverbNode);
        },
      };
    }

    panner.connect(fallbackNode);
    return {
      node: panner,
      reverbSend: spatialReverbNode,
      spatialized: true,
      onEnded: () => {
        this.safeDisconnect(panner);
        this.safeDisconnect(spatialReverbNode);
      },
    };
  }

  private resolveDistanceMeters(
    distanceMeters: number,
    position?: AudioVec3,
  ): number {
    if (Number.isFinite(distanceMeters) && distanceMeters >= 0) {
      return distanceMeters;
    }
    if (position) {
      return Math.hypot(
        position.x - this.listenerPos.x,
        position.y - this.listenerPos.y,
        position.z - this.listenerPos.z,
      );
    }
    return 0;
  }

  private applyMixGains(immediate: boolean): void {
    if (!this.ctx || !this.masterGain || !this.sfxGain) return;
    const now = this.ctx.currentTime;
    const targetMaster = this.settings.muted ? 0 : this.settings.masterVolume;
    const targetSfx = this.settings.sfxVolume;

    if (immediate) {
      this.masterGain.gain.setValueAtTime(targetMaster, now);
      this.sfxGain.gain.setValueAtTime(targetSfx, now);
    } else {
      this.masterGain.gain.setTargetAtTime(targetMaster, now, 0.015);
      this.sfxGain.gain.setTargetAtTime(targetSfx, now, 0.015);
    }
  }

  private applyListenerPoseToContext(): void {
    if (!this.ctx) return;
    const listener = this.ctx.listener;
    const now = this.ctx.currentTime;
    const { x: px, y: py, z: pz } = this.listenerPos;
    const { x: fx, y: fy, z: fz } = this.listenerFwd;
    const { x: ux, y: uy, z: uz } = this.listenerUp;

    if (listener.positionX !== undefined && listener.forwardX !== undefined) {
      listener.positionX.setValueAtTime(px, now);
      listener.positionY.setValueAtTime(py, now);
      listener.positionZ.setValueAtTime(pz, now);
      listener.forwardX.setValueAtTime(fx, now);
      listener.forwardY.setValueAtTime(fy, now);
      listener.forwardZ.setValueAtTime(fz, now);
      listener.upX.setValueAtTime(ux, now);
      listener.upY.setValueAtTime(uy, now);
      listener.upZ.setValueAtTime(uz, now);
    } else {
      // Legacy WebKit / older browser fallback
      listener.setPosition(px, py, pz);
      listener.setOrientation(fx, fy, fz, ux, uy, uz);
    }
  }

  private readonly handleAutoUnlockGesture = (): void => {
    void this.unlock();
  };

  private attachAutoUnlockListeners(): void {
    if (this.autoUnlockAttached || typeof window === "undefined") return;
    this.autoUnlockAttached = true;
    for (const evt of AUTO_UNLOCK_EVENTS) {
      window.addEventListener(evt, this.handleAutoUnlockGesture, {
        passive: true,
        capture: true,
      });
    }
  }

  private detachAutoUnlockListeners(): void {
    if (!this.autoUnlockAttached || typeof window === "undefined") return;
    this.autoUnlockAttached = false;
    for (const evt of AUTO_UNLOCK_EVENTS) {
      window.removeEventListener(evt, this.handleAutoUnlockGesture, {
        capture: true,
      });
    }
  }

  private safeDisconnect(node: AudioNode | null): void {
    if (!node) return;
    try {
      node.disconnect();
    } catch {
      // Ignore if context already closed
    }
  }
}
