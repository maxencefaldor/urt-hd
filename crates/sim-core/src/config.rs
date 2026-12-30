use crate::math::Vec3;
use serde::{Deserialize, Serialize};

/// Locked 125Hz physics simulation tick (`pmove_fixed 1`, `pmove_msec 8`).
pub const TICK_RATE: u32 = 125;
pub const TICK_DT: f32 = 1.0 / (TICK_RATE as f32);

fn default_true() -> bool {
    true
}

/// All tunable Urban Terror / Quake III movement physics parameters.
/// Exposed via JSON to the browser tuner and dedicated server configs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PhysicsConfig {
    pub preset_name: String,

    // --- Core id Tech 3 / UrT World Physics ---
    /// World gravity in QU/s^2 (UrT & Q3 standard: 800.0).
    pub gravity: f32,
    /// Ground friction coefficient (Q3/UrT standard: 6.0).
    pub friction: f32,
    /// Minimum speed used for friction drop computation (Q3/UrT standard: 100.0).
    pub stop_speed: f32,
    /// Ground acceleration multiplier (UrT 4.3.4 exact: 5.0).
    pub ground_accelerate: f32,
    /// Ground acceleration multiplier while sprinting (UrT 4.3.4 exact: 4.05 -> 11.016 QU/s per 8ms).
    pub sprint_ground_accelerate: f32,
    /// Air acceleration multiplier (Q3/UrT standard: 1.0 — drives authentic strafe-jumping).
    pub air_accelerate: f32,
    /// Slick surface acceleration multiplier.
    pub slick_accelerate: f32,
    /// Slick surface friction multiplier.
    pub slick_friction: f32,
    /// Overclip factor in PM_ClipVelocity (Q3 standard: 1.001).
    pub overclip: f32,
    /// Maximum vertical step height in QU (Q3/UrT standard: 18.0).
    pub step_size: f32,
    /// Minimum floor normal.z considered walkable (Q3 standard: 0.7 ≈ 45.5°).
    pub min_walk_normal: f32,

    // --- Movement Speed Tiers (QU/s) ---
    /// Default always-run speed in UrT (~210 QU/s).
    pub run_speed: f32,
    /// Sprint speed when holding Shift (~280 QU/s, ~1.33x run speed).
    pub sprint_speed: f32,
    /// Quiet walk speed when holding Walk (~110 QU/s).
    pub walk_speed: f32,
    /// Crouched movement speed (~105 QU/s).
    pub crouch_speed: f32,
    /// Exhausted speed cap when stamina drops below threshold.
    pub exhausted_speed: f32,
    /// Vertical impulse on normal jump (Q3/UrT standard: 270.0 QU/s).
    pub jump_velocity: f32,
    /// Vertical impulse multiplier when exhausted (0.68 -> cannot clear standard ledges).
    pub exhausted_jump_scale: f32,
    /// Ground backpedal speed multiplier (authentic UrT 4.3: 0.84).
    pub backpedal_scale: f32,
    /// Fraction of upward slope velocity preserved when ramp-jumping (authentic Q3/UrT: 0.75).
    pub ramp_jump_boost: f32,
    /// Ground movement speed scale while suffering from a leg injury limp.
    pub leg_limp_speed_scale: f32,

    // --- Urban Terror Ladders ---
    /// Vertical climb speed on `surface_flags::LADDER` faces (QU/s).
    pub ladder_speed: f32,
    /// Outward horizontal jump-off impulse from a ladder (QU/s).
    pub ladder_jump_push: f32,

    // --- Urban Terror Water / Swimming (measured against real UrT 4.3.4) ---
    /// Swimming speed ratio relative to `run_speed` (UrT 4.3.4 exact: 0.50 -> 110.0 QU/s).
    pub swim_scale: f32,
    /// Underwater acceleration multiplier (UrT 4.3.4 exact: 4.0).
    pub water_accelerate: f32,
    /// Underwater friction multiplier per water level (UrT 4.3.4 exact: 1.0).
    pub water_friction: f32,
    /// Passive downward sink speed when idle in deep water (UrT 4.3.4 exact: 60.0 QU/s).
    pub water_sink_speed: f32,
    /// Forward horizontal launch velocity during `PM_CheckWaterJump` ledge vault (QU/s).
    pub water_jump_forward_vel: f32,
    /// Upward vertical launch velocity during `PM_CheckWaterJump` ledge vault (QU/s).
    pub water_jump_up_vel: f32,

    // --- Urban Terror Fall Damage & Landing Fatigue ---
    /// Downward landing speed above which fall damage begins (QU/s).
    pub fall_damage_min_speed: f32,
    /// Downward landing speed above which severe fall triggers bleed + leg limp (QU/s).
    pub fall_damage_severe_speed: f32,
    /// HP lost per QU/s over `fall_damage_min_speed`.
    pub fall_damage_scale: f32,

    // --- Urban Terror Wall-Jump ---
    /// Maximum consecutive wall-jumps before touching walkable ground (UrT exact: 3).
    pub wall_jump_max_chain: u8,
    /// Vertical velocity set/added on wall-jump (QU/s).
    pub wall_jump_up_velocity: f32,
    /// Outward impulse along wall normal (QU/s).
    pub wall_jump_normal_push: f32,
    /// Forward/look directional influence on wall-jump exit vector (0..1).
    pub wall_jump_look_influence: f32,
    /// Horizontal trace probe distance from hull edge to detect walls (QU).
    pub wall_jump_probe_dist: f32,
    /// Minimum ticks between wall-jumps to prevent accidental double-triggers.
    pub wall_jump_cooldown_ticks: u16,

    // --- Urban Terror Powerslide ---
    /// Minimum horizontal speed required to initiate a powerslide (UrT 4.3.4 exact: 300.0 QU/s).
    pub powerslide_min_speed: f32,
    /// Horizontal speed below which a powerslide exits back to crouch (UrT 4.3.4 exact: 300.0 QU/s).
    pub powerslide_stop_speed: f32,
    /// Linear powerslide deceleration in QU/s^2 (UrT 4.3.4 exact: 150.0 -> -1.2/tick pre-snap).
    pub powerslide_linear_decel: f32,
    /// Reduced ground friction during powerslide (legacy fallback when `powerslide_linear_decel == 0`).
    pub powerslide_friction: f32,
    /// Subtle steering acceleration while powersliding.
    pub powerslide_steer_accel: f32,
    /// Entry momentum preservation factor (UrT 4.3.4 exact: 1.0).
    pub powerslide_entry_boost: f32,
    /// Multiplier on downhill tangential gravity during powerslides (UrT 4.3.4 exact: 0.0; ramp boost comes from PM_ClipVelocity).
    pub powerslide_slope_accel: f32,

    // --- Urban Terror Ledge-Grab / Mantle ---
    pub ledge_grab_enabled: bool,
    /// Vertical climb velocity during ledge-grab (QU/s).
    pub ledge_grab_climb_speed: f32,
    /// Forward reach probe distance when testing for a grabbable ledge (QU).
    pub ledge_grab_probe_dist: f32,

    // --- Urban Terror Stamina System (0..300 scale) ---
    pub infinite_stamina: bool,
    pub stamina_max: f32,
    pub stamina_sprint_drain: f32,
    pub stamina_jump_cost: f32,
    pub stamina_walljump_cost: f32,
    pub stamina_crouch_init_cost: f32,
    pub stamina_slide_drain: f32,
    pub stamina_regen_idle: f32,
    pub stamina_regen_walk: f32,
    pub stamina_regen_run: f32,
    pub stamina_fatigue_taper_threshold: f32,
    pub stamina_exhausted_threshold: f32,

    // --- Input Feel & Quantization ---
    /// Jump input buffer window in 125Hz ticks (0 = strict single-tick, 6 = 48ms grace).
    pub jump_queue_ticks: u8,
    /// When true, holding JUMP continuously auto-hops on the exact touchdown tick with zero friction loss.
    #[serde(default = "default_true")]
    pub auto_hop_on_hold: bool,
    /// If true, snaps velocity like real Q3/UrT `SnapVector` after movement.
    pub snap_velocity_q3: bool,
    /// If true, view_height snaps instantaneously between stand (38) and crouch (20) matching real UrT 4.3.4.
    #[serde(default = "default_true")]
    pub view_height_instant_snap: bool,
    /// If true, wall-jump requires `vel.z <= 0.0` matching real UrT 4.3.4.
    #[serde(default = "default_true")]
    pub wall_jump_requires_vz_le_zero: bool,

    // --- Exact Q3 / UrT Player Bounding Hull (QU) ---
    pub hull_mins: Vec3,
    pub stand_hull_maxs: Vec3,
    pub crouch_hull_maxs: Vec3,
    pub stand_view_height: f32,
    pub crouch_view_height: f32,
}

impl Default for PhysicsConfig {
    fn default() -> Self {
        Self::urt_authentic()
    }
}

impl PhysicsConfig {
    /// Authentic Urban Terror 4.3.4 tactical movement profile (calibrated against real `qagame.qvm`).
    pub fn urt_authentic() -> Self {
        Self {
            preset_name: "UrT 4.3.4 Authentic".to_string(),
            gravity: 800.0,
            friction: 4.0,
            stop_speed: 100.0,
            ground_accelerate: 5.0,
            sprint_ground_accelerate: 4.05,
            air_accelerate: 1.0,
            slick_accelerate: 1.5,
            slick_friction: 0.4,
            overclip: 1.001,
            step_size: 18.0,
            min_walk_normal: 0.7,

            run_speed: 220.0,
            sprint_speed: 340.0,
            walk_speed: 220.0 * (64.0 / 127.0),
            crouch_speed: 99.0,
            exhausted_speed: 165.0,
            jump_velocity: 270.0,
            exhausted_jump_scale: 0.75,
            backpedal_scale: 1.0,
            ramp_jump_boost: 0.0,
            leg_limp_speed_scale: 0.72,

            ladder_speed: 200.0,
            ladder_jump_push: 220.0,

            swim_scale: 0.50,
            water_accelerate: 4.0,
            water_friction: 1.0,
            water_sink_speed: 60.0,
            water_jump_forward_vel: 200.0,
            water_jump_up_vel: 350.0,

            fall_damage_min_speed: 520.0,
            fall_damage_severe_speed: 680.0,
            fall_damage_scale: 0.14,

            wall_jump_max_chain: 3,
            wall_jump_up_velocity: 270.0,
            wall_jump_normal_push: 200.0,
            wall_jump_look_influence: 0.0,
            wall_jump_probe_dist: 12.0,
            wall_jump_cooldown_ticks: 16,

            powerslide_min_speed: 300.0,
            powerslide_stop_speed: 300.0,
            powerslide_linear_decel: 150.0,
            powerslide_friction: 1.55,
            powerslide_steer_accel: 5.0,
            powerslide_entry_boost: 1.0,
            powerslide_slope_accel: 0.0,

            ledge_grab_enabled: true,
            ledge_grab_climb_speed: 70.0,
            ledge_grab_probe_dist: 2.0,

            infinite_stamina: false,
            stamina_max: 300.0,
            stamina_sprint_drain: 68.75,
            stamina_jump_cost: 36.0,
            stamina_walljump_cost: 36.0,
            stamina_crouch_init_cost: 30.0,
            stamina_slide_drain: 0.0,
            stamina_regen_idle: 60.0,
            stamina_regen_walk: 48.1,
            stamina_regen_run: 10.6,
            stamina_fatigue_taper_threshold: 75.0,
            stamina_exhausted_threshold: 0.15,

            jump_queue_ticks: 0,
            auto_hop_on_hold: false,
            snap_velocity_q3: true,
            view_height_instant_snap: true,
            wall_jump_requires_vz_le_zero: true,

            hull_mins: Vec3::new(-15.0, -15.0, -24.0),
            stand_hull_maxs: Vec3::new(15.0, 15.0, 45.0),
            crouch_hull_maxs: Vec3::new(15.0, 15.0, 24.0),
            stand_view_height: 38.0,
            crouch_view_height: 20.0,
        }
    }

    /// Urban Terror Jump Mode (`g_gametype 9`, `g_stamina 2`):
    /// Identical UrT 4.3 physics with infinite stamina for uninterrupted trick-jumping.
    pub fn urt_jump_mode() -> Self {
        let mut cfg = Self::urt_authentic();
        cfg.preset_name = "UrT Jump Mode (No Stamina)".to_string();
        cfg.infinite_stamina = true;
        cfg
    }

    /// Classic Quake III Arena (`g_speed 320`, pure arena baseline for comparison).
    pub fn quake3_classic() -> Self {
        let mut cfg = Self::urt_jump_mode();
        cfg.preset_name = "Quake III Classic (320 UPS)".to_string();
        cfg.friction = 6.0;
        cfg.ground_accelerate = 10.0;
        cfg.sprint_ground_accelerate = 10.0;
        cfg.run_speed = 320.0;
        cfg.sprint_speed = 320.0;
        cfg.powerslide_min_speed = 290.0;
        cfg.stand_hull_maxs = Vec3::new(15.0, 15.0, 32.0);
        cfg.crouch_hull_maxs = Vec3::new(15.0, 15.0, 16.0);
        cfg
    }
}
