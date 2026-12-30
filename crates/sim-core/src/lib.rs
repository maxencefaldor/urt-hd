pub mod arena;
pub mod collision;
pub mod combat;
pub mod config;
pub mod events;
pub mod input;
pub mod math;
pub mod pmove;
pub mod state;
pub mod weapons;
pub mod world_sim;

pub use arena::{build_calibration_arena, ArenaDefinition};
pub use collision::{
    material_penetration_hardness, BrushRenderShape, CollisionWorld, ConvexBrush, LiquidKind,
    LiquidVolume, PenetrationHit, Plane, PushTrigger, TraceResult,
};
pub use combat::{
    apply_damage_to_player, build_calibration_bots, character_hitboxes, compute_locational_damage,
    detonate_explosive, intersect_character_hitboxes, ray_intersect_aabb, BotEntity, DamageResult,
    HitZone, HitboxHit, ImpactDecal, KillFeedEntry, Projectile, ProjectileKind, SmokeCloud,
    TracerSegment,
};
pub use config::{PhysicsConfig, TICK_DT, TICK_RATE};
pub use events::SimEvent;
pub use input::{buttons, PlayerInput};
pub use math::{angle_vectors, clip_velocity, flat_angle_vectors, Aabb, Vec3};
pub use pmove::{pmove_step, pmove_step_with_events};
pub use state::{surface_flags, MovementMode, PlayerState};
pub use weapons::{
    all_weapon_specs, weapon_spec, FireMode, GearItem, GrenadeType, Loadout, SlotAmmoState,
    WeaponCategory, WeaponId, WeaponRuntimeState, WeaponSpec, ALL_GEAR, ALL_WEAPONS,
};
pub use world_sim::{GameWorld, JumpCheckpoint};
