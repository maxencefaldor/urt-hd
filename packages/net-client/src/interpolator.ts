import type {
  MovementModeDto,
  PlayerSnapshotDto,
  ServerSnapshotPacketDto,
  Vec3Dto,
} from "./protocol.js";

export interface EntityInterpolatorOptions {
  /** Render delay behind latest snapshot arrival time in ms (default: 45). */
  interpolationDelayMs?: number;
  /** Maximum forward velocity extrapolation when snapshots arrive late in ms (default: 80). */
  maxExtrapolationMs?: number;
  /** Maximum snapshots retained per remote player (default: 32). */
  maxSnapshotsPerEntity?: number;
  /** Teleport snap distance threshold in Quake Units (default: 220). */
  teleportThresholdQu?: number;
  /** Remove remote entities unseen for longer than this duration in ms (default: 1500). */
  staleTimeoutMs?: number;
}

export interface InterpolatedRemotePlayer {
  playerId: number;
  pos: Vec3Dto;
  vel: Vec3Dto;
  yaw: number;
  pitch: number;
  viewHeight: number;
  isCrouched: boolean;
  health: number;
  stamina: number;
  mode: MovementModeDto;
  wallJumpsUsed: number;
  /** True when projecting slightly forward past the newest buffered snapshot. */
  extrapolating: boolean;
}

interface BufferedSnapshot {
  receivedAtMs: number;
  serverTick: number;
  snapshot: PlayerSnapshotDto;
}

function nowDefaultMs(): number {
  return typeof performance !== "undefined" ? performance.now() : Date.now();
}

function lerp(a: number, b: number, t: number): number {
  return a + (b - a) * t;
}

/** Shortest-arc angular interpolation in radians across the +/-PI wrap boundary. */
function lerpAngleRad(a: number, b: number, t: number): number {
  let delta = (b - a) % (Math.PI * 2);
  if (delta > Math.PI) delta -= Math.PI * 2;
  if (delta < -Math.PI) delta += Math.PI * 2;
  return a + delta * t;
}

function distSq(a: Vec3Dto, b: Vec3Dto): number {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const dz = b.z - a.z;
  return dx * dx + dy * dy + dz * dz;
}

/**
 * Buffers timestamped authoritative remote player snapshots (62.5Hz server stream)
 * and smoothly interpolates `(pos, vel, yaw, pitch, viewHeight, isCrouched)` at display
 * refresh rate (120Hz/240Hz) with configurable interpolation delay (~45ms default).
 */
export class EntityInterpolator {
  private interpolationDelayMs: number;
  private readonly maxExtrapolationMs: number;
  private readonly maxSnapshotsPerEntity: number;
  private readonly teleportThresholdSq: number;
  private readonly staleTimeoutMs: number;

  private readonly tracks = new Map<number, BufferedSnapshot[]>();
  private readonly lastSeenMs = new Map<number, number>();

  constructor(options: EntityInterpolatorOptions = {}) {
    this.interpolationDelayMs = Math.max(0, options.interpolationDelayMs ?? 45);
    this.maxExtrapolationMs = Math.max(0, options.maxExtrapolationMs ?? 80);
    this.maxSnapshotsPerEntity = Math.max(2, options.maxSnapshotsPerEntity ?? 32);
    const teleportThreshold = Math.max(16, options.teleportThresholdQu ?? 220);
    this.teleportThresholdSq = teleportThreshold * teleportThreshold;
    this.staleTimeoutMs = Math.max(250, options.staleTimeoutMs ?? 1500);
  }

  setInterpolationDelayMs(delayMs: number): void {
    this.interpolationDelayMs = Math.max(0, delayMs);
  }

  getInterpolationDelayMs(): number {
    return this.interpolationDelayMs;
  }

  /**
   * Ingests a full authoritative server snapshot packet, tracking all players
   * other than `localPlayerId` and pruning disconnected remote players cleanly.
   */
  pushSnapshot(
    packet: ServerSnapshotPacketDto,
    localPlayerId: number | null = null,
    receivedAtMs: number = nowDefaultMs(),
  ): void {
    const activeIds = new Set<number>();

    for (const player of packet.players) {
      if (localPlayerId !== null && player.player_id === localPlayerId) {
        continue;
      }
      activeIds.add(player.player_id);
      this.pushEntitySnapshot(player, packet.server_tick, receivedAtMs);
    }

    // Remove remote players absent from the authoritative snapshot list
    for (const existingId of this.tracks.keys()) {
      if (!activeIds.has(existingId)) {
        this.tracks.delete(existingId);
        this.lastSeenMs.delete(existingId);
      }
    }
  }

  /** Ingests a single timestamped snapshot for one remote player. */
  pushEntitySnapshot(
    snapshot: PlayerSnapshotDto,
    serverTick: number,
    receivedAtMs: number = nowDefaultMs(),
  ): void {
    const id = snapshot.player_id;
    let buf = this.tracks.get(id);
    if (!buf) {
      buf = [];
      this.tracks.set(id, buf);
    }

    const last = buf[buf.length - 1];
    if (last && serverTick <= last.serverTick) {
      // Ignore duplicate or out-of-order older snapshots
      this.lastSeenMs.set(id, receivedAtMs);
      return;
    }

    const monotonicTime = last ? Math.max(receivedAtMs, last.receivedAtMs + 0.001) : receivedAtMs;
    buf.push({
      receivedAtMs: monotonicTime,
      serverTick,
      snapshot,
    });

    if (buf.length > this.maxSnapshotsPerEntity) {
      buf.splice(0, buf.length - this.maxSnapshotsPerEntity);
    }
    this.lastSeenMs.set(id, receivedAtMs);
  }

  /** Samples smooth interpolated poses for all currently active remote players. */
  sample(nowMs: number = nowDefaultMs()): InterpolatedRemotePlayer[] {
    const renderTime = nowMs - this.interpolationDelayMs;
    const out: InterpolatedRemotePlayer[] = [];

    for (const [playerId, buf] of this.tracks.entries()) {
      const seenAt = this.lastSeenMs.get(playerId) ?? 0;
      if (nowMs - seenAt > this.staleTimeoutMs || buf.length === 0) {
        this.tracks.delete(playerId);
        this.lastSeenMs.delete(playerId);
        continue;
      }

      const pose = this.sampleTrack(buf, renderTime);
      if (pose) {
        out.push(pose);
      }
    }

    return out;
  }

  /** Samples a single remote player by ID, or `null` if not currently tracked. */
  samplePlayer(
    playerId: number,
    nowMs: number = nowDefaultMs(),
  ): InterpolatedRemotePlayer | null {
    const buf = this.tracks.get(playerId);
    if (!buf || buf.length === 0) return null;
    const seenAt = this.lastSeenMs.get(playerId) ?? 0;
    if (nowMs - seenAt > this.staleTimeoutMs) {
      this.tracks.delete(playerId);
      this.lastSeenMs.delete(playerId);
      return null;
    }
    return this.sampleTrack(buf, nowMs - this.interpolationDelayMs);
  }

  getRemotePlayerCount(): number {
    return this.tracks.size;
  }

  clear(): void {
    this.tracks.clear();
    this.lastSeenMs.clear();
  }

  private sampleTrack(
    buf: readonly BufferedSnapshot[],
    renderTime: number,
  ): InterpolatedRemotePlayer | null {
    const first = buf[0];
    const last = buf[buf.length - 1];
    if (!first || !last) return null;

    // Earlier than oldest buffered snapshot: clamp cleanly to oldest sample
    if (buf.length === 1 || renderTime <= first.receivedAtMs) {
      return this.fromSnapshot(first.snapshot, false);
    }

    // Newer than newest buffered snapshot: apply bounded linear extrapolation
    if (renderTime >= last.receivedAtMs) {
      const extraMs = Math.min(this.maxExtrapolationMs, renderTime - last.receivedAtMs);
      const dtSec = extraMs / 1000;
      const s = last.snapshot;
      return {
        playerId: s.player_id,
        pos: {
          x: s.pos.x + s.vel.x * dtSec,
          y: s.pos.y + s.vel.y * dtSec,
          z: s.pos.z + s.vel.z * dtSec,
        },
        vel: { x: s.vel.x, y: s.vel.y, z: s.vel.z },
        yaw: s.yaw,
        pitch: s.pitch,
        viewHeight: s.view_height,
        isCrouched: s.is_crouched,
        health: s.health,
        stamina: s.stamina,
        mode: s.mode,
        wallJumpsUsed: s.wall_jumps_used,
        extrapolating: extraMs > 0.5,
      };
    }

    // Find bracketing snapshots [prev, next] around renderTime
    let prev = first;
    let next = last;
    for (let i = 0; i < buf.length - 1; i++) {
      const a = buf[i];
      const b = buf[i + 1];
      if (a && b && a.receivedAtMs <= renderTime && renderTime <= b.receivedAtMs) {
        prev = a;
        next = b;
        break;
      }
    }

    const span = Math.max(0.001, next.receivedAtMs - prev.receivedAtMs);
    const alpha = Math.min(1, Math.max(0, (renderTime - prev.receivedAtMs) / span));
    const a = prev.snapshot;
    const b = next.snapshot;

    // Snap immediately on respawn / large teleport instead of gliding through walls
    if (distSq(a.pos, b.pos) > this.teleportThresholdSq) {
      return this.fromSnapshot(b, false);
    }

    const discrete = alpha >= 0.5 ? b : a;
    return {
      playerId: b.player_id,
      pos: {
        x: lerp(a.pos.x, b.pos.x, alpha),
        y: lerp(a.pos.y, b.pos.y, alpha),
        z: lerp(a.pos.z, b.pos.z, alpha),
      },
      vel: {
        x: lerp(a.vel.x, b.vel.x, alpha),
        y: lerp(a.vel.y, b.vel.y, alpha),
        z: lerp(a.vel.z, b.vel.z, alpha),
      },
      yaw: lerpAngleRad(a.yaw, b.yaw, alpha),
      pitch: lerp(a.pitch, b.pitch, alpha),
      viewHeight: lerp(a.view_height, b.view_height, alpha),
      isCrouched: discrete.is_crouched,
      health: b.health,
      stamina: lerp(a.stamina, b.stamina, alpha),
      mode: discrete.mode,
      wallJumpsUsed: discrete.wall_jumps_used,
      extrapolating: false,
    };
  }

  private fromSnapshot(s: PlayerSnapshotDto, extrapolating: boolean): InterpolatedRemotePlayer {
    return {
      playerId: s.player_id,
      pos: { x: s.pos.x, y: s.pos.y, z: s.pos.z },
      vel: { x: s.vel.x, y: s.vel.y, z: s.vel.z },
      yaw: s.yaw,
      pitch: s.pitch,
      viewHeight: s.view_height,
      isCrouched: s.is_crouched,
      health: s.health,
      stamina: s.stamina,
      mode: s.mode,
      wallJumpsUsed: s.wall_jumps_used,
      extrapolating,
    };
  }
}
