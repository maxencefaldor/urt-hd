use crate::math::Vec3;
use crate::weapons::WeaponId;
use serde::{Deserialize, Serialize};

/// Discrete deterministic simulation & audio events emitted per 125Hz tick.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum SimEvent {
    Jump,
    WallJump { chain: u8 },
    Land { speed: f32, material: String },
    Footstep { material: String, sprint: bool },
    PowerslideStart,
    LedgeGrab,
    WeaponFire { weapon_id: WeaponId, silenced: bool },
    Reload,
    HitMarker { headshot: bool, kill: bool },
    Explosion { pos: Vec3 },
    SmokeDeploy { pos: Vec3 },
    BandageComplete,
    BleedTick,
}
