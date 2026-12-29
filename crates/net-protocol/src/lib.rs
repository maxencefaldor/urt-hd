use serde::{Deserialize, Serialize};
use sim_core::{MovementMode, PlayerInput, PlayerState, Vec3};

pub const PROTOCOL_VERSION: u32 = 1;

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

#[cfg(test)]
mod tests {
    use super::*;
    use sim_core::PhysicsConfig;

    #[test]
    fn snapshot_captures_player_state_cleanly() {
        let cfg = PhysicsConfig::urt_authentic();
        let state = PlayerState::spawn(Vec3::new(10.0, 20.0, 24.0), 1.0, &cfg);
        let snap = PlayerSnapshot::from_state(7, &state);
        assert_eq!(snap.player_id, 7);
        assert_eq!(snap.pos, Vec3::new(10.0, 20.0, 24.0));
        assert_eq!(snap.stamina, cfg.stamina_max);
    }
}
