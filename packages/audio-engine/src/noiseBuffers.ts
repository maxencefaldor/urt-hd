/**
 * Pre-generated reusable noise AudioBuffers, waveshaper curves, and urban slapback IR.
 * Allocated exactly once when the AudioContext initializes — zero heap allocation or GC
 * churn during high-intensity gunfights and 125Hz movement bursts.
 */
export interface TacticalNoiseBank {
  /** 2.0s uniform white noise [-1, 1] for crisp transients, stone slaps, and supersonic cracks. */
  readonly white: AudioBuffer;
  /** 3.0s Paul Kellet -3 dB/oct pink noise for natural gun bodies, wind, smoke, and cloth. */
  readonly pink: AudioBuffer;
  /** 3.0s leaky-integrated -6 dB/oct brown noise for sub-bass explosions, concussion, and rumble. */
  readonly brown: AudioBuffer;
  /** 2.0s sparse granular impulse noise for asphalt gravel, ice crystals, and blast debris. */
  readonly crackle: AudioBuffer;
  /** 0.42s stereo early-reflection urban courtyard IR for subtle outdoor gunshot/explosion slapback. */
  readonly urbanTailIr: AudioBuffer;
  /** Soft asymmetric saturation curve for punchy rifle/shotgun/deagle transients. */
  readonly gunDriveCurve: Float32Array<ArrayBuffer>;
  /** Heavy warm saturation curve for HE grenade blast body. */
  readonly explosionDriveCurve: Float32Array<ArrayBuffer>;
  /** 1-sample silent buffer used to reliably unlock iOS Safari WebKit audio playback. */
  readonly silentUnlockBuffer: AudioBuffer;
}

/** Deterministic fast PRNG (Mulberry32) so procedural noise spectra remain consistent across runs. */
function createSeededRng(seed: number): () => number {
  let state = seed >>> 0;
  return (): number => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function normalizeBufferInPlace(data: Float32Array, targetPeak: number): void {
  let peak = 0;
  for (let i = 0; i < data.length; i++) {
    const abs = Math.abs(data[i] ?? 0);
    if (abs > peak) peak = abs;
  }
  if (peak < 1e-6) return;
  const scale = targetPeak / peak;
  for (let i = 0; i < data.length; i++) {
    data[i] = (data[i] ?? 0) * scale;
  }
}

/** Apply a tiny loop crossfade at the seam so continuous looping sources never click. */
function smoothLoopSeam(data: Float32Array, fadeSamples: number): void {
  const n = Math.min(fadeSamples, Math.floor(data.length / 8));
  if (n <= 1) return;
  for (let i = 0; i < n; i++) {
    const alpha = i / n;
    const head = data[i] ?? 0;
    const tailIdx = data.length - n + i;
    const tail = data[tailIdx] ?? 0;
    data[tailIdx] = tail * (1 - alpha) + head * alpha;
  }
}

function createWhiteNoiseBuffer(
  ctx: BaseAudioContext,
  durationSec: number,
  seed: number,
): AudioBuffer {
  const sampleRate = ctx.sampleRate;
  const length = Math.max(1, Math.floor(sampleRate * durationSec));
  const buffer = ctx.createBuffer(1, length, sampleRate);
  const data = buffer.getChannelData(0);
  const rand = createSeededRng(seed);

  for (let i = 0; i < length; i++) {
    data[i] = rand() * 2 - 1;
  }
  smoothLoopSeam(data, Math.floor(sampleRate * 0.01));
  return buffer;
}

/** Paul Kellet 7-pole pink noise approximation (-3 dB/octave). */
function createPinkNoiseBuffer(
  ctx: BaseAudioContext,
  durationSec: number,
  seed: number,
): AudioBuffer {
  const sampleRate = ctx.sampleRate;
  const length = Math.max(1, Math.floor(sampleRate * durationSec));
  const buffer = ctx.createBuffer(1, length, sampleRate);
  const data = buffer.getChannelData(0);
  const rand = createSeededRng(seed);

  let b0 = 0;
  let b1 = 0;
  let b2 = 0;
  let b3 = 0;
  let b4 = 0;
  let b5 = 0;
  let b6 = 0;

  for (let i = 0; i < length; i++) {
    const white = rand() * 2 - 1;
    b0 = 0.99886 * b0 + white * 0.0555179;
    b1 = 0.99332 * b1 + white * 0.0750759;
    b2 = 0.96900 * b2 + white * 0.1538520;
    b3 = 0.86650 * b3 + white * 0.3104856;
    b4 = 0.55000 * b4 + white * 0.5329522;
    b5 = -0.7616 * b5 - white * 0.0168980;
    const pink = b0 + b1 + b2 + b3 + b4 + b5 + b6 + white * 0.5362;
    b6 = white * 0.115926;
    data[i] = pink;
  }

  normalizeBufferInPlace(data, 0.94);
  smoothLoopSeam(data, Math.floor(sampleRate * 0.02));
  return buffer;
}

/** Leaky-integrated Brownian noise (-6 dB/octave) with high-pass DC blocking. */
function createBrownNoiseBuffer(
  ctx: BaseAudioContext,
  durationSec: number,
  seed: number,
): AudioBuffer {
  const sampleRate = ctx.sampleRate;
  const length = Math.max(1, Math.floor(sampleRate * durationSec));
  const buffer = ctx.createBuffer(1, length, sampleRate);
  const data = buffer.getChannelData(0);
  const rand = createSeededRng(seed);

  let last = 0;
  let dcPrevIn = 0;
  let dcPrevOut = 0;
  const dcR = 0.997;

  for (let i = 0; i < length; i++) {
    const white = rand() * 2 - 1;
    last = (last + 0.028 * white) / 1.028;
    // Subtle 1-pole DC blocker so brown noise stays centered around 0
    const out = last - dcPrevIn + dcR * dcPrevOut;
    dcPrevIn = last;
    dcPrevOut = out;
    data[i] = out;
  }

  normalizeBufferInPlace(data, 0.94);
  smoothLoopSeam(data, Math.floor(sampleRate * 0.025));
  return buffer;
}

/**
 * Granular micro-impulse noise combining a light white-noise bed with dense micro-clicks
 * for realistic gravel crunch, ice crystals, powerslide grit, and explosive debris.
 */
function createCrackleNoiseBuffer(
  ctx: BaseAudioContext,
  durationSec: number,
  seed: number,
): AudioBuffer {
  const sampleRate = ctx.sampleRate;
  const length = Math.max(1, Math.floor(sampleRate * durationSec));
  const buffer = ctx.createBuffer(1, length, sampleRate);
  const data = buffer.getChannelData(0);
  const rand = createSeededRng(seed);

  let burstAmp = 0;
  for (let i = 0; i < length; i++) {
    const r = rand();
    // Trigger short granular spikes with realistic random spacing
    if (r > 0.965) {
      burstAmp = (rand() * 2 - 1) * (0.65 + rand() * 0.35);
    } else {
      burstAmp *= 0.62;
    }
    const fineGrit = (rand() * 2 - 1) * 0.22;
    data[i] = burstAmp + fineGrit;
  }

  normalizeBufferInPlace(data, 0.95);
  smoothLoopSeam(data, Math.floor(sampleRate * 0.015));
  return buffer;
}

/**
 * Short stereo urban courtyard impulse response (0.42s) with concrete early-reflection
 * slapback taps and progressively darker high-frequency air/wall absorption.
 */
function createUrbanTailIr(
  ctx: BaseAudioContext,
  durationSec: number,
  seed: number,
): AudioBuffer {
  const sampleRate = ctx.sampleRate;
  const length = Math.max(1, Math.floor(sampleRate * durationSec));
  const buffer = ctx.createBuffer(2, length, sampleRate);
  const rand = createSeededRng(seed);

  // Distinct stereo early-reflection tap times (in seconds) simulating urban alley walls
  const earlyTaps: readonly [number, number, number][] = [
    [0.011, 0.55, 0.42],
    [0.023, 0.38, 0.52],
    [0.039, 0.34, 0.28],
    [0.058, 0.24, 0.31],
    [0.084, 0.18, 0.16],
    [0.118, 0.12, 0.14],
  ];

  for (let ch = 0; ch < 2; ch++) {
    const data = buffer.getChannelData(ch);
    let lpState = 0;

    for (let i = 0; i < length; i++) {
      const t = i / sampleRate;
      // Exponential diffuse decay envelope with slight pre-delay onset
      const onset = Math.min(1, t / 0.008);
      const decay = Math.exp(-t * 8.2);
      const white = rand() * 2 - 1;
      // Time-varying one-pole lowpass simulates air & concrete absorbing highs faster than lows
      const lpCoeff = Math.min(0.92, 0.32 + (t / durationSec) * 0.58);
      lpState = lpState * lpCoeff + white * (1 - lpCoeff);
      data[i] = lpState * onset * decay * 0.45;
    }

    // Stamp crisp early reflections onto the diffuse tail
    for (const tap of earlyTaps) {
      const tapTime = tap[0];
      const tapGain = ch === 0 ? tap[1] : tap[2];
      const idx = Math.floor(tapTime * sampleRate);
      if (idx >= 0 && idx < length - 3) {
        data[idx] = (data[idx] ?? 0) + tapGain * 0.65;
        data[idx + 1] = (data[idx + 1] ?? 0) - tapGain * 0.28;
        data[idx + 2] = (data[idx + 2] ?? 0) + tapGain * 0.12;
      }
    }

    normalizeBufferInPlace(data, 0.85);
  }

  return buffer;
}

function createSaturationCurve(
  drive: number,
  asymmetry: number,
  samples = 1024,
): Float32Array<ArrayBuffer> {
  const curve = new Float32Array(samples);
  const norm = Math.tanh(drive);
  for (let i = 0; i < samples; i++) {
    const x = (i * 2) / (samples - 1) - 1;
    const biased = x + asymmetry * x * x;
    curve[i] = Math.tanh(biased * drive) / norm;
  }
  return curve;
}

/**
 * Generates and caches all procedural noise buffers, saturation curves, and urban IR once.
 */
export function createTacticalNoiseBank(ctx: BaseAudioContext): TacticalNoiseBank {
  const silentUnlockBuffer = ctx.createBuffer(1, 1, ctx.sampleRate);

  return {
    white: createWhiteNoiseBuffer(ctx, 2.0, 0x51a7c0de),
    pink: createPinkNoiseBuffer(ctx, 3.0, 0x73e1f419),
    brown: createBrownNoiseBuffer(ctx, 3.0, 0x9b44a207),
    crackle: createCrackleNoiseBuffer(ctx, 2.0, 0xc0ffee42),
    urbanTailIr: createUrbanTailIr(ctx, 0.42, 0x2026abcd),
    gunDriveCurve: createSaturationCurve(3.4, 0.14),
    explosionDriveCurve: createSaturationCurve(5.2, 0.08),
    silentUnlockBuffer,
  };
}

/**
 * Picks a randomized start offset within a pre-generated noise buffer so rapid consecutive
 * shots or footsteps never replay identical waveform segments (eliminates machine-gunning).
 */
export function pickRandomBufferOffset(
  buffer: AudioBuffer,
  sliceDurationSec: number,
): number {
  const maxStart = Math.max(0, buffer.duration - Math.min(sliceDurationSec, buffer.duration * 0.8));
  if (maxStart <= 0.001) return 0;
  return Math.random() * maxStart;
}
