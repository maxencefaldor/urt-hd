use crate::config::PhysicsConfig;
use crate::math::Vec3;
use serde::{Deserialize, Serialize};

/// Surface behavior flags decoupled from visual texture packs.
pub mod surface_flags {
    pub const NONE: u32 = 0;
    pub const SLICK: u32 = 1 << 0;
    pub const LADDER: u32 = 1 << 1;
    pub const NO_WALLJUMP: u32 = 1 << 2;
    pub const NO_DAMAGE: u32 = 1 << 3;
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum MovementMode {
    Grounded,
    Airborne,
    Powersliding,
    LedgeGrab,
    Ladder,
}

/// Full deterministic player state (snapshot-serializable for netcode & rollback prediction).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayerState {
    pub tick: u32,
    #[serde(default)]
    pub command_time_ms: i32,
    pub pos: Vec3,
    pub vel: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub view_height: f32,
    pub mode: MovementMode,

    // Ground & surface state (`has_ground_plane` = Q3 `pml.groundPlane`; `on_ground` = `pml.walking`;
    // `has_ground_entity` = Q3 `ps->groundEntityNum != ENTITYNUM_NONE`)
    pub on_ground: bool,
    #[serde(default)]
    pub has_ground_plane: bool,
    #[serde(default)]
    pub has_ground_entity: bool,
    #[serde(default)]
    pub pm_time_ms: i32,
    pub ground_normal: Vec3,
    pub ground_surface_flags: u32,
    pub ground_material_id: String,

    // Stance & UrT stamina/health coupling
    pub is_crouched: bool,
    pub is_sprinting: bool,
    pub is_exhausted: bool,
    pub stamina: f32,
    pub health: f32,
    pub bleed_stacks: u8,
    pub limp_ticks: u16,
    #[serde(default)]
    pub leg_wound: bool,
    pub landing_slow_ticks: u16,
    pub weapon_speed_mult: f32,
    #[serde(default)]
    pub crouch_cooldown_ticks: u16,
    #[serde(default)]
    pub force_crouch_delay: u8,

    // Ladder climbing state
    pub ladder_normal: Vec3,
    pub ladder_cooldown: u16,

    // Footstep cadence accumulator (QU)
    pub footstep_dist: f32,

    // UrT 3-chain wall-jump & wall-contact tracking (`PM_SlideMove` wall hit)
    pub wall_jumps_used: u8,
    pub wall_jump_cooldown: u16,
    pub last_wall_normal: Vec3,
    #[serde(default)]
    pub wall_contact: bool,
    #[serde(default)]
    pub wall_contact_normal: Vec3,
    pub just_wall_jumped: bool,
    pub just_jumped: bool,
    pub just_landed_speed: f32,

    // Jump edge-trigger & input buffer
    pub jump_held: bool,
    pub jump_queue_remaining: u8,

    // Ledge-grab / mantle state
    pub ledge_target_z: f32,
    pub ledge_forward: Vec3,

    // Water & swimming state (`0=dry, 1=feet, 2=waist/swim, 3=eyes submerged`;
    // `water_type`: `0=none, 1=water, 2=slime, 3=lava`)
    #[serde(default)]
    pub water_level: u8,
    #[serde(default)]
    pub water_type: u8,
    #[serde(default)]
    pub waterjump_time_ms: i32,

    // Live movement telemetry (for HUD speedometer, jump distance & strafe coach)
    pub horizontal_speed: f32,
    pub peak_speed: f32,
    pub takeoff_speed: f32,
    pub takeoff_pos: Vec3,
    pub tracking_jump: bool,
    pub last_jump_distance: f32,
    pub optimal_strafe_angle_deg: f32,
    pub actual_strafe_angle_deg: f32,
    pub strafe_efficiency: f32,
}

impl PlayerState {
    pub fn spawn(pos: Vec3, yaw: f32, cfg: &PhysicsConfig) -> Self {
        Self {
            tick: 0,
            command_time_ms: 0,
            pos,
            vel: Vec3::ZERO,
            yaw,
            pitch: 0.0,
            view_height: cfg.stand_view_height,
            mode: MovementMode::Airborne,
            on_ground: false,
            has_ground_plane: false,
            has_ground_entity: false,
            pm_time_ms: 0,
            ground_normal: Vec3::UP,
            ground_surface_flags: surface_flags::NONE,
            ground_material_id: String::new(),
            is_crouched: false,
            is_sprinting: false,
            is_exhausted: false,
            stamina: cfg.stamina_max,
            health: 100.0,
            bleed_stacks: 0,
            limp_ticks: 0,
            leg_wound: false,
            landing_slow_ticks: 0,
            weapon_speed_mult: 1.0,
            crouch_cooldown_ticks: 0,
            force_crouch_delay: 0,
            ladder_normal: Vec3::ZERO,
            ladder_cooldown: 0,
            footstep_dist: 0.0,
            wall_jumps_used: 0,
            wall_jump_cooldown: 0,
            last_wall_normal: Vec3::ZERO,
            wall_contact: false,
            wall_contact_normal: Vec3::ZERO,
            just_wall_jumped: false,
            just_jumped: false,
            just_landed_speed: 0.0,
            jump_held: false,
            jump_queue_remaining: 0,
            ledge_target_z: 0.0,
            ledge_forward: Vec3::ZERO,
            water_level: 0,
            water_type: 0,
            waterjump_time_ms: 0,
            horizontal_speed: 0.0,
            peak_speed: 0.0,
            takeoff_speed: 0.0,
            takeoff_pos: pos,
            tracking_jump: false,
            last_jump_distance: 0.0,
            optimal_strafe_angle_deg: 0.0,
            actual_strafe_angle_deg: 0.0,
            strafe_efficiency: 0.0,
        }
    }

    #[inline]
    pub fn current_hull_maxs(&self, cfg: &PhysicsConfig) -> Vec3 {
        if self.is_crouched || self.mode == MovementMode::Powersliding {
            cfg.crouch_hull_maxs
        } else {
            cfg.stand_hull_maxs
        }
    }

    /// Maximum stamina ceiling scales directly with health in authentic UrT 4.3.4 (`3 * health`).
    #[inline]
    pub fn effective_max_stamina(&self, cfg: &PhysicsConfig) -> f32 {
        let hp_ratio = (self.health / 100.0).clamp(0.0, 1.0);
        cfg.stamina_max * hp_ratio
    }
}
