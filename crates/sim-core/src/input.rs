use serde::{Deserialize, Serialize};

/// Bitmask flags for discrete player movement and combat buttons.
pub mod buttons {
    pub const NONE: u32 = 0;
    pub const JUMP: u32 = 1 << 0;
    pub const CROUCH: u32 = 1 << 1;
    pub const SPRINT: u32 = 1 << 2;
    pub const WALK: u32 = 1 << 3;
    pub const USE: u32 = 1 << 4;
    pub const FIRE: u32 = 1 << 5;
    pub const ALT_FIRE: u32 = 1 << 6;
    pub const RELOAD: u32 = 1 << 7;
    pub const BANDAGE: u32 = 1 << 8;
    pub const THROW_GRENADE: u32 = 1 << 9;
    pub const FIRE_MODE: u32 = 1 << 10;
}

/// Deterministic per-tick input frame sent from client to sim-core and game-server.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayerInput {
    pub tick: u32,
    /// Forward/back movement intent in `[-1.0, 1.0]`.
    pub forward: f32,
    /// Right/left strafe movement intent in `[-1.0, 1.0]` (`+1.0` = right, `-1.0` = left).
    pub right: f32,
    /// View yaw in radians (CCW around +Z; 0 = +X).
    pub yaw: f32,
    /// View pitch in radians (+up, clamped to [-1.55, 1.55]).
    pub pitch: f32,
    /// Discrete button bitmask (see `buttons` module).
    pub buttons: u32,
}

impl PlayerInput {
    #[inline]
    pub fn has_button(&self, flag: u32) -> bool {
        (self.buttons & flag) != 0
    }
}
