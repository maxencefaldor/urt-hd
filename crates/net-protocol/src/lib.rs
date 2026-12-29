pub mod antilag;

pub use antilag::{
    ray_intersect_aabb, AntilagHistory, HitboxRayHit, HistoricalPose, ANTILAG_HISTORY_TICKS,
    MAX_ANTILAG_REWIND_TICKS,
};

use serde::{Deserialize, Serialize};
use sim_core::{MovementMode, PlayerInput, PlayerState, Vec3};

pub const PROTOCOL_VERSION: u32 = 1;

/// Supported Urban Terror HD game modes synchronized between server and browser clients.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub enum GameModeKind {
    BombDefuse,
    CaptureTheFlag,
    TeamSurvivor,
    TeamDeathmatch,
    FreeForAll,
    JumpMode,
}

/// Team affiliation for players in team-based and free-for-all modes.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub enum Team {
    Red,
    Blue,
    Spectator,
}

/// Client-to-server unreliable datagram carrying redundant recent input frames
/// (protects 125Hz movement against single-packet loss over WebTransport QUIC datagrams).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClientInputPacket {
    pub protocol_version: u32,
    pub client_id: u32,
    pub last_acked_snapshot_tick: u32,
    pub inputs: Vec<PlayerInput>,
}

/// Compact per-player authoritative state broadcast in server snapshots.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayerSnapshot {
    pub player_id: u32,
    pub pos: Vec3,
    pub vel: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub view_height: f32,
    pub stamina: f32,
    pub health: f32,
    pub mode: MovementMode,
    pub wall_jumps_used: u8,
    pub is_crouched: bool,
}

impl PlayerSnapshot {
    pub fn from_state(player_id: u32, state: &PlayerState) -> Self {
        Self {
            player_id,
            pos: state.pos,
            vel: state.vel,
            yaw: state.yaw,
            pitch: state.pitch,
            view_height: state.view_height,
            stamina: state.stamina,
            health: state.health,
            mode: state.mode,
            wall_jumps_used: state.wall_jumps_used,
            is_crouched: state.is_crouched,
        }
    }
}

/// Server-to-client authoritative snapshot for reconciliation & entity interpolation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerSnapshotPacket {
    pub server_tick: u32,
    pub last_processed_input_tick: u32,
    pub players: Vec<PlayerSnapshot>,
}

/// Wire envelope for all client-to-server messages (WebSocket JSON now, WebTransport QUIC ready).
/// Serializes cleanly as `{ "type": "<Variant>", "payload": <...> }` for TypeScript discriminated unions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum ClientMessage {
    Join {
        name: String,
        team: Team,
    },
    Input(ClientInputPacket),
    Fire {
        tick: u32,
        weapon_id: String,
        origin: Vec3,
        dir: Vec3,
    },
    SwitchMode(GameModeKind),
    Ping {
        client_time_ms: u64,
    },
}

impl ClientMessage {
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }

    pub fn from_json_slice(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        serde_json::from_slice(bytes)
    }
}

/// Wire envelope for all server-to-client messages.
/// Serializes cleanly as `{ "type": "<Variant>", "payload": <...> }` for TypeScript discriminated unions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum ServerMessage {
    Welcome {
        player_id: u32,
        tick_rate: u32,
        mode: GameModeKind,
        arena_name: String,
    },
    Snapshot(ServerSnapshotPacket),
    HitConfirmed {
        attacker_id: u32,
        victim_id: u32,
        headshot: bool,
        damage: f32,
    },
    KillFeed {
        killer: String,
        victim: String,
        weapon: String,
        headshot: bool,
    },
    RoundState {
        mode: GameModeKind,
        red_score: u32,
        blue_score: u32,
        round_timer_secs: f32,
        bomb_planted: bool,
    },
    Pong {
        client_time_ms: u64,
        server_tick: u32,
    },
}

impl ServerMessage {
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }

    pub fn from_json_slice(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        serde_json::from_slice(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim_core::{PhysicsConfig, TICK_RATE};

    #[test]
    fn snapshot_captures_player_state_cleanly() {
        let cfg = PhysicsConfig::urt_authentic();
        let state = PlayerState::spawn(Vec3::new(10.0, 20.0, 24.0), 1.0, &cfg);
        let snap = PlayerSnapshot::from_state(7, &state);
        assert_eq!(snap.player_id, 7);
        assert_eq!(snap.pos, Vec3::new(10.0, 20.0, 24.0));
        assert_eq!(snap.stamina, cfg.stamina_max);
    }

    #[test]
    fn client_and_server_messages_roundtrip_json() {
        let client_msgs = vec![
            ClientMessage::Join {
                name: "SniperFox".to_string(),
                team: Team::Blue,
            },
            ClientMessage::Input(ClientInputPacket {
                protocol_version: PROTOCOL_VERSION,
                client_id: 1,
                last_acked_snapshot_tick: 10,
                inputs: vec![PlayerInput {
                    tick: 11,
                    forward: 1.0,
                    right: -0.5,
                    yaw: 0.25,
                    pitch: -0.1,
                    buttons: sim_core::buttons::SPRINT,
                }],
            }),
            ClientMessage::Fire {
                tick: 11,
                weapon_id: "sr8".to_string(),
                origin: Vec3::new(0.0, 0.0, 50.0),
                dir: Vec3::new(1.0, 0.0, 0.0),
            },
            ClientMessage::SwitchMode(GameModeKind::BombDefuse),
            ClientMessage::Ping {
                client_time_ms: 1_700_000_000_123,
            },
        ];

        for msg in client_msgs {
            let encoded = serde_json::to_string(&msg).expect("serialize ClientMessage");
            let decoded: ClientMessage =
                serde_json::from_str(&encoded).expect("deserialize ClientMessage");
            assert_eq!(decoded, msg);
        }

        let server_msgs = vec![
            ServerMessage::Welcome {
                player_id: 1,
                tick_rate: TICK_RATE,
                mode: GameModeKind::TeamDeathmatch,
                arena_name: "ut_turnpike_mini".to_string(),
            },
            ServerMessage::Snapshot(ServerSnapshotPacket {
                server_tick: 42,
                last_processed_input_tick: 40,
                players: vec![],
            }),
            ServerMessage::HitConfirmed {
                attacker_id: 1,
                victim_id: 2,
                headshot: true,
                damage: 100.0,
            },
            ServerMessage::KillFeed {
                killer: "SniperFox".to_string(),
                victim: "Runner".to_string(),
                weapon: "sr8".to_string(),
                headshot: true,
            },
            ServerMessage::RoundState {
                mode: GameModeKind::BombDefuse,
                red_score: 4,
                blue_score: 3,
                round_timer_secs: 92.5,
                bomb_planted: true,
            },
            ServerMessage::Pong {
                client_time_ms: 1_700_000_000_123,
                server_tick: 42,
            },
        ];

        for msg in server_msgs {
            let encoded = serde_json::to_string(&msg).expect("serialize ServerMessage");
            let decoded: ServerMessage =
                serde_json::from_str(&encoded).expect("deserialize ServerMessage");
            assert_eq!(decoded, msg);
        }
    }
}
