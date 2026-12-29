import { pickRandomBufferOffset, type TacticalNoiseBank } from "./noiseBuffers.js";
import type {
  FootstepSurface,
  WallJumpChainIndex,
  WeaponAudioArchetype,
} from "./types.js";

const EPS = 0.0001;
const WIND_THRESHOLD_UPS = 360;

function clamp(value: number, min: number, max: number): number {
  if (!Number.isFinite(value)) return min;
  return value < min ? min : value > max ? max : value;
}

function randRange(min: number, max: number): number {
  return min + Math.random() * (max - min);
}

function jitter(base: number, ratio: number): number {
  return base * (1 + (Math.random() * 2 - 1) * ratio);
}

interface NoiseBurstParams {
  buffer: AudioBuffer;
  startTime: number;
  duration: number;
  peakGain: number;
  attack?: number;
  filterType?: BiquadFilterType;
  freqStart: number;
  freqEnd?: number;
  q?: number;
  playbackRate?: number;
  driveCurve?: Float32Array<ArrayBuffer>;
}

interface ToneParams {
  type: OscillatorType;
  startTime: number;
  duration: number;
  freqStart: number;
  freqEnd?: number;
  peakGain: number;
  attack?: number;
  driveCurve?: Float32Array<ArrayBuffer>;
}

interface WeaponFireRecipe {
  crackFreqStart: number;
  crackFreqEnd: number;
  crackDuration: number;
  crackGain: number;
  bodyFreqStart: number;
  bodyFreqEnd: number;
  bodyDuration: number;
  bodyGain: number;
  punchFilterHz: number;
  punchDuration: number;
  punchGain: number;
  tailFilterStart: number;
  tailFilterEnd: number;
  tailDuration: number;
  tailGain: number;
  boltDelay: number;
  boltFreq: number;
  boltGain: number;
  reverbSend: number;
  useCrackle: boolean;
  useHeavyDrive: boolean;
}

const WEAPON_RECIPES: Readonly<Record<Exclude<WeaponAudioArchetype, "knife" | "silenced">, WeaponFireRecipe>> = {
  rifle: {
    crackFreqStart: 2400,
    crackFreqEnd: 950,
    crackDuration: 0.032,
    crackGain: 0.62,
    bodyFreqStart: 215,
    bodyFreqEnd: 54,
    bodyDuration: 0.085,
    bodyGain: 0.58,
    punchFilterHz: 1150,
    punchDuration: 0.072,
    punchGain: 0.54,
    tailFilterStart: 1350,
    tailFilterEnd: 260,
    tailDuration: 0.23,
    tailGain: 0.36,
    boltDelay: 0.022,
    boltFreq: 3800,
    boltGain: 0.16,
    reverbSend: 0.42,
    useCrackle: true,
    useHeavyDrive: false,
  },
  rifle_heavy: {
    crackFreqStart: 1850,
    crackFreqEnd: 680,
    crackDuration: 0.04,
    crackGain: 0.66,
    bodyFreqStart: 175,
    bodyFreqEnd: 42,
    bodyDuration: 0.11,
    bodyGain: 0.72,
    punchFilterHz: 860,
    punchDuration: 0.095,
    punchGain: 0.64,
    tailFilterStart: 1050,
    tailFilterEnd: 210,
    tailDuration: 0.3,
    tailGain: 0.44,
    boltDelay: 0.026,
    boltFreq: 3150,
    boltGain: 0.2,
    reverbSend: 0.52,
    useCrackle: true,
    useHeavyDrive: false,
  },
  smg: {
    crackFreqStart: 2950,
    crackFreqEnd: 1300,
    crackDuration: 0.022,
    crackGain: 0.5,
    bodyFreqStart: 285,
    bodyFreqEnd: 82,
    bodyDuration: 0.052,
    bodyGain: 0.44,
    punchFilterHz: 1650,
    punchDuration: 0.048,
    punchGain: 0.42,
    tailFilterStart: 1750,
    tailFilterEnd: 420,
    tailDuration: 0.125,
    tailGain: 0.22,
    boltDelay: 0.014,
    boltFreq: 4600,
    boltGain: 0.18,
    reverbSend: 0.28,
    useCrackle: false,
    useHeavyDrive: false,
  },
  sniper: {
    crackFreqStart: 3600,
    crackFreqEnd: 820,
    crackDuration: 0.055,
    crackGain: 0.82,
    bodyFreqStart: 150,
    bodyFreqEnd: 30,
    bodyDuration: 0.17,
    bodyGain: 0.88,
    punchFilterHz: 780,
    punchDuration: 0.14,
    punchGain: 0.76,
    tailFilterStart: 1400,
    tailFilterEnd: 165,
    tailDuration: 0.54,
    tailGain: 0.58,
    boltDelay: 0.038,
    boltFreq: 2650,
    boltGain: 0.19,
    reverbSend: 0.74,
    useCrackle: true,
    useHeavyDrive: true,
  },
  shotgun: {
    crackFreqStart: 2100,
    crackFreqEnd: 540,
    crackDuration: 0.052,
    crackGain: 0.74,
    bodyFreqStart: 140,
    bodyFreqEnd: 34,
    bodyDuration: 0.15,
    bodyGain: 0.84,
    punchFilterHz: 690,
    punchDuration: 0.135,
    punchGain: 0.78,
    tailFilterStart: 1120,
    tailFilterEnd: 180,
    tailDuration: 0.39,
    tailGain: 0.52,
    boltDelay: 0.034,
    boltFreq: 2350,
    boltGain: 0.21,
    reverbSend: 0.62,
    useCrackle: true,
    useHeavyDrive: true,
  },
  lmg: {
    crackFreqStart: 2200,
    crackFreqEnd: 780,
    crackDuration: 0.034,
    crackGain: 0.62,
    bodyFreqStart: 188,
    bodyFreqEnd: 48,
    bodyDuration: 0.088,
    bodyGain: 0.65,
    punchFilterHz: 940,
    punchDuration: 0.075,
    punchGain: 0.58,
    tailFilterStart: 1180,
    tailFilterEnd: 240,
    tailDuration: 0.21,
    tailGain: 0.35,
    boltDelay: 0.017,
    boltFreq: 4100,
    boltGain: 0.24,
    reverbSend: 0.44,
    useCrackle: true,
    useHeavyDrive: false,
  },
  pistol: {
    crackFreqStart: 3100,
    crackFreqEnd: 1250,
    crackDuration: 0.025,
    crackGain: 0.56,
    bodyFreqStart: 265,
    bodyFreqEnd: 74,
    bodyDuration: 0.06,
    bodyGain: 0.46,
    punchFilterHz: 1550,
    punchDuration: 0.055,
    punchGain: 0.44,
    tailFilterStart: 1650,
    tailFilterEnd: 380,
    tailDuration: 0.145,
    tailGain: 0.24,
    boltDelay: 0.019,
    boltFreq: 4350,
    boltGain: 0.2,
    reverbSend: 0.32,
    useCrackle: false,
    useHeavyDrive: false,
  },
  deagle: {
    crackFreqStart: 2450,
    crackFreqEnd: 760,
    crackDuration: 0.046,
    crackGain: 0.78,
    bodyFreqStart: 185,
    bodyFreqEnd: 38,
    bodyDuration: 0.135,
    bodyGain: 0.82,
    punchFilterHz: 980,
    punchDuration: 0.11,
    punchGain: 0.7,
    tailFilterStart: 1500,
    tailFilterEnd: 210,
    tailDuration: 0.36,
    tailGain: 0.48,
    boltDelay: 0.028,
    boltFreq: 3500,
    boltGain: 0.25,
    reverbSend: 0.6,
    useCrackle: true,
    useHeavyDrive: true,
  },
  launcher: {
    crackFreqStart: 920,
    crackFreqEnd: 280,
    crackDuration: 0.06,
    crackGain: 0.42,
    bodyFreqStart: 132,
    bodyFreqEnd: 44,
    bodyDuration: 0.19,
    bodyGain: 0.82,
    punchFilterHz: 460,
    punchDuration: 0.16,
    punchGain: 0.56,
    tailFilterStart: 620,
    tailFilterEnd: 140,
    tailDuration: 0.28,
    tailGain: 0.34,
    boltDelay: 0.016,
    boltFreq: 680,
    boltGain: 0.28,
    reverbSend: 0.42,
    useCrackle: false,
    useHeavyDrive: false,
  },
};

interface ContinuousPowerslideNodes {
  gritSrc: AudioBufferSourceNode;
  gritFilter: BiquadFilterNode;
  scrapeSrc: AudioBufferSourceNode;
  scrapeFilter: BiquadFilterNode;
  rumbleSrc: AudioBufferSourceNode;
  rumbleFilter: BiquadFilterNode;
  masterGain: GainNode;
}

interface ContinuousWindNodes {
  rushSrc: AudioBufferSourceNode;
  rushFilter: BiquadFilterNode;
  pressureSrc: AudioBufferSourceNode;
  pressureFilter: BiquadFilterNode;
  masterGain: GainNode;
}

/**
 * Procedural tactical sound synthesizer built strictly on Web Audio API primitives
 * and pre-baked reusable noise buffers (zero runtime AudioBuffer allocations).
 */
export class TacticalSynthesizer {
  private readonly ctx: AudioContext;
  private readonly bank: TacticalNoiseBank;
  private readonly defaultDestination: AudioNode;
  private readonly defaultReverbSend: AudioNode | null;

  private powerslide: ContinuousPowerslideNodes | null = null;
  private wind: ContinuousWindNodes | null = null;
  private disposed = false;

  constructor(
    ctx: AudioContext,
    bank: TacticalNoiseBank,
    defaultDestination: AudioNode,
    defaultReverbSend: AudioNode | null = null,
  ) {
    this.ctx = ctx;
    this.bank = bank;
    this.defaultDestination = defaultDestination;
    this.defaultReverbSend = defaultReverbSend;
  }

  // ───────────────────────────────────────────────────────────────────────────
  // Surface-Specific Footsteps
  // ───────────────────────────────────────────────────────────────────────────

  /**
   * Synthesizes a surface-authentic tactical boot footstep with subtle micro-randomization
   * so consecutive strides never sound robotic.
   * Returns the approximate sound duration in seconds.
   */
  playFootstep(
    surface: FootstepSurface,
    intensity = 1.0,
    destination?: AudioNode,
    onEnded?: () => void,
  ): number {
    if (this.disposed) return 0;
    const level = clamp(intensity, 0.1, 1.5);
    const now = this.ctx.currentTime;
    const dest = destination ?? this.defaultDestination;
    const voice = this.createVoiceGain(dest, level * jitter(0.46, 0.08));
    const scuffDelay = randRange(0.013, 0.024);

    let lastSrc: AudioScheduledSourceNode | null = null;
    let totalDuration = 0.12;

    switch (surface) {
      case "concrete": {
        // Crisp stony heel slap + tight low-mid impact + fine urban dust grit
        this.scheduleNoiseBurst(voice, {
          buffer: this.bank.white,
          startTime: now,
          duration: 0.044,
          peakGain: 0.62,
          attack: 0.002,
          filterType: "bandpass",
          freqStart: jitter(1380, 0.12),
          freqEnd: jitter(820, 0.1),
          q: 1.7,
        });
        this.scheduleTone(voice, {
          type: "sine",
          startTime: now,
          duration: 0.048,
          freqStart: jitter(148, 0.08),
          freqEnd: jitter(54, 0.08),
          peakGain: 0.45,
          attack: 0.002,
        });
        lastSrc = this.scheduleNoiseBurst(voice, {
          buffer: this.bank.crackle,
          startTime: now + scuffDelay,
          duration: 0.062,
          peakGain: 0.24,
          attack: 0.004,
          filterType: "highpass",
          freqStart: jitter(2600, 0.1),
          q: 0.9,
        });
        totalDuration = scuffDelay + 0.075;
        break;
      }

      case "metal": {
        // Resonant steel catwalk clank: crisp transient + 3 inharmonic plate partials
        this.scheduleNoiseBurst(voice, {
          buffer: this.bank.white,
          startTime: now,
          duration: 0.032,
          peakGain: 0.56,
          attack: 0.0015,
          filterType: "bandpass",
          freqStart: jitter(2450, 0.1),
          q: 2.2,
        });
        this.scheduleTone(voice, {
          type: "sine",
          startTime: now,
          duration: 0.062,
          freqStart: jitter(170, 0.07),
          freqEnd: jitter(78, 0.07),
          peakGain: 0.44,
          attack: 0.002,
        });
        const basePitch = jitter(1.0, 0.08);
        this.scheduleTone(voice, {
          type: "triangle",
          startTime: now,
          duration: 0.135,
          freqStart: 418 * basePitch,
          freqEnd: 405 * basePitch,
          peakGain: 0.19,
          attack: 0.002,
        });
        this.scheduleTone(voice, {
          type: "sine",
          startTime: now,
          duration: 0.165,
          freqStart: 792 * basePitch,
          freqEnd: 780 * basePitch,
          peakGain: 0.15,
          attack: 0.002,
        });
        lastSrc = this.scheduleTone(voice, {
          type: "sine",
          startTime: now,
          duration: 0.185,
          freqStart: 1365 * basePitch,
          freqEnd: 1345 * basePitch,
          peakGain: 0.11,
          attack: 0.0015,
        });
        totalDuration = 0.2;
        break;
      }

      case "wood": {
        // Hollow wooden crate/plank thud: dual box resonances + crisp sole knock
        const bodyTone = this.scheduleTone(voice, {
          type: "sine",
          startTime: now,
          duration: 0.088,
          freqStart: jitter(132, 0.09),
          freqEnd: jitter(64, 0.08),
          peakGain: 0.64,
          attack: 0.003,
        });
        this.scheduleNoiseBurst(voice, {
          buffer: this.bank.pink,
          startTime: now,
          duration: 0.072,
          peakGain: 0.48,
          attack: 0.003,
          filterType: "bandpass",
          freqStart: jitter(235, 0.11),
          q: 4.5,
        });
        this.scheduleNoiseBurst(voice, {
          buffer: this.bank.pink,
          startTime: now,
          duration: 0.044,
          peakGain: 0.42,
          attack: 0.002,
          filterType: "bandpass",
          freqStart: jitter(680, 0.12),
          q: 1.8,
        });
        const gritBurst = this.scheduleNoiseBurst(voice, {
          buffer: this.bank.crackle,
          startTime: now + scuffDelay,
          duration: 0.055,
          peakGain: 0.15,
          attack: 0.004,
          filterType: "bandpass",
          freqStart: jitter(1850, 0.12),
          q: 1.5,
        });
        lastSrc = scuffDelay + 0.055 > 0.088 ? gritBurst : bodyTone;
        totalDuration = Math.max(0.095, scuffDelay + 0.065);
        break;
      }

      case "asphalt": {
        // Gritty aggregate crunch: dense road thump + staggered gravel crunch
        this.scheduleNoiseBurst(voice, {
          buffer: this.bank.brown,
          startTime: now,
          duration: 0.055,
          peakGain: 0.56,
          attack: 0.003,
          filterType: "lowpass",
          freqStart: jitter(340, 0.1),
        });
        this.scheduleNoiseBurst(voice, {
          buffer: this.bank.crackle,
          startTime: now,
          duration: 0.068,
          peakGain: 0.54,
          attack: 0.003,
          filterType: "bandpass",
          freqStart: jitter(2750, 0.14),
          freqEnd: jitter(1750, 0.12),
          q: 1.15,
        });
        lastSrc = this.scheduleNoiseBurst(voice, {
          buffer: this.bank.crackle,
          startTime: now + scuffDelay,
          duration: 0.082,
          peakGain: 0.4,
          attack: 0.005,
          filterType: "bandpass",
          freqStart: jitter(2150, 0.12),
          freqEnd: jitter(1100, 0.12),
          q: 1.25,
        });
        totalDuration = scuffDelay + 0.095;
        break;
      }

      case "brick": {
        // Sharp kiln-fired ceramic tap + crisp masonry body
        this.scheduleNoiseBurst(voice, {
          buffer: this.bank.white,
          startTime: now,
          duration: 0.026,
          peakGain: 0.65,
          attack: 0.001,
          filterType: "bandpass",
          freqStart: jitter(3150, 0.11),
          q: 2.9,
        });
        this.scheduleTone(voice, {
          type: "triangle",
          startTime: now,
          duration: 0.036,
          freqStart: jitter(540, 0.09),
          freqEnd: jitter(295, 0.09),
          peakGain: 0.34,
          attack: 0.0015,
        });
        this.scheduleTone(voice, {
          type: "sine",
          startTime: now,
          duration: 0.044,
          freqStart: jitter(1040, 0.1),
          freqEnd: jitter(860, 0.1),
          peakGain: 0.15,
          attack: 0.0015,
        });
        lastSrc = this.scheduleNoiseBurst(voice, {
          buffer: this.bank.pink,
          startTime: now + scuffDelay * 0.7,
          duration: 0.048,
          peakGain: 0.3,
          attack: 0.003,
          filterType: "bandpass",
          freqStart: jitter(820, 0.12),
          q: 2.0,
        });
        totalDuration = scuffDelay + 0.065;
        break;
      }

      case "ice": {
        // Crystalline frosty scrape + high glassy shard pings
        this.scheduleNoiseBurst(voice, {
          buffer: this.bank.crackle,
          startTime: now,
          duration: 0.072,
          peakGain: 0.44,
          attack: 0.002,
          filterType: "highpass",
          freqStart: jitter(4100, 0.1),
        });
        this.scheduleTone(voice, {
          type: "sine",
          startTime: now,
          duration: 0.062,
          freqStart: jitter(2240, 0.09),
          freqEnd: jitter(2080, 0.09),
          peakGain: 0.14,
          attack: 0.0015,
        });
        this.scheduleTone(voice, {
          type: "sine",
          startTime: now + 0.004,
          duration: 0.056,
          freqStart: jitter(3780, 0.1),
          freqEnd: jitter(3520, 0.1),
          peakGain: 0.1,
          attack: 0.0015,
        });
        lastSrc = this.scheduleNoiseBurst(voice, {
          buffer: this.bank.pink,
          startTime: now + scuffDelay * 0.8,
          duration: 0.088,
          peakGain: 0.32,
          attack: 0.005,
          filterType: "bandpass",
          freqStart: jitter(3300, 0.1),
          freqEnd: jitter(1750, 0.1),
          q: 2.6,
        });
        totalDuration = scuffDelay + 0.105;
        break;
      }
    }

    this.autoDisconnectOnEnd(lastSrc, onEnded, voice);
    return totalDuration;
  }

  // ───────────────────────────────────────────────────────────────────────────
  // Movement Foley
  // ───────────────────────────────────────────────────────────────────────────

  /**
   * Tactical boot push-off + nylon gear lift whoosh.
   */
  playJump(destination?: AudioNode, onEnded?: () => void): number {
    if (this.disposed) return 0;
    const now = this.ctx.currentTime;
    const voice = this.createVoiceGain(destination ?? this.defaultDestination, 0.36);

    // Boot push impulse
    this.scheduleTone(voice, {
      type: "sine",
      startTime: now,
      duration: 0.072,
      freqStart: jitter(132, 0.07),
      freqEnd: jitter(62, 0.07),
      peakGain: 0.45,
      attack: 0.003,
    });
    // Tactical vest / cloth upward air brush
    const lastSrc = this.scheduleNoiseBurst(voice, {
      buffer: this.bank.pink,
      startTime: now,
      duration: 0.115,
      peakGain: 0.36,
      attack: 0.014,
      filterType: "bandpass",
      freqStart: jitter(520, 0.08),
      freqEnd: jitter(1550, 0.08),
      q: 1.35,
    });
    // Subtle sling/strap tick
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.white,
      startTime: now + 0.018,
      duration: 0.024,
      peakGain: 0.15,
      attack: 0.002,
      filterType: "bandpass",
      freqStart: jitter(3300, 0.1),
      q: 2.5,
    });

    this.autoDisconnectOnEnd(lastSrc, onEnded, voice);
    return 0.13;
  }

  /**
   * Iconic UrT wall-jump kick! Delivers a crisp, rising tactile punch across chain 1 -> 2 -> 3
   * so players have instant kinetic feedback on their wall-jump combo progression.
   */
  playWallJump(
    chainIndex: WallJumpChainIndex,
    destination?: AudioNode,
    onEnded?: () => void,
  ): number {
    if (this.disposed) return 0;
    const step = clamp(Math.round(chainIndex), 1, 3) as WallJumpChainIndex;
    const pitchScale = step === 1 ? 1.0 : step === 2 ? 1.2 : 1.44;
    const energyScale = step === 1 ? 0.92 : step === 2 ? 1.04 : 1.18;

    const now = this.ctx.currentTime;
    const voice = this.createVoiceGain(
      destination ?? this.defaultDestination,
      0.52 * energyScale,
    );

    // 1. Crisp boot-slap against the wall
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.white,
      startTime: now,
      duration: 0.036,
      peakGain: 0.65,
      attack: 0.0015,
      filterType: "bandpass",
      freqStart: jitter(1450 * pitchScale, 0.06),
      freqEnd: jitter(900 * pitchScale, 0.06),
      q: 1.9,
    });

    // 2. Kinetic kick punch (rising fundamental per chain step)
    this.scheduleTone(voice, {
      type: "sine",
      startTime: now,
      duration: 0.082,
      freqStart: jitter(175 * pitchScale, 0.04),
      freqEnd: jitter(74 * pitchScale, 0.04),
      peakGain: 0.62,
      attack: 0.002,
    });

    // 3. Rising aerodynamic spring sweep
    const lastSrc = this.scheduleNoiseBurst(voice, {
      buffer: this.bank.pink,
      startTime: now + 0.006,
      duration: 0.135,
      peakGain: 0.38,
      attack: 0.01,
      filterType: "bandpass",
      freqStart: 620 * pitchScale,
      freqEnd: 2100 * pitchScale,
      q: 2.1,
    });

    // 4. Tactile harmonic chain confirmation ping (clean, non-musical)
    this.scheduleTone(voice, {
      type: "triangle",
      startTime: now + 0.008,
      duration: step === 3 ? 0.115 : 0.075,
      freqStart: 420 * pitchScale,
      freqEnd: 640 * pitchScale,
      peakGain: step === 3 ? 0.24 : 0.14,
      attack: 0.003,
    });

    if (step === 3) {
      // Peak 3-chain accent shimmer
      this.scheduleTone(voice, {
        type: "sine",
        startTime: now + 0.016,
        duration: 0.11,
        freqStart: 960,
        freqEnd: 1380,
        peakGain: 0.14,
        attack: 0.004,
      });
    }

    this.autoDisconnectOnEnd(lastSrc, onEnded, voice);
    return 0.16;
  }

  /**
   * Surface-aware landing thud scaled by vertical impact speed.
   * Accepts UrT UPS fall velocities (e.g. 150..900 UPS) or normalized [0..1.5] values.
   */
  playLand(
    impactSpeed: number,
    surface: FootstepSurface,
    destination?: AudioNode,
    onEnded?: () => void,
  ): number {
    if (this.disposed) return 0;
    const absSpeed = Math.abs(Number.isFinite(impactSpeed) ? impactSpeed : 0);
    // Support either normalized intensity (<= 1.5) or UrT UPS fall speeds (typically 180..850 UPS)
    const norm =
      absSpeed <= 1.5
        ? clamp(absSpeed, 0.2, 1.35)
        : clamp((absSpeed - 90) / 540, 0.22, 1.35);

    const now = this.ctx.currentTime;
    const dest = destination ?? this.defaultDestination;

    // Layer 1: Surface-authentic primary boot impact (plus slight twin-foot offset for heavy drops)
    const stepDur = this.playFootstep(surface, clamp(norm * 1.15, 0.35, 1.5), dest);

    const voice = this.createVoiceGain(dest, clamp(0.28 + norm * 0.44, 0.25, 0.85));

    // Layer 2: Deep landing weight concussion
    this.scheduleTone(voice, {
      type: "sine",
      startTime: now,
      duration: 0.095 + norm * 0.055,
      freqStart: jitter(112 + norm * 24, 0.06),
      freqEnd: jitter(36, 0.06),
      peakGain: 0.65,
      attack: 0.002,
    });

    const lastSrc = this.scheduleNoiseBurst(voice, {
      buffer: this.bank.brown,
      startTime: now,
      duration: 0.11 + norm * 0.07,
      peakGain: 0.56,
      attack: 0.003,
      filterType: "lowpass",
      freqStart: 220 + norm * 240,
      freqEnd: 90,
    });

    // Layer 3: Tactical rig / gear settle rattle on medium-to-hard landings
    if (norm > 0.45) {
      this.scheduleNoiseBurst(voice, {
        buffer: this.bank.pink,
        startTime: now + 0.018,
        duration: 0.09,
        peakGain: 0.26 * norm,
        attack: 0.008,
        filterType: "bandpass",
        freqStart: jitter(1150, 0.1),
        freqEnd: jitter(620, 0.1),
        q: 1.4,
      });
    }

    // Heavy impact boot crunch accent
    if (norm > 0.82) {
      this.scheduleNoiseBurst(voice, {
        buffer: this.bank.crackle,
        startTime: now + 0.008,
        duration: 0.085,
        peakGain: 0.32,
        attack: 0.002,
        filterType: "bandpass",
        freqStart: 2300,
        freqEnd: 1100,
        q: 1.2,
      });
    }

    const landDur = 0.11 + norm * 0.07;
    if (stepDur > landDur) {
      this.autoDisconnectOnEnd(lastSrc, undefined, voice);
      if (onEnded) {
        setTimeout(onEnded, Math.ceil((stepDur + 0.03) * 1000));
      }
    } else {
      this.autoDisconnectOnEnd(lastSrc, onEnded, voice);
    }
    return Math.max(stepDur, landDur + 0.02);
  }

  /**
   * Two-stage tactical ledge grab & mantle pull-up foley (palm catch + rig heave).
   */
  playLedgeGrab(destination?: AudioNode, onEnded?: () => void): number {
    if (this.disposed) return 0;
    const now = this.ctx.currentTime;
    const voice = this.createVoiceGain(destination ?? this.defaultDestination, 0.46);

    // Stage 1: Gloved hands slapping onto concrete/metal ledge
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.pink,
      startTime: now,
      duration: 0.048,
      peakGain: 0.58,
      attack: 0.002,
      filterType: "bandpass",
      freqStart: jitter(1380, 0.09),
      freqEnd: jitter(760, 0.09),
      q: 1.6,
    });
    this.scheduleTone(voice, {
      type: "sine",
      startTime: now,
      duration: 0.044,
      freqStart: jitter(188, 0.08),
      freqEnd: jitter(88, 0.08),
      peakGain: 0.38,
      attack: 0.002,
    });

    // Stage 2: Tactical vest scrape & upward mantle heave
    const lastSrc = this.scheduleNoiseBurst(voice, {
      buffer: this.bank.pink,
      startTime: now + 0.058,
      duration: 0.145,
      peakGain: 0.44,
      attack: 0.018,
      filterType: "bandpass",
      freqStart: jitter(680, 0.08),
      freqEnd: jitter(1580, 0.08),
      q: 1.25,
    });
    // Buckle / carabiner micro-clink
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.white,
      startTime: now + 0.082,
      duration: 0.022,
      peakGain: 0.18,
      attack: 0.001,
      filterType: "bandpass",
      freqStart: jitter(3900, 0.08),
      q: 3.4,
    });

    this.autoDisconnectOnEnd(lastSrc, onEnded, voice);
    return 0.22;
  }

  /**
   * Continuous zero-GC modulated powerslide scrape driven by frame-rate physics telemetry.
   * Smoothly modulates grit frequency, cloth friction, and low-end rumble with `speed` (UPS).
   */
  updatePowerslide(active: boolean, speed: number): void {
    if (this.disposed || this.ctx.state !== "running") return;
    const now = this.ctx.currentTime;
    const clampedSpeed = clamp(speed, 0, 1200);
    const shouldSound = active && clampedSpeed >= 40;

    if (!shouldSound) {
      if (this.powerslide) {
        this.powerslide.masterGain.gain.setTargetAtTime(0, now, 0.032);
      }
      return;
    }

    const nodes = this.ensurePowerslideNodes();
    const norm = clamp((clampedSpeed - 60) / 480, 0, 1);

    nodes.gritFilter.frequency.setTargetAtTime(880 + norm * 1720, now, 0.03);
    nodes.scrapeFilter.frequency.setTargetAtTime(420 + norm * 820, now, 0.035);
    nodes.rumbleFilter.frequency.setTargetAtTime(175 + norm * 165, now, 0.04);

    const targetGain = 0.09 + norm * 0.28;
    nodes.masterGain.gain.setTargetAtTime(targetGain, now, 0.025);
  }

  /**
   * Continuous zero-GC subtle high-speed aerodynamic wind rush that smoothly fades in
   * above 360 UPS (strafe-jumping, wall-jump chains, and fast drops).
   */
  updateWindRush(horizontalSpeed: number): void {
    if (this.disposed || this.ctx.state !== "running") return;
    const now = this.ctx.currentTime;
    const speed = clamp(horizontalSpeed, 0, 1600);

    if (speed <= WIND_THRESHOLD_UPS) {
      if (this.wind) {
        this.wind.masterGain.gain.setTargetAtTime(0, now, 0.075);
      }
      return;
    }

    const nodes = this.ensureWindNodes();
    const raw = clamp((speed - WIND_THRESHOLD_UPS) / 380, 0, 1);
    // Smooth quadratic-cubic ease-in so it starts whisper-subtle right past 360 UPS
    const intensity = raw * raw * (0.45 + 0.55 * raw);

    nodes.rushFilter.frequency.setTargetAtTime(340 + raw * 920, now, 0.06);
    nodes.pressureFilter.frequency.setTargetAtTime(165 + raw * 215, now, 0.06);
    nodes.masterGain.gain.setTargetAtTime(intensity * 0.24, now, 0.055);
  }

  // ───────────────────────────────────────────────────────────────────────────
  // Weapon & Combat Audio
  // ───────────────────────────────────────────────────────────────────────────

  /**
   * Synthesizes a multi-layered ballistic gunshot (transient crack + chamber punch +
   * mechanical bolt action + urban tail), a tight suppressed air-thwip when `silenced`,
   * or a crisp cold-steel slash for `"knife"`.
   */
  playWeaponFire(
    archetype: WeaponAudioArchetype,
    silenced = false,
    destination?: AudioNode,
    reverbSend?: AudioNode | null,
    onEnded?: () => void,
  ): number {
    if (this.disposed) return 0;
    const dest = destination ?? this.defaultDestination;
    const wetSend = reverbSend !== undefined ? reverbSend : this.defaultReverbSend;

    if (archetype === "knife") {
      return this.playKnifeSlash(dest, onEnded);
    }

    if (silenced || archetype === "silenced") {
      return this.playSuppressedShot(archetype, dest, wetSend, onEnded);
    }

    const recipe = WEAPON_RECIPES[archetype];
    const now = this.ctx.currentTime;
    const voice = this.createVoiceGain(dest, jitter(0.88, 0.04));
    const driveCurve = recipe.useHeavyDrive
      ? this.bank.explosionDriveCurve
      : this.bank.gunDriveCurve;

    // Layer 1: Supersonic muzzle crack transient (saturated white/crackle burst)
    this.scheduleNoiseBurst(voice, {
      buffer: recipe.useCrackle ? this.bank.crackle : this.bank.white,
      startTime: now,
      duration: recipe.crackDuration,
      peakGain: recipe.crackGain,
      attack: 0.001,
      filterType: "bandpass",
      freqStart: jitter(recipe.crackFreqStart, 0.06),
      freqEnd: jitter(recipe.crackFreqEnd, 0.06),
      q: 0.95,
      driveCurve,
    });

    // Layer 2: Chamber pressure punch (low-mid kick + saturated pink body)
    this.scheduleTone(voice, {
      type: archetype === "launcher" ? "sine" : "triangle",
      startTime: now,
      duration: recipe.bodyDuration,
      freqStart: jitter(recipe.bodyFreqStart, 0.05),
      freqEnd: jitter(recipe.bodyFreqEnd, 0.05),
      peakGain: recipe.bodyGain,
      attack: 0.0015,
      driveCurve: archetype === "launcher" ? undefined : driveCurve,
    });

    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.pink,
      startTime: now,
      duration: recipe.punchDuration,
      peakGain: recipe.punchGain,
      attack: 0.0015,
      filterType: "lowpass",
      freqStart: jitter(recipe.punchFilterHz, 0.07),
      freqEnd: Math.max(120, recipe.punchFilterHz * 0.25),
      driveCurve,
    });

    // Extra iconic resonant barrel/tube harmonic for Deagle, Sniper, and HK69 Launcher
    if (archetype === "deagle") {
      this.scheduleTone(voice, {
        type: "sawtooth",
        startTime: now,
        duration: 0.095,
        freqStart: jitter(640, 0.04),
        freqEnd: jitter(235, 0.05),
        peakGain: 0.24,
        attack: 0.0015,
      });
    } else if (archetype === "launcher") {
      this.scheduleTone(voice, {
        type: "sine",
        startTime: now + 0.004,
        duration: 0.12,
        freqStart: jitter(410, 0.04),
        freqEnd: jitter(280, 0.04),
        peakGain: 0.24,
        attack: 0.003,
      });
    } else if (archetype === "sniper") {
      this.scheduleNoiseBurst(voice, {
        buffer: this.bank.white,
        startTime: now,
        duration: 0.028,
        peakGain: 0.52,
        attack: 0.0008,
        filterType: "highpass",
        freqStart: 2800,
      });
    }

    // Layer 3: Mechanical bolt / slide / receiver action clatter
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.white,
      startTime: now + recipe.boltDelay,
      duration: 0.024,
      peakGain: recipe.boltGain,
      attack: 0.0015,
      filterType: "bandpass",
      freqStart: jitter(recipe.boltFreq, 0.07),
      q: 3.1,
    });

    // Layer 4: Outdoor urban ballistic crack tail
    const lastSrc = this.scheduleNoiseBurst(voice, {
      buffer: archetype === "shotgun" || archetype === "sniper" ? this.bank.brown : this.bank.pink,
      startTime: now + 0.006,
      duration: recipe.tailDuration,
      peakGain: recipe.tailGain,
      attack: 0.006,
      filterType: "lowpass",
      freqStart: jitter(recipe.tailFilterStart, 0.07),
      freqEnd: recipe.tailFilterEnd,
      q: 0.75,
    });

    // Optional send to shared urban slapback convolver
    const reverbTap = this.attachReverbTap(voice, wetSend, recipe.reverbSend);
    this.autoDisconnectOnEnd(lastSrc, onEnded, voice, reverbTap);
    return recipe.tailDuration + 0.03;
  }

  /**
   * Crisp empty-chamber trigger & firing-pin click.
   */
  playDryFire(destination?: AudioNode, onEnded?: () => void): number {
    if (this.disposed) return 0;
    const now = this.ctx.currentTime;
    const voice = this.createVoiceGain(destination ?? this.defaultDestination, 0.42);

    // Sear release click
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.white,
      startTime: now,
      duration: 0.014,
      peakGain: 0.56,
      attack: 0.001,
      filterType: "bandpass",
      freqStart: jitter(4450, 0.06),
      q: 4.2,
    });
    // Firing pin metallic ping
    this.scheduleTone(voice, {
      type: "triangle",
      startTime: now + 0.003,
      duration: 0.018,
      freqStart: jitter(1720, 0.05),
      freqEnd: jitter(1120, 0.05),
      peakGain: 0.25,
      attack: 0.001,
    });
    // Hammer seat secondary click
    const lastSrc = this.scheduleNoiseBurst(voice, {
      buffer: this.bank.white,
      startTime: now + 0.013,
      duration: 0.019,
      peakGain: 0.42,
      attack: 0.001,
      filterType: "bandpass",
      freqStart: jitter(2250, 0.07),
      q: 3.0,
    });

    this.autoDisconnectOnEnd(lastSrc, onEnded, voice);
    return 0.05;
  }

  /**
   * Three-stage tactical reload: mag release + fresh mag lock-in + steel bolt rack.
   */
  playReload(destination?: AudioNode, onEnded?: () => void): number {
    if (this.disposed) return 0;
    const now = this.ctx.currentTime;
    const voice = this.createVoiceGain(destination ?? this.defaultDestination, 0.48);

    // Stage 1 (0.00s): Mag catch click & magazine slide-out
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.white,
      startTime: now,
      duration: 0.022,
      peakGain: 0.45,
      attack: 0.001,
      filterType: "bandpass",
      freqStart: jitter(3900, 0.05),
      q: 3.5,
    });
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.pink,
      startTime: now + 0.02,
      duration: 0.11,
      peakGain: 0.34,
      attack: 0.012,
      filterType: "bandpass",
      freqStart: 1350,
      freqEnd: 640,
      q: 2.2,
    });

    // Stage 2 (0.28s): Fresh mag seated firmly into magwell
    this.scheduleTone(voice, {
      type: "sine",
      startTime: now + 0.28,
      duration: 0.052,
      freqStart: 225,
      freqEnd: 88,
      peakGain: 0.56,
      attack: 0.002,
    });
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.white,
      startTime: now + 0.285,
      duration: 0.028,
      peakGain: 0.54,
      attack: 0.0015,
      filterType: "bandpass",
      freqStart: jitter(2850, 0.06),
      q: 3.0,
    });

    // Stage 3 (0.52s -> 0.65s): Charging handle pull back + steel bolt slam forward
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.crackle,
      startTime: now + 0.52,
      duration: 0.095,
      peakGain: 0.4,
      attack: 0.008,
      filterType: "bandpass",
      freqStart: 2350,
      freqEnd: 4100,
      q: 2.6,
    });
    const lastSrc = this.scheduleTone(voice, {
      type: "triangle",
      startTime: now + 0.64,
      duration: 0.052,
      freqStart: 360,
      freqEnd: 135,
      peakGain: 0.48,
      attack: 0.0015,
    });
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.white,
      startTime: now + 0.64,
      duration: 0.042,
      peakGain: 0.64,
      attack: 0.001,
      filterType: "bandpass",
      freqStart: jitter(3650, 0.05),
      freqEnd: 1900,
      q: 2.8,
    });

    this.autoDisconnectOnEnd(lastSrc, onEnded, voice);
    return 0.72;
  }

  /**
   * Quick tactical weapon draw / holster sling brush + receiver ready clack.
   */
  playWeaponSwitch(destination?: AudioNode, onEnded?: () => void): number {
    if (this.disposed) return 0;
    const now = this.ctx.currentTime;
    const voice = this.createVoiceGain(destination ?? this.defaultDestination, 0.4);

    // Nylon sling & holster draw brush
    const lastSrc = this.scheduleNoiseBurst(voice, {
      buffer: this.bank.pink,
      startTime: now,
      duration: 0.095,
      peakGain: 0.42,
      attack: 0.012,
      filterType: "bandpass",
      freqStart: jitter(820, 0.08),
      freqEnd: jitter(1820, 0.08),
      q: 1.4,
    });
    // Crisp steel selector / receiver lock click
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.white,
      startTime: now + 0.056,
      duration: 0.026,
      peakGain: 0.48,
      attack: 0.0015,
      filterType: "bandpass",
      freqStart: jitter(3450, 0.07),
      q: 3.4,
    });

    this.autoDisconnectOnEnd(lastSrc, onEnded, voice);
    return 0.12;
  }

  /**
   * Competitive FPS hit confirmation feedback:
   * - Body hit: ultra-crisp percussive tick.
   * - Headshot: iconic metallic helmet "dink!" harmonic bell transient.
   * - Kill confirm: adds a satisfying punchy confirm accent.
   */
  playHitMarker(
    headshot: boolean,
    kill: boolean,
    destination?: AudioNode,
    onEnded?: () => void,
  ): number {
    if (this.disposed) return 0;
    const now = this.ctx.currentTime;
    const voice = this.createVoiceGain(destination ?? this.defaultDestination, 0.62);

    // Core crisp competitive tick
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.white,
      startTime: now,
      duration: 0.026,
      peakGain: 0.56,
      attack: 0.0008,
      filterType: "bandpass",
      freqStart: headshot ? 4300 : 3750,
      q: 2.8,
    });

    let lastSrc: AudioScheduledSourceNode = this.scheduleTone(voice, {
      type: "triangle",
      startTime: now,
      duration: 0.032,
      freqStart: headshot ? 2150 : 1920,
      freqEnd: headshot ? 1520 : 1240,
      peakGain: 0.42,
      attack: 0.001,
    });

    let duration = 0.05;

    if (headshot) {
      // Iconic helmet metallic "DINK!" (inharmonic steel shell partials)
      lastSrc = this.scheduleTone(voice, {
        type: "sine",
        startTime: now,
        duration: 0.125,
        freqStart: jitter(2680, 0.02),
        freqEnd: 2635,
        peakGain: 0.42,
        attack: 0.001,
      });
      this.scheduleTone(voice, {
        type: "sine",
        startTime: now,
        duration: 0.105,
        freqStart: jitter(4140, 0.02),
        freqEnd: 4090,
        peakGain: 0.3,
        attack: 0.001,
      });
      this.scheduleTone(voice, {
        type: "sine",
        startTime: now,
        duration: 0.088,
        freqStart: jitter(5520, 0.02),
        freqEnd: 5460,
        peakGain: 0.19,
        attack: 0.0008,
      });
      duration = 0.14;
    }

    if (kill) {
      // Punchy low-mid frag confirmation thump + clean bright confirm tail
      this.scheduleTone(voice, {
        type: "sine",
        startTime: now + 0.014,
        duration: 0.085,
        freqStart: 270,
        freqEnd: 108,
        peakGain: 0.5,
        attack: 0.002,
      });
      lastSrc = this.scheduleTone(voice, {
        type: "triangle",
        startTime: now + 0.026,
        duration: 0.115,
        freqStart: headshot ? 3120 : 1560,
        freqEnd: headshot ? 2860 : 1420,
        peakGain: 0.24,
        attack: 0.002,
      });
      duration = Math.max(duration, 0.16);
    }

    this.autoDisconnectOnEnd(lastSrc, onEnded, voice);
    return duration;
  }

  /**
   * Physically inspired HE grenade explosion with distance-based air-absorption filtering,
   * seismic sub-concussion, saturated fireball roar, and flying debris scatter.
   */
  playExplosion(
    distanceMeters: number,
    destination?: AudioNode,
    reverbSend?: AudioNode | null,
    spatialized = false,
    onEnded?: () => void,
  ): number {
    if (this.disposed) return 0;
    const dist = clamp(distanceMeters, 0, 250);
    const now = this.ctx.currentTime;
    const dest = destination ?? this.defaultDestination;
    const wetSend = reverbSend !== undefined ? reverbSend : this.defaultReverbSend;

    // Air absorption: distant blasts lose crisp highs and become booming low-end thunder
    const airCutoff = clamp(12500 * Math.exp(-dist / 26), 460, 12500);
    // Avoid double distance attenuation when routed through an HRTF PannerNode
    const distanceGain = spatialized ? 0.92 : 1 / (1 + Math.pow(dist / 13, 1.35));
    const closePresence = clamp(1 - dist / 24, 0, 1);

    const voice = this.createVoiceGain(dest, clamp(distanceGain * 0.96, 0.05, 1.05));
    const airFilter = this.ctx.createBiquadFilter();
    airFilter.type = "lowpass";
    airFilter.frequency.setValueAtTime(airCutoff, now);
    airFilter.Q.setValueAtTime(0.7, now);
    airFilter.connect(voice);

    // Layer 1: Supersonic blast wave shock transient
    this.scheduleNoiseBurst(airFilter, {
      buffer: this.bank.white,
      startTime: now,
      duration: 0.068,
      peakGain: 0.85,
      attack: 0.001,
      filterType: "bandpass",
      freqStart: 1650,
      freqEnd: 320,
      q: 0.8,
      driveCurve: this.bank.explosionDriveCurve,
    });

    // Layer 2: Seismic sub-bass shockwave drop
    this.scheduleTone(airFilter, {
      type: "sine",
      startTime: now,
      duration: 0.48,
      freqStart: jitter(96, 0.06),
      freqEnd: 22,
      peakGain: 0.92,
      attack: 0.003,
      driveCurve: this.bank.explosionDriveCurve,
    });

    // Layer 3: Mid-range fireball expansion roar
    this.scheduleNoiseBurst(airFilter, {
      buffer: this.bank.pink,
      startTime: now + 0.008,
      duration: 0.92,
      peakGain: 0.68,
      attack: 0.012,
      filterType: "lowpass",
      freqStart: 1100,
      freqEnd: 155,
      driveCurve: this.bank.gunDriveCurve,
    });

    // Layer 4: Rolling sub-thunder rumble
    const lastSrc = this.scheduleNoiseBurst(airFilter, {
      buffer: this.bank.brown,
      startTime: now + 0.015,
      duration: 1.45,
      peakGain: 0.82,
      attack: 0.018,
      filterType: "lowpass",
      freqStart: 380,
      freqEnd: 82,
    });

    // Layer 5: Urban concrete & shrapnel debris scatter (stronger up close)
    if (closePresence > 0.08) {
      this.scheduleNoiseBurst(airFilter, {
        buffer: this.bank.crackle,
        startTime: now + 0.065,
        duration: 0.68,
        peakGain: 0.46 * closePresence,
        attack: 0.025,
        filterType: "highpass",
        freqStart: 1550,
      });
    }

    const reverbTap = this.attachReverbTap(voice, wetSend, 0.72);
    this.autoDisconnectOnEnd(lastSrc, onEnded, voice, reverbTap, airFilter);
    return 1.52;
  }

  /**
   * Smoke grenade fuse pop followed by a sustained, subtly sputtering pressurized gas hiss.
   */
  playSmokeHiss(
    distanceMeters: number,
    destination?: AudioNode,
    spatialized = false,
    onEnded?: () => void,
  ): number {
    if (this.disposed) return 0;
    const dist = clamp(distanceMeters, 0, 120);
    const now = this.ctx.currentTime;
    const dest = destination ?? this.defaultDestination;

    const airCutoff = clamp(9500 * Math.exp(-dist / 22), 750, 9500);
    const distanceGain = spatialized ? 0.58 : 0.58 / (1 + Math.pow(dist / 10, 1.3));
    const voice = this.createVoiceGain(dest, clamp(distanceGain, 0.04, 0.7));

    // Stage 1: Canister fuse pop & spoon ping
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.white,
      startTime: now,
      duration: 0.042,
      peakGain: 0.62,
      attack: 0.0015,
      filterType: "bandpass",
      freqStart: Math.min(2400, airCutoff),
      q: 1.8,
    });
    this.scheduleTone(voice, {
      type: "sine",
      startTime: now,
      duration: 0.075,
      freqStart: jitter(1420, 0.06),
      freqEnd: 1350,
      peakGain: 0.18,
      attack: 0.0015,
    });

    // Stage 2: Pressurized chemical smoke jet with subtle LFO sputter modulation
    const hissDur = 2.4;
    const hissGain = this.ctx.createGain();
    hissGain.gain.setValueAtTime(EPS, now + 0.025);
    hissGain.gain.linearRampToValueAtTime(0.54, now + 0.12);
    hissGain.gain.exponentialRampToValueAtTime(0.32, now + 1.45);
    hissGain.gain.exponentialRampToValueAtTime(EPS, now + hissDur);
    hissGain.gain.linearRampToValueAtTime(0, now + hissDur + 0.04);

    // Subtle 5.5Hz flutter makes the gas jet feel pressurized and organic
    const sputterLfo = this.ctx.createOscillator();
    const sputterDepth = this.ctx.createGain();
    sputterLfo.type = "sine";
    sputterLfo.frequency.setValueAtTime(jitter(5.6, 0.15), now);
    sputterDepth.gain.setValueAtTime(0.065, now);
    sputterLfo.connect(sputterDepth);
    sputterDepth.connect(hissGain.gain);
    sputterLfo.start(now + 0.025);
    sputterLfo.stop(now + hissDur + 0.05);

    const filter = this.ctx.createBiquadFilter();
    filter.type = "bandpass";
    filter.frequency.setValueAtTime(Math.min(3400, airCutoff), now + 0.025);
    filter.frequency.exponentialRampToValueAtTime(
      Math.max(480, Math.min(1650, airCutoff * 0.6)),
      now + hissDur,
    );
    filter.Q.setValueAtTime(1.15, now);

    const hissSrc = this.ctx.createBufferSource();
    hissSrc.buffer = this.bank.pink;
    hissSrc.loop = true;
    hissSrc.connect(filter);
    filter.connect(hissGain);
    hissGain.connect(voice);

    const offset = pickRandomBufferOffset(this.bank.pink, hissDur);
    hissSrc.start(now + 0.025, offset);
    hissSrc.stop(now + hissDur + 0.05);

    // Light crisp upper-hiss sheen
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.white,
      startTime: now + 0.03,
      duration: 1.5,
      peakGain: 0.18,
      attack: 0.06,
      filterType: "bandpass",
      freqStart: Math.min(4600, airCutoff),
      freqEnd: Math.min(2400, airCutoff),
      q: 1.4,
    });

    this.autoDisconnectOnEnd(hissSrc, onEnded, voice, filter, hissGain, sputterDepth);
    return hissDur + 0.08;
  }

  /**
   * Metallic-ceramic grenade shell bounce clink on hard urban geometry.
   */
  playGrenadeBounce(destination?: AudioNode, onEnded?: () => void): number {
    if (this.disposed) return 0;
    const now = this.ctx.currentTime;
    const voice = this.createVoiceGain(destination ?? this.defaultDestination, jitter(0.5, 0.08));
    const pitch = jitter(1.0, 0.09);

    // Hard contact click
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.white,
      startTime: now,
      duration: 0.018,
      peakGain: 0.62,
      attack: 0.001,
      filterType: "bandpass",
      freqStart: 3150 * pitch,
      q: 2.8,
    });
    // Hollow cast-iron/steel canister modal pings
    const lastSrc = this.scheduleTone(voice, {
      type: "sine",
      startTime: now,
      duration: 0.098,
      freqStart: 930 * pitch,
      freqEnd: 910 * pitch,
      peakGain: 0.28,
      attack: 0.001,
    });
    this.scheduleTone(voice, {
      type: "sine",
      startTime: now,
      duration: 0.085,
      freqStart: 1760 * pitch,
      freqEnd: 1735 * pitch,
      peakGain: 0.22,
      attack: 0.001,
    });
    this.scheduleTone(voice, {
      type: "sine",
      startTime: now,
      duration: 0.07,
      freqStart: 2910 * pitch,
      freqEnd: 2875 * pitch,
      peakGain: 0.14,
      attack: 0.001,
    });
    // Subtle micro-skitter rebound
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.crackle,
      startTime: now + 0.044,
      duration: 0.036,
      peakGain: 0.2,
      attack: 0.002,
      filterType: "bandpass",
      freqStart: 2450 * pitch,
      q: 2.2,
    });

    this.autoDisconnectOnEnd(lastSrc, onEnded, voice);
    return 0.11;
  }

  /**
   * Classic Urban Terror field-bandage foley: gauze rip + rhythmic compression wrap + secure cinch.
   */
  playBandage(destination?: AudioNode, onEnded?: () => void): number {
    if (this.disposed) return 0;
    const now = this.ctx.currentTime;
    const voice = this.createVoiceGain(destination ?? this.defaultDestination, 0.44);

    // 1. Fibrous medical gauze tear
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.crackle,
      startTime: now,
      duration: 0.115,
      peakGain: 0.48,
      attack: 0.012,
      filterType: "bandpass",
      freqStart: 2150,
      freqEnd: 3550,
      q: 1.8,
    });

    // 2. First compression cloth wrap pass
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.pink,
      startTime: now + 0.17,
      duration: 0.17,
      peakGain: 0.5,
      attack: 0.03,
      filterType: "bandpass",
      freqStart: 880,
      freqEnd: 1680,
      q: 1.5,
    });

    // 3. Second tighter wrap & cinch
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.pink,
      startTime: now + 0.39,
      duration: 0.18,
      peakGain: 0.54,
      attack: 0.025,
      filterType: "bandpass",
      freqStart: 1080,
      freqEnd: 2180,
      q: 1.65,
    });

    // 4. Velcro / clip secure tap
    const lastSrc = this.scheduleNoiseBurst(voice, {
      buffer: this.bank.crackle,
      startTime: now + 0.59,
      duration: 0.045,
      peakGain: 0.38,
      attack: 0.004,
      filterType: "bandpass",
      freqStart: 3100,
      freqEnd: 2200,
      q: 2.3,
    });

    this.autoDisconnectOnEnd(lastSrc, onEnded, voice);
    return 0.66;
  }

  /**
   * Visceral kevlar/body damage impact. When `bleeding` is true, layers an unmistakable
   * UrT double-heartbeat pulse + subtle trauma warning ring so the player knows to bandage.
   */
  playDamageHurt(
    bleeding: boolean,
    destination?: AudioNode,
    onEnded?: () => void,
  ): number {
    if (this.disposed) return 0;
    const now = this.ctx.currentTime;
    const voice = this.createVoiceGain(destination ?? this.defaultDestination, 0.66);

    // Visceral body/kevlar impact thump
    this.scheduleTone(voice, {
      type: "sine",
      startTime: now,
      duration: 0.105,
      freqStart: jitter(162, 0.07),
      freqEnd: 42,
      peakGain: 0.72,
      attack: 0.002,
      driveCurve: this.bank.gunDriveCurve,
    });

    let lastSrc: AudioScheduledSourceNode = this.scheduleNoiseBurst(voice, {
      buffer: this.bank.brown,
      startTime: now,
      duration: 0.11,
      peakGain: 0.58,
      attack: 0.002,
      filterType: "lowpass",
      freqStart: 540,
      freqEnd: 130,
    });

    // Sharp kevlar slap / gasp transient
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.white,
      startTime: now,
      duration: 0.036,
      peakGain: 0.36,
      attack: 0.0015,
      filterType: "bandpass",
      freqStart: jitter(1450, 0.1),
      q: 1.4,
    });

    let duration = 0.14;

    if (bleeding) {
      // Iconic UrT bleeding feedback: low double heartbeat ("lub-dub")
      this.scheduleTone(voice, {
        type: "sine",
        startTime: now + 0.085,
        duration: 0.115,
        freqStart: 66,
        freqEnd: 34,
        peakGain: 0.52,
        attack: 0.012,
      });
      this.scheduleTone(voice, {
        type: "sine",
        startTime: now + 0.26,
        duration: 0.125,
        freqStart: 58,
        freqEnd: 30,
        peakGain: 0.42,
        attack: 0.012,
      });
      // Subtle high trauma cue (very quiet so it never causes ear fatigue)
      lastSrc = this.scheduleTone(voice, {
        type: "sine",
        startTime: now + 0.01,
        duration: 0.38,
        freqStart: 2820,
        freqEnd: 2740,
        peakGain: 0.038,
        attack: 0.025,
      });
      duration = 0.42;
    }

    this.autoDisconnectOnEnd(lastSrc, onEnded, voice);
    return duration;
  }

  /**
   * Stops and disconnects persistent continuous foley graphs (powerslide & wind rush).
   */
  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;

    if (this.powerslide) {
      this.stopContinuousSource(this.powerslide.gritSrc);
      this.stopContinuousSource(this.powerslide.scrapeSrc);
      this.stopContinuousSource(this.powerslide.rumbleSrc);
      this.powerslide.masterGain.disconnect();
      this.powerslide = null;
    }

    if (this.wind) {
      this.stopContinuousSource(this.wind.rushSrc);
      this.stopContinuousSource(this.wind.pressureSrc);
      this.wind.masterGain.disconnect();
      this.wind = null;
    }
  }

  // ───────────────────────────────────────────────────────────────────────────
  // Private Weapon & Continuous Helpers
  // ───────────────────────────────────────────────────────────────────────────

  private playSuppressedShot(
    archetype: WeaponAudioArchetype,
    dest: AudioNode,
    wetSend: AudioNode | null,
    onEnded?: () => void,
  ): number {
    const now = this.ctx.currentTime;
    const isHeavyCaliber =
      archetype === "sniper" ||
      archetype === "rifle_heavy" ||
      archetype === "deagle" ||
      archetype === "shotgun";
    const pitchScale = isHeavyCaliber ? 0.78 : archetype === "smg" || archetype === "pistol" ? 1.15 : 1.0;

    const voice = this.createVoiceGain(dest, jitter(0.68, 0.05));

    // Tight pressurized baffle air-thwip
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.white,
      startTime: now,
      duration: 0.042,
      peakGain: 0.62,
      attack: 0.001,
      filterType: "bandpass",
      freqStart: jitter(2850 * pitchScale, 0.07),
      freqEnd: jitter(780 * pitchScale, 0.07),
      q: 1.5,
    });

    // Damped sub-thump inside suppressor baffles
    this.scheduleTone(voice, {
      type: "sine",
      startTime: now,
      duration: 0.052,
      freqStart: jitter(162 * pitchScale, 0.06),
      freqEnd: jitter(54 * pitchScale, 0.06),
      peakGain: isHeavyCaliber ? 0.64 : 0.46,
      attack: 0.0015,
    });

    // Crisp mechanical bolt cycle (prominent on silenced weapons!)
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.white,
      startTime: now + 0.02,
      duration: 0.024,
      peakGain: 0.34,
      attack: 0.001,
      filterType: "bandpass",
      freqStart: jitter(4300, 0.07),
      q: 3.6,
    });

    // Very short muted gas dissipation (longest element in suppressed shot)
    const gasDur = isHeavyCaliber ? 0.095 : 0.068;
    const lastSrc = this.scheduleNoiseBurst(voice, {
      buffer: this.bank.pink,
      startTime: now + 0.005,
      duration: gasDur,
      peakGain: 0.24,
      attack: 0.003,
      filterType: "lowpass",
      freqStart: 1200 * pitchScale,
      freqEnd: 340,
    });

    // Very light urban reflection send for suppressed shots
    const reverbTap = this.attachReverbTap(voice, wetSend, 0.1);
    this.autoDisconnectOnEnd(lastSrc, onEnded, voice, reverbTap);
    return gasDur + 0.025;
  }

  private playKnifeSlash(dest: AudioNode, onEnded?: () => void): number {
    const now = this.ctx.currentTime;
    const voice = this.createVoiceGain(dest, jitter(0.5, 0.06));

    // Fast aerodynamic blade slice sweep
    const lastSrc = this.scheduleNoiseBurst(voice, {
      buffer: this.bank.pink,
      startTime: now,
      duration: 0.135,
      peakGain: 0.62,
      attack: 0.012,
      filterType: "bandpass",
      freqStart: jitter(3900, 0.08),
      freqEnd: jitter(720, 0.08),
      q: 1.85,
    });

    // Cold steel edge whistle
    this.scheduleNoiseBurst(voice, {
      buffer: this.bank.white,
      startTime: now + 0.006,
      duration: 0.075,
      peakGain: 0.36,
      attack: 0.006,
      filterType: "bandpass",
      freqStart: jitter(6100, 0.07),
      freqEnd: jitter(2800, 0.07),
      q: 4.0,
    });

    this.autoDisconnectOnEnd(lastSrc, onEnded, voice);
    return 0.16;
  }

  private ensurePowerslideNodes(): ContinuousPowerslideNodes {
    if (this.powerslide) return this.powerslide;
    const now = this.ctx.currentTime;

    const masterGain = this.ctx.createGain();
    masterGain.gain.setValueAtTime(0, now);
    masterGain.connect(this.defaultDestination);

    // Layer 1: Asphalt/concrete gravel & boot grit
    const gritSrc = this.ctx.createBufferSource();
    gritSrc.buffer = this.bank.crackle;
    gritSrc.loop = true;
    const gritFilter = this.ctx.createBiquadFilter();
    gritFilter.type = "bandpass";
    gritFilter.frequency.setValueAtTime(1400, now);
    gritFilter.Q.setValueAtTime(1.35, now);
    const gritGain = this.ctx.createGain();
    gritGain.gain.setValueAtTime(0.55, now);
    gritSrc.connect(gritFilter);
    gritFilter.connect(gritGain);
    gritGain.connect(masterGain);

    // Layer 2: Kevlar knee-pad / trouser friction hiss
    const scrapeSrc = this.ctx.createBufferSource();
    scrapeSrc.buffer = this.bank.pink;
    scrapeSrc.loop = true;
    const scrapeFilter = this.ctx.createBiquadFilter();
    scrapeFilter.type = "bandpass";
    scrapeFilter.frequency.setValueAtTime(680, now);
    scrapeFilter.Q.setValueAtTime(1.7, now);
    const scrapeGain = this.ctx.createGain();
    scrapeGain.gain.setValueAtTime(0.65, now);
    scrapeSrc.connect(scrapeFilter);
    scrapeFilter.connect(scrapeGain);
    scrapeGain.connect(masterGain);

    // Layer 3: Ground contact low-end slide rumble
    const rumbleSrc = this.ctx.createBufferSource();
    rumbleSrc.buffer = this.bank.brown;
    rumbleSrc.loop = true;
    const rumbleFilter = this.ctx.createBiquadFilter();
    rumbleFilter.type = "lowpass";
    rumbleFilter.frequency.setValueAtTime(240, now);
    const rumbleGain = this.ctx.createGain();
    rumbleGain.gain.setValueAtTime(0.45, now);
    rumbleSrc.connect(rumbleFilter);
    rumbleFilter.connect(rumbleGain);
    rumbleGain.connect(masterGain);

    gritSrc.start(now, Math.random() * this.bank.crackle.duration);
    scrapeSrc.start(now, Math.random() * this.bank.pink.duration);
    rumbleSrc.start(now, Math.random() * this.bank.brown.duration);

    this.powerslide = {
      gritSrc,
      gritFilter,
      scrapeSrc,
      scrapeFilter,
      rumbleSrc,
      rumbleFilter,
      masterGain,
    };
    return this.powerslide;
  }

  private ensureWindNodes(): ContinuousWindNodes {
    if (this.wind) return this.wind;
    const now = this.ctx.currentTime;

    const masterGain = this.ctx.createGain();
    masterGain.gain.setValueAtTime(0, now);
    masterGain.connect(this.defaultDestination);

    // Layer 1: Smooth ear-level aerodynamic breeze
    const rushSrc = this.ctx.createBufferSource();
    rushSrc.buffer = this.bank.pink;
    rushSrc.loop = true;
    const rushFilter = this.ctx.createBiquadFilter();
    rushFilter.type = "bandpass";
    rushFilter.frequency.setValueAtTime(480, now);
    rushFilter.Q.setValueAtTime(1.15, now);
    const rushGain = this.ctx.createGain();
    rushGain.gain.setValueAtTime(0.7, now);
    rushSrc.connect(rushFilter);
    rushFilter.connect(rushGain);
    rushGain.connect(masterGain);

    // Layer 2: Deep low-end velocity air pressure
    const pressureSrc = this.ctx.createBufferSource();
    pressureSrc.buffer = this.bank.brown;
    pressureSrc.loop = true;
    const pressureFilter = this.ctx.createBiquadFilter();
    pressureFilter.type = "lowpass";
    pressureFilter.frequency.setValueAtTime(200, now);
    const pressureGain = this.ctx.createGain();
    pressureGain.gain.setValueAtTime(0.55, now);
    pressureSrc.connect(pressureFilter);
    pressureFilter.connect(pressureGain);
    pressureGain.connect(masterGain);

    rushSrc.start(now, Math.random() * this.bank.pink.duration);
    pressureSrc.start(now, Math.random() * this.bank.brown.duration);

    this.wind = {
      rushSrc,
      rushFilter,
      pressureSrc,
      pressureFilter,
      masterGain,
    };
    return this.wind;
  }

  // ───────────────────────────────────────────────────────────────────────────
  // Primitive Voice Scheduling Utilities
  // ───────────────────────────────────────────────────────────────────────────

  private createVoiceGain(destination: AudioNode, gain: number): GainNode {
    const node = this.ctx.createGain();
    node.gain.setValueAtTime(clamp(gain, 0, 2.0), this.ctx.currentTime);
    node.connect(destination);
    return node;
  }

  private attachReverbTap(
    voiceGain: GainNode,
    reverbSend: AudioNode | null,
    amount: number,
  ): GainNode | null {
    if (!reverbSend || amount <= 0.001) return null;
    const tap = this.ctx.createGain();
    tap.gain.setValueAtTime(clamp(amount, 0, 1.0), this.ctx.currentTime);
    voiceGain.connect(tap);
    tap.connect(reverbSend);
    return tap;
  }

  private scheduleNoiseBurst(
    target: AudioNode,
    params: NoiseBurstParams,
  ): AudioBufferSourceNode {
    const t0 = Math.max(this.ctx.currentTime, params.startTime);
    const dur = Math.max(0.008, params.duration);
    const attack = clamp(params.attack ?? 0.002, 0.0005, dur * 0.45);
    const peak = Math.max(EPS, params.peakGain);
    const endTime = t0 + dur;

    const src = this.ctx.createBufferSource();
    src.buffer = params.buffer;
    src.loop = true;
    if (params.playbackRate !== undefined) {
      src.playbackRate.setValueAtTime(clamp(params.playbackRate, 0.25, 4.0), t0);
    }

    const filter = this.ctx.createBiquadFilter();
    filter.type = params.filterType ?? "bandpass";
    const startHz = clamp(params.freqStart, 20, this.ctx.sampleRate * 0.45);
    filter.frequency.setValueAtTime(startHz, t0);
    if (params.freqEnd !== undefined) {
      const endHz = clamp(params.freqEnd, 20, this.ctx.sampleRate * 0.45);
      filter.frequency.exponentialRampToValueAtTime(endHz, endTime);
    }
    if (params.q !== undefined) {
      filter.Q.setValueAtTime(clamp(params.q, 0.1, 20), t0);
    }

    const env = this.ctx.createGain();
    env.gain.setValueAtTime(EPS, t0);
    env.gain.linearRampToValueAtTime(peak, t0 + attack);
    env.gain.exponentialRampToValueAtTime(EPS, endTime);
    env.gain.linearRampToValueAtTime(0, endTime + 0.005);

    src.connect(filter);
    if (params.driveCurve) {
      const shaper = this.ctx.createWaveShaper();
      shaper.curve = params.driveCurve;
      shaper.oversample = "none";
      filter.connect(shaper);
      shaper.connect(env);
    } else {
      filter.connect(env);
    }
    env.connect(target);

    const offset = pickRandomBufferOffset(params.buffer, dur);
    src.start(t0, offset);
    src.stop(endTime + 0.01);
    return src;
  }

  private scheduleTone(target: AudioNode, params: ToneParams): OscillatorNode {
    const t0 = Math.max(this.ctx.currentTime, params.startTime);
    const dur = Math.max(0.008, params.duration);
    const attack = clamp(params.attack ?? 0.002, 0.0005, dur * 0.45);
    const peak = Math.max(EPS, params.peakGain);
    const endTime = t0 + dur;

    const osc = this.ctx.createOscillator();
    osc.type = params.type;
    const fStart = clamp(params.freqStart, 18, this.ctx.sampleRate * 0.45);
    osc.frequency.setValueAtTime(fStart, t0);
    if (params.freqEnd !== undefined) {
      const fEnd = clamp(params.freqEnd, 18, this.ctx.sampleRate * 0.45);
      osc.frequency.exponentialRampToValueAtTime(fEnd, endTime);
    }

    const env = this.ctx.createGain();
    env.gain.setValueAtTime(EPS, t0);
    env.gain.linearRampToValueAtTime(peak, t0 + attack);
    env.gain.exponentialRampToValueAtTime(EPS, endTime);
    env.gain.linearRampToValueAtTime(0, endTime + 0.005);

    if (params.driveCurve) {
      const shaper = this.ctx.createWaveShaper();
      shaper.curve = params.driveCurve;
      shaper.oversample = "none";
      osc.connect(shaper);
      shaper.connect(env);
    } else {
      osc.connect(env);
    }
    env.connect(target);

    osc.start(t0);
    osc.stop(endTime + 0.01);
    return osc;
  }

  private autoDisconnectOnEnd(
    longestSource: AudioScheduledSourceNode | null,
    onEnded?: () => void,
    ...nodes: (AudioNode | null | undefined)[]
  ): void {
    if (!longestSource) {
      onEnded?.();
      return;
    }
    longestSource.onended = () => {
      for (const node of nodes) {
        if (!node) continue;
        try {
          node.disconnect();
        } catch {
          // Ignore if context already closed
        }
      }
      onEnded?.();
    };
  }

  private stopContinuousSource(src: AudioBufferSourceNode): void {
    try {
      src.stop();
    } catch {
      // Ignore if already stopped
    }
    try {
      src.disconnect();
    } catch {
      // Ignore
    }
  }
}
