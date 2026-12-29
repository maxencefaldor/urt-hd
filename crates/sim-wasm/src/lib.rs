use sim_core::{
    build_calibration_arena, pmove_step, ArenaDefinition, CollisionWorld, MovementMode,
    PhysicsConfig, PlayerInput, PlayerState, TICK_DT, TICK_RATE,
};
use wasm_bindgen::prelude::*;

/// Browser-side handle to the deterministic 125Hz Rust UrT simulation core.
#[wasm_bindgen]
pub struct SimWorld {
    arena: ArenaDefinition,
    world: CollisionWorld,
    cfg: PhysicsConfig,
    state: PlayerState,
}

#[wasm_bindgen]
impl SimWorld {
    /// Initializes the UrT Calibration Arena with authentic 125Hz UrT 4.3 physics.
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        let arena = build_calibration_arena();
        let world = CollisionWorld::new(arena.brushes.clone());
        let cfg = PhysicsConfig::urt_authentic();
        let state = PlayerState::spawn(arena.spawn_pos, arena.spawn_yaw, &cfg);
        Self {
            arena,
            world,
            cfg,
            state,
        }
    }

    pub fn tick_rate(&self) -> u32 {
        TICK_RATE
    }

    pub fn tick_dt(&self) -> f32 {
        TICK_DT
    }

    /// Executes exactly one deterministic 125Hz (`8ms`) movement tick.
    pub fn step(&mut self, forward: f32, right: f32, yaw: f32, pitch: f32, buttons: u32) {
        let input = PlayerInput {
            tick: self.state.tick.wrapping_add(1),
            forward,
            right,
            yaw,
            pitch,
            buttons,
        };
        pmove_step(&mut self.state, &input, &self.world, &self.cfg);
    }

    /// Packs the current player state + live strafe telemetry into a flat f32 buffer
    /// (zero JSON overhead on the 125Hz / 240Hz hot path).
    ///
    /// Layout (28 floats):
    /// [0..3]   pos (x, y, z) in Quake Units (Z-up)
    /// [3..6]   vel (x, y, z) in QU/s
    /// [6..8]   yaw, pitch (radians)
    /// [8]      view_height (QU)
    /// [9]      horizontal_speed (QU/s)
    /// [10]     peak_speed (QU/s)
    /// [11]     stamina
    /// [12]     effective_max_stamina
    /// [13]     wall_jumps_used
    /// [14]     wall_jump_max_chain
    /// [15]     mode (0=Grounded, 1=Airborne, 2=Powersliding, 3=LedgeGrab)
    /// [16]     on_ground (0 or 1)
    /// [17]     is_crouched (0 or 1)
    /// [18]     is_sprinting (0 or 1)
    /// [19]     is_exhausted (0 or 1)
    /// [20]     last_jump_distance (QU)
    /// [21]     optimal_strafe_angle_deg
    /// [22]     actual_strafe_angle_deg
    /// [23]     strafe_efficiency (0..1)
    /// [24]     just_jumped (0 or 1)
    /// [25]     just_wall_jumped (0 or 1)
    /// [26]     just_landed_speed (QU/s)
    /// [27]     tick
    pub fn snapshot_f32(&self) -> Vec<f32> {
        let mode_id = match self.state.mode {
            MovementMode::Grounded => 0.0,
            MovementMode::Airborne => 1.0,
            MovementMode::Powersliding => 2.0,
            MovementMode::LedgeGrab => 3.0,
        };
        vec![
            self.state.pos.x,
            self.state.pos.y,
            self.state.pos.z,
            self.state.vel.x,
            self.state.vel.y,
            self.state.vel.z,
            self.state.yaw,
            self.state.pitch,
            self.state.view_height,
            self.state.horizontal_speed,
            self.state.peak_speed,
            self.state.stamina,
            self.state.effective_max_stamina(&self.cfg),
            self.state.wall_jumps_used as f32,
            self.cfg.wall_jump_max_chain as f32,
            mode_id,
            if self.state.on_ground { 1.0 } else { 0.0 },
            if self.state.is_crouched { 1.0 } else { 0.0 },
            if self.state.is_sprinting { 1.0 } else { 0.0 },
            if self.state.is_exhausted { 1.0 } else { 0.0 },
            self.state.last_jump_distance,
            self.state.optimal_strafe_angle_deg,
            self.state.actual_strafe_angle_deg,
            self.state.strafe_efficiency,
            if self.state.just_jumped { 1.0 } else { 0.0 },
            if self.state.just_wall_jumped { 1.0 } else { 0.0 },
            self.state.just_landed_speed,
            self.state.tick as f32,
        ]
    }

    pub fn ground_material_id(&self) -> String {
        self.state.ground_material_id.clone()
    }

    pub fn respawn(&mut self) {
        self.state = PlayerState::spawn(self.arena.spawn_pos, self.arena.spawn_yaw, &self.cfg);
    }

    pub fn reset_peak_speed(&mut self) {
        self.state.peak_speed = self.state.horizontal_speed;
        self.state.last_jump_distance = 0.0;
    }

    /// Exports the exact collision brush geometry + semantic material IDs for rendering.
    pub fn arena_json(&self) -> Result<String, JsValue> {
        serde_json::to_string(&self.arena).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    pub fn config_json(&self) -> Result<String, JsValue> {
        serde_json::to_string(&self.cfg).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    pub fn set_config_json(&mut self, json: &str) -> Result<(), JsValue> {
        let parsed: PhysicsConfig =
            serde_json::from_str(json).map_err(|e| JsValue::from_str(&e.to_string()))?;
        self.cfg = parsed;
        if self.cfg.infinite_stamina {
            self.state.stamina = self.cfg.stamina_max;
            self.state.is_exhausted = false;
        }
        Ok(())
    }

    /// Switches between built-in verified physics presets ("urt_authentic", "urt_jump_mode", "quake3_classic").
    pub fn apply_preset(&mut self, preset: &str) -> Result<String, JsValue> {
        self.cfg = match preset {
            "urt_jump_mode" => PhysicsConfig::urt_jump_mode(),
            "quake3_classic" => PhysicsConfig::quake3_classic(),
            _ => PhysicsConfig::urt_authentic(),
        };
        if self.cfg.infinite_stamina {
            self.state.stamina = self.cfg.stamina_max;
            self.state.is_exhausted = false;
        }
        self.config_json()
    }
}

impl Default for SimWorld {
    fn default() -> Self {
        Self::new()
    }
}
