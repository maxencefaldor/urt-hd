/**
 * Exact TypeScript wire DTOs mirroring `crates/net-protocol/src/lib.rs`
 * and `crates/sim-core` wire types (`serde(tag = "type", content = "payload")`).
 */

export const PROTOCOL_VERSION = 1 as const;

export interface Vec3Dto {
  x: number;
  y: number;
  z: number;
}

export type MovementModeDto =
  | "Grounded"
  | "Airborne"
  | "Powersliding"
  | "LedgeGrab"
  | "Ladder";

export type GameModeKind =
  | "BombDefuse"
  | "CaptureTheFlag"
  | "TeamSurvivor"
  | "TeamDeathmatch"
  | "FreeForAll"
  | "JumpMode";

export type Team = "Red" | "Blue" | "Spectator";

export interface PlayerInputDto {
  tick: number;
  /** Forward/back intent in [-1, 1]. */
  forward: number;
  /** Right/left strafe intent in [-1, 1] (+1 = right, -1 = left). */
  right: number;
  /** View yaw in radians (CCW around +Z; 0 = +X). */
  yaw: number;
  /** View pitch in radians (+up, clamped [-1.55, 1.55]). */
  pitch: number;
  /** Discrete button bitmask matching `sim_core::buttons`. */
  buttons: number;
}

export interface ClientInputPacketDto {
  protocol_version: number;
  client_id: number;
  last_acked_snapshot_tick: number;
  inputs: PlayerInputDto[];
}

export interface PlayerSnapshotDto {
  player_id: number;
  pos: Vec3Dto;
  vel: Vec3Dto;
  yaw: number;
  pitch: number;
  view_height: number;
  stamina: number;
  health: number;
  mode: MovementModeDto;
  wall_jumps_used: number;
  is_crouched: boolean;
}

export interface ServerSnapshotPacketDto {
  server_tick: number;
  last_processed_input_tick: number;
  players: PlayerSnapshotDto[];
}

export interface WelcomeDto {
  player_id: number;
  tick_rate: number;
  mode: GameModeKind;
  arena_name: string;
}

export interface HitConfirmedDto {
  attacker_id: number;
  victim_id: number;
  headshot: boolean;
  damage: number;
}

export interface KillFeedDto {
  killer: string;
  victim: string;
  weapon: string;
  headshot: boolean;
}

export interface RoundStateDto {
  mode: GameModeKind;
  red_score: number;
  blue_score: number;
  round_timer_secs: number;
  bomb_planted: boolean;
}

export interface PongDto {
  client_time_ms: number;
  server_tick: number;
}

export type ClientMessage =
  | {
      type: "Join";
      payload: {
        name: string;
        team: Team;
      };
    }
  | {
      type: "Input";
      payload: ClientInputPacketDto;
    }
  | {
      type: "Fire";
      payload: {
        tick: number;
        weapon_id: string;
        origin: Vec3Dto;
        dir: Vec3Dto;
      };
    }
  | {
      type: "SwitchMode";
      payload: GameModeKind;
    }
  | {
      type: "Ping";
      payload: {
        client_time_ms: number;
      };
    };

export type ServerMessage =
  | {
      type: "Welcome";
      payload: WelcomeDto;
    }
  | {
      type: "Snapshot";
      payload: ServerSnapshotPacketDto;
    }
  | {
      type: "HitConfirmed";
      payload: HitConfirmedDto;
    }
  | {
      type: "KillFeed";
      payload: KillFeedDto;
    }
  | {
      type: "RoundState";
      payload: RoundStateDto;
    }
  | {
      type: "Pong";
      payload: PongDto;
    };

const VALID_SERVER_TYPES = new Set<ServerMessage["type"]>([
  "Welcome",
  "Snapshot",
  "HitConfirmed",
  "KillFeed",
  "RoundState",
  "Pong",
]);

/** Converts a wire `MovementModeDto` string to the numeric code used by `SimWorld.snapshot_f32()[15]`. */
export function movementModeToNumber(mode: MovementModeDto): number {
  switch (mode) {
    case "Grounded":
      return 0;
    case "Airborne":
      return 1;
    case "Powersliding":
      return 2;
    case "LedgeGrab":
      return 3;
    case "Ladder":
      return 4;
  }
}

/** Safely parses a raw JSON text frame into a typed `ServerMessage`, returning `null` if invalid. */
export function parseServerMessage(raw: string): ServerMessage | null {
  try {
    const parsed: unknown = JSON.parse(raw);
    if (
      typeof parsed !== "object" ||
      parsed === null ||
      !("type" in parsed) ||
      !("payload" in parsed)
    ) {
      return null;
    }
    const candidate = parsed as { type: unknown; payload: unknown };
    if (
      typeof candidate.type !== "string" ||
      !VALID_SERVER_TYPES.has(candidate.type as ServerMessage["type"]) ||
      typeof candidate.payload !== "object" ||
      candidate.payload === null
    ) {
      return null;
    }
    return candidate as ServerMessage;
  } catch {
    return null;
  }
}
