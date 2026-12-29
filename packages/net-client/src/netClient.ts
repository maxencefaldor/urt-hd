import {
  EntityInterpolator,
  type InterpolatedRemotePlayer,
} from "./interpolator.js";
import {
  PROTOCOL_VERSION,
  parseServerMessage,
  type ClientMessage,
  type GameModeKind,
  type HitConfirmedDto,
  type KillFeedDto,
  type PlayerInputDto,
  type PongDto,
  type RoundStateDto,
  type ServerSnapshotPacketDto,
  type Team,
  type Vec3Dto,
  type WelcomeDto,
} from "./protocol.js";

export type ConnectionState = "disconnected" | "connecting" | "connected" | "error";

export interface NetClientCallbacks {
  onWelcome?: (welcome: WelcomeDto) => void;
  onSnapshot?: (snapshot: ServerSnapshotPacketDto) => void;
  onHitConfirmed?: (hit: HitConfirmedDto) => void;
  onKillFeed?: (entry: KillFeedDto) => void;
  onRoundState?: (round: RoundStateDto) => void;
  onConnectionChange?: (state: ConnectionState, reason?: string) => void;
}

export interface NetClientOptions {
  /** Number of recent inputs packed redundantly per Input packet (default: 3). */
  redundantInputs?: number;
  /** Interval between RTT Ping probes in ms (default: 1000). Set 0 to disable auto-ping. */
  pingIntervalMs?: number;
  /** Max predicted positions kept for reconciliation error checks (default: 128). */
  predictionHistorySize?: number;
  /** Reconciliation error threshold in Quake Units flagging correction needed (default: 2.0). */
  reconciliationThresholdQu?: number;
  /** Remote entity interpolation delay in ms (default: 45). */
  interpolationDelayMs?: number;
  /** Optional custom WebSocket factory (useful for automated tests or non-browser runtimes). */
  webSocketFactory?: (url: string) => WebSocket;
  callbacks?: NetClientCallbacks;
}

export interface ReconciliationSample {
  ackedTick: number;
  serverTick: number;
  serverPos: Vec3Dto;
  predictedPos: Vec3Dto | null;
  /** Euclidean position error in Quake Units between predicted and server-authoritative pose. */
  errorQu: number;
  needsCorrection: boolean;
}

export interface NetStats {
  connectionState: ConnectionState;
  playerId: number | null;
  serverTickRate: number;
  serverTick: number;
  lastAckedTick: number;
  rttMs: number;
  jitterMs: number;
  lastReconciliationErrorQu: number;
  packetsSent: number;
  packetsReceived: number;
  remotePlayerCount: number;
}

function nowPerfMs(): number {
  return typeof performance !== "undefined" ? performance.now() : Date.now();
}

function euclideanDist(a: Vec3Dto, b: Vec3Dto): number {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const dz = b.z - a.z;
  return Math.sqrt(dx * dx + dy * dy + dz * dz);
}

/**
 * Browser WebSocket networking client for `crates/game-server`:
 * - Redundant input ring-buffer transmission (sends last 3 inputs per packet for packet-loss resilience)
 * - Client-side prediction ack tracking (`lastAckedTick`) & server reconciliation error measurement
 * - RTT & jitter ping/pong telemetry
 * - Built-in `EntityInterpolator` for smooth remote player rendering at display refresh rate
 */
export class NetClient {
  readonly interpolator: EntityInterpolator;

  private readonly redundantInputs: number;
  private readonly pingIntervalMs: number;
  private readonly predictionHistorySize: number;
  private readonly reconciliationThresholdQu: number;
  private readonly wsFactory: (url: string) => WebSocket;

  private callbacks: NetClientCallbacks;
  private ws: WebSocket | null = null;
  private pingTimer: ReturnType<typeof setInterval> | null = null;

  private connectionState: ConnectionState = "disconnected";
  private playerId: number | null = null;
  private serverTickRate = 125;
  private lastServerTick = 0;
  private lastAckedTick = 0;

  // Redundant recent input ring buffer (wire transmission) & full unacked queue (prediction replay)
  private recentInputs: PlayerInputDto[] = [];
  private unackedInputs: PlayerInputDto[] = [];
  private readonly predictedPositions = new Map<number, Vec3Dto>();
  private lastReconciliation: ReconciliationSample | null = null;

  // RTT / jitter estimation
  private readonly pendingPings = new Map<number, number>();
  private rttMs = 0;
  private jitterMs = 0;
  private lastRttSampleMs: number | null = null;
  private packetsSent = 0;
  private packetsReceived = 0;

  constructor(options: NetClientOptions = {}) {
    this.redundantInputs = Math.max(1, options.redundantInputs ?? 3);
    this.pingIntervalMs = Math.max(0, options.pingIntervalMs ?? 1000);
    this.predictionHistorySize = Math.max(16, options.predictionHistorySize ?? 128);
    this.reconciliationThresholdQu = Math.max(0.1, options.reconciliationThresholdQu ?? 2.0);
    this.wsFactory = options.webSocketFactory ?? ((url: string) => new WebSocket(url));
    this.callbacks = { ...(options.callbacks ?? {}) };
    this.interpolator = new EntityInterpolator({
      interpolationDelayMs: options.interpolationDelayMs ?? 45,
    });
  }

  /** Merges or replaces event callbacks cleanly without reconnecting. */
  setCallbacks(callbacks: Partial<NetClientCallbacks>): void {
    this.callbacks = { ...this.callbacks, ...callbacks };
  }

  /**
   * Opens a `ws://` or `wss://` connection to `crates/game-server` and sends `Join`
   * immediately upon handshake completion.
   */
  connect(url: string, playerName: string, team: Team = "Blue"): void {
    this.disconnect();

    const trimmedUrl = url.trim();
    if (!trimmedUrl.startsWith("ws://") && !trimmedUrl.startsWith("wss://")) {
      this.setConnectionState("error", "Server URL must begin with ws:// or wss://");
      return;
    }

    this.resetSessionState();
    this.setConnectionState("connecting");

    let socket: WebSocket;
    try {
      socket = this.wsFactory(trimmedUrl);
    } catch (err) {
      const reason = err instanceof Error ? err.message : String(err);
      this.setConnectionState("error", reason);
      return;
    }

    this.ws = socket;

    socket.onopen = () => {
      if (this.ws !== socket) return;
      this.setConnectionState("connected");
      this.sendMessage({
        type: "Join",
        payload: {
          name: playerName.trim() || "Player",
          team,
        },
      });
      this.sendPing();
      this.startPingLoop();
    };

    socket.onmessage = (event: MessageEvent) => {
      if (this.ws !== socket) return;
      if (typeof event.data === "string") {
        this.handleRawText(event.data);
      } else if (event.data instanceof ArrayBuffer) {
        const text = new TextDecoder().decode(new Uint8Array(event.data));
        this.handleRawText(text);
      } else if (typeof Blob !== "undefined" && event.data instanceof Blob) {
        void event.data.text().then((text) => {
          if (this.ws === socket) this.handleRawText(text);
        });
      }
    };

    socket.onerror = () => {
      if (this.ws !== socket) return;
      this.setConnectionState("error", "WebSocket transport error");
    };

    socket.onclose = (event: CloseEvent) => {
      if (this.ws !== socket) return;
      this.stopPingLoop();
      this.ws = null;
      const reason = event.reason || (event.wasClean ? "Closed cleanly" : `Closed (${event.code})`);
      this.setConnectionState("disconnected", reason);
    };
  }

  /** Closes the active WebSocket session cleanly and clears transient network buffers. */
  disconnect(code = 1000, reason = "Client disconnected"): void {
    this.stopPingLoop();
    const socket = this.ws;
    this.ws = null;
    if (socket) {
      socket.onopen = null;
      socket.onmessage = null;
      socket.onerror = null;
      socket.onclose = null;
      if (socket.readyState === WebSocket.OPEN || socket.readyState === WebSocket.CONNECTING) {
        try {
          socket.close(code, reason);
        } catch {
          // Ignore close exceptions during teardown
        }
      }
    }
    this.resetSessionState();
    if (this.connectionState !== "disconnected") {
      this.setConnectionState("disconnected", reason);
    }
  }

  /**
   * Queues a deterministic 125Hz input frame into the redundant input ring buffer
   * (transmitting the last `redundantInputs` frames per packet for packet-loss resilience)
   * and optionally records the client-predicted local position for reconciliation error checks.
   */
  sendInput(input: PlayerInputDto, predictedPos?: Vec3Dto): boolean {
    const copy: PlayerInputDto = {
      tick: input.tick,
      forward: input.forward,
      right: input.right,
      yaw: input.yaw,
      pitch: input.pitch,
      buttons: input.buttons,
    };

    this.recentInputs.push(copy);
    if (this.recentInputs.length > this.redundantInputs) {
      this.recentInputs.splice(0, this.recentInputs.length - this.redundantInputs);
    }

    this.unackedInputs.push(copy);
    if (this.unackedInputs.length > this.predictionHistorySize) {
      this.unackedInputs.splice(0, this.unackedInputs.length - this.predictionHistorySize);
    }

    if (predictedPos) {
      this.recordPredictedPosition(copy.tick, predictedPos);
    }

    return this.sendMessage({
      type: "Input",
      payload: {
        protocol_version: PROTOCOL_VERSION,
        client_id: this.playerId ?? 0,
        last_acked_snapshot_tick: this.lastServerTick,
        inputs: this.recentInputs.slice(),
      },
    });
  }

  /** Records the local client's predicted position for `tick` to compute server reconciliation error. */
  recordPredictedPosition(tick: number, pos: Vec3Dto): void {
    this.predictedPositions.set(tick, { x: pos.x, y: pos.y, z: pos.z });
    if (this.predictedPositions.size > this.predictionHistorySize) {
      const oldestKey = this.predictedPositions.keys().next().value;
      if (oldestKey !== undefined) {
        this.predictedPositions.delete(oldestKey);
      }
    }
  }

  /** Sends an antilag-timestamped hitscan fire request to the authoritative server. */
  sendFire(tick: number, weaponId: string, origin: Vec3Dto, dir: Vec3Dto): boolean {
    return this.sendMessage({
      type: "Fire",
      payload: {
        tick,
        weapon_id: weaponId,
        origin: { x: origin.x, y: origin.y, z: origin.z },
        dir: { x: dir.x, y: dir.y, z: dir.z },
      },
    });
  }

  /** Requests the dedicated server to switch active game mode (`BombDefuse`, `TeamDeathmatch`, `JumpMode`, etc.). */
  switchMode(mode: GameModeKind): boolean {
    return this.sendMessage({
      type: "SwitchMode",
      payload: mode,
    });
  }

  /** Sends a Ping probe with an integer millisecond timestamp (`u64` wire-compatible). */
  sendPing(): boolean {
    const clientTimeMs = Math.trunc(Date.now());
    const sentPerf = nowPerfMs();
    this.pendingPings.set(clientTimeMs, sentPerf);
    if (this.pendingPings.size > 16) {
      const oldest = this.pendingPings.keys().next().value;
      if (oldest !== undefined) {
        this.pendingPings.delete(oldest);
      }
    }
    return this.sendMessage({
      type: "Ping",
      payload: { client_time_ms: clientTimeMs },
    });
  }

  getConnectionState(): ConnectionState {
    return this.connectionState;
  }

  isConnected(): boolean {
    return this.connectionState === "connected" && this.ws?.readyState === WebSocket.OPEN;
  }

  getPlayerId(): number | null {
    return this.playerId;
  }

  getLastAckedTick(): number {
    return this.lastAckedTick;
  }

  getLastServerTick(): number {
    return this.lastServerTick;
  }

  getRttMs(): number {
    return this.rttMs;
  }

  getLastReconciliation(): ReconciliationSample | null {
    return this.lastReconciliation;
  }

  /** Returns unacknowledged local inputs newer than `lastAckedTick` for prediction replay. */
  getUnackedInputs(): readonly PlayerInputDto[] {
    return this.unackedInputs;
  }

  /** Samples smooth interpolated poses for all remote players at the current render frame time. */
  getInterpolatedRemotePlayers(nowMs?: number): InterpolatedRemotePlayer[] {
    return this.interpolator.sample(nowMs);
  }

  getStats(): NetStats {
    return {
      connectionState: this.connectionState,
      playerId: this.playerId,
      serverTickRate: this.serverTickRate,
      serverTick: this.lastServerTick,
      lastAckedTick: this.lastAckedTick,
      rttMs: this.rttMs,
      jitterMs: this.jitterMs,
      lastReconciliationErrorQu: this.lastReconciliation?.errorQu ?? 0,
      packetsSent: this.packetsSent,
      packetsReceived: this.packetsReceived,
      remotePlayerCount: this.interpolator.getRemotePlayerCount(),
    };
  }

  dispose(): void {
    this.disconnect();
    this.callbacks = {};
  }

  private handleRawText(raw: string): void {
    const msg = parseServerMessage(raw);
    if (!msg) return;
    this.packetsReceived += 1;

    switch (msg.type) {
      case "Welcome":
        this.playerId = msg.payload.player_id;
        this.serverTickRate = msg.payload.tick_rate;
        this.callbacks.onWelcome?.(msg.payload);
        break;
      case "Snapshot":
        this.handleSnapshot(msg.payload);
        break;
      case "HitConfirmed":
        this.callbacks.onHitConfirmed?.(msg.payload);
        break;
      case "KillFeed":
        this.callbacks.onKillFeed?.(msg.payload);
        break;
      case "RoundState":
        this.callbacks.onRoundState?.(msg.payload);
        break;
      case "Pong":
        this.handlePong(msg.payload);
        break;
    }
  }

  private handleSnapshot(snapshot: ServerSnapshotPacketDto): void {
    const arrivalMs = nowPerfMs();
    if (snapshot.server_tick >= this.lastServerTick) {
      this.lastServerTick = snapshot.server_tick;
    }
    if (snapshot.last_processed_input_tick > this.lastAckedTick) {
      this.lastAckedTick = snapshot.last_processed_input_tick;
      // Drop inputs already confirmed processed by the authoritative server
      this.unackedInputs = this.unackedInputs.filter((inp) => inp.tick > this.lastAckedTick);
    }

    // Measure client-side prediction reconciliation error against authoritative local player state
    if (this.playerId !== null && snapshot.last_processed_input_tick > 0) {
      const localAuthoritative = snapshot.players.find((p) => p.player_id === this.playerId);
      if (localAuthoritative) {
        const predicted = this.predictedPositions.get(snapshot.last_processed_input_tick) ?? null;
        const errorQu = predicted ? euclideanDist(predicted, localAuthoritative.pos) : 0;
        this.lastReconciliation = {
          ackedTick: snapshot.last_processed_input_tick,
          serverTick: snapshot.server_tick,
          serverPos: {
            x: localAuthoritative.pos.x,
            y: localAuthoritative.pos.y,
            z: localAuthoritative.pos.z,
          },
          predictedPos: predicted ? { x: predicted.x, y: predicted.y, z: predicted.z } : null,
          errorQu,
          needsCorrection: predicted !== null && errorQu > this.reconciliationThresholdQu,
        };
      }

      // Prune acknowledged predicted poses
      for (const tick of this.predictedPositions.keys()) {
        if (tick <= this.lastAckedTick) {
          this.predictedPositions.delete(tick);
        }
      }
    }

    // Buffer remote players for smooth display-rate entity interpolation
    this.interpolator.pushSnapshot(snapshot, this.playerId, arrivalMs);
    this.callbacks.onSnapshot?.(snapshot);
  }

  private handlePong(pong: PongDto): void {
    if (pong.server_tick >= this.lastServerTick) {
      this.lastServerTick = pong.server_tick;
    }
    const sentPerf = this.pendingPings.get(pong.client_time_ms);
    this.pendingPings.delete(pong.client_time_ms);

    const sampleRtt =
      sentPerf !== undefined
        ? Math.max(0, nowPerfMs() - sentPerf)
        : Math.max(0, Date.now() - pong.client_time_ms);

    if (this.lastRttSampleMs === null) {
      this.rttMs = sampleRtt;
      this.jitterMs = 0;
    } else {
      const diff = Math.abs(sampleRtt - this.lastRttSampleMs);
      this.jitterMs = this.jitterMs * 0.75 + diff * 0.25;
      this.rttMs = this.rttMs * 0.8 + sampleRtt * 0.2;
    }
    this.lastRttSampleMs = sampleRtt;
  }

  private sendMessage(message: ClientMessage): boolean {
    if (!this.ws || this.ws.readyState !== WebSocket.OPEN) {
      return false;
    }
    try {
      this.ws.send(JSON.stringify(message));
      this.packetsSent += 1;
      return true;
    } catch {
      return false;
    }
  }

  private startPingLoop(): void {
    this.stopPingLoop();
    if (this.pingIntervalMs <= 0) return;
    this.pingTimer = setInterval(() => {
      if (this.isConnected()) {
        this.sendPing();
      }
    }, this.pingIntervalMs);
  }

  private stopPingLoop(): void {
    if (this.pingTimer !== null) {
      clearInterval(this.pingTimer);
      this.pingTimer = null;
    }
  }

  private setConnectionState(next: ConnectionState, reason?: string): void {
    this.connectionState = next;
    this.callbacks.onConnectionChange?.(next, reason);
  }

  private resetSessionState(): void {
    this.playerId = null;
    this.lastServerTick = 0;
    this.lastAckedTick = 0;
    this.recentInputs = [];
    this.unackedInputs = [];
    this.predictedPositions.clear();
    this.pendingPings.clear();
    this.lastReconciliation = null;
    this.rttMs = 0;
    this.jitterMs = 0;
    this.lastRttSampleMs = null;
    this.packetsSent = 0;
    this.packetsReceived = 0;
    this.interpolator.clear();
  }
}
