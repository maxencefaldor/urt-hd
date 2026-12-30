use crate::arena::{build_calibration_arena, ArenaDefinition};
use crate::collision::{CollisionWorld, LiquidVolume, PushTrigger};
use crate::combat::{
    build_calibration_bots, detonate_explosive, BotEntity, HitZone, ImpactDecal, KillFeedEntry,
    Projectile, ProjectileKind, SmokeCloud, TracerSegment, BANDAGE_TICKS_MEDKIT,
    BANDAGE_TICKS_STANDARD, BLEED_INTERVAL_TICKS, HE_FUSE_TICKS, HK69_FUSE_TICKS,
    SMOKE_FUSE_TICKS, THROWN_KNIFE_MAX_TICKS,
};
use crate::config::{PhysicsConfig, TICK_DT};
use crate::events::SimEvent;
use crate::input::{buttons, PlayerInput};
use crate::math::{angle_vectors, clip_velocity, Aabb, Vec3};
use crate::pmove::pmove_step_with_events;
use crate::state::{MovementMode, PlayerState};
use crate::weapons::{
    weapon_spec, FireMode, GearItem, GrenadeType, Loadout, SlotAmmoState, WeaponId,
    WeaponRuntimeState, WeaponSpec,
};
use serde::{Deserialize, Serialize};

const MAX_DECALS: usize = 64;
const MAX_KILL_FEED: usize = 8;
const TRACER_LIFETIME_TICKS: u16 = 12;
const DECAL_LIFETIME_TICKS: u16 = 1875; // 15s

/// Saved UrT Jump Mode checkpoint position & orientation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JumpCheckpoint {
    pub pos: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub is_crouched: bool,
}

/// Native BSP `trigger_teleport` volume in Quake Units (Z-up) for jump maps (e.g. `ut42_bstjumps_u2`).
/// When the player's bounding hull intersects `[min, max]`, the player is immediately teleported
/// to `(dest_pos, dest_yaw)` with velocity zeroed cleanly.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TeleporterVolume {
    pub min: Vec3,
    pub max: Vec3,
    pub dest_pos: Vec3,
    pub dest_yaw: f32,
}

impl TeleporterVolume {
    #[inline]
    pub fn bounds(&self) -> Aabb {
        Aabb::new(self.min, self.max)
    }
}

/// High-level deterministic game world shared by WASM client and authoritative server.
/// Owns movement physics, all 17 UrT weapons & gear, projectiles, tactical smoke,
/// locational combat bots, bleeding/bandaging, event stream, and Jump Mode checkpoints.
#[derive(Clone, Debug)]
pub struct GameWorld {
    pub arena: ArenaDefinition,
    pub world: CollisionWorld,
    pub cfg: PhysicsConfig,
    pub player: PlayerState,
    pub loadout: Loadout,
    pub weapon_state: WeaponRuntimeState,
    pub bots: Vec<BotEntity>,
    pub projectiles: Vec<Projectile>,
    pub smoke_clouds: Vec<SmokeCloud>,
    pub tracers: Vec<TracerSegment>,
    pub decals: Vec<ImpactDecal>,
    pub kill_feed: Vec<KillFeedEntry>,
    pub events: Vec<SimEvent>,

    // Jump Mode checkpoint, native BSP teleporters, push jump-pads & timer
    pub teleporters: Vec<TeleporterVolume>,
    pub push_triggers: Vec<PushTrigger>,
    pub noclip: bool,
    pub god_mode: bool,
    pub checkpoint: Option<JumpCheckpoint>,
    pub jump_timer_ticks: u32,
    pub jump_timer_running: bool,

    // Live combat counters & HUD hit-marker state
    pub player_kills: u32,
    pub player_headshots: u32,
    pub hit_marker_ticks: u16,
    pub hit_marker_headshot: bool,
    pub hit_marker_kill: bool,

    next_entity_id: u32,
    rng_state: u64,
    bleed_tick_accum: u16,
    shot_counter: u32,
}

impl Default for GameWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl GameWorld {
    /// Initializes the UrT Calibration Yard with UrT 4.3 Authentic physics, default loadout, and 6 bots.
    pub fn new() -> Self {
        let arena = build_calibration_arena();
        let cfg = PhysicsConfig::urt_authentic();
        let mut gw = Self::with_arena_and_config(arena, cfg);
        gw.bots = build_calibration_bots();
        gw
    }

    /// Initializes a `GameWorld` with custom arena geometry & physics configuration (no default bots).
    pub fn with_arena_and_config(arena: ArenaDefinition, cfg: PhysicsConfig) -> Self {
        let world = CollisionWorld::new(arena.brushes.clone());
        let player = PlayerState::spawn(arena.spawn_pos, arena.spawn_yaw, &cfg);
        let loadout = Loadout::default();
        let weapon_state = WeaponRuntimeState::from_loadout(&loadout);
        Self {
            arena,
            world,
            cfg,
            player,
            loadout,
            weapon_state,
            bots: Vec::new(),
            projectiles: Vec::new(),
            smoke_clouds: Vec::new(),
            tracers: Vec::new(),
            decals: Vec::new(),
            kill_feed: Vec::new(),
            events: Vec::new(),
            teleporters: Vec::new(),
            push_triggers: Vec::new(),
            noclip: false,
            god_mode: false,
            checkpoint: None,
            jump_timer_ticks: 0,
            jump_timer_running: true,
            player_kills: 0,
            player_headshots: 0,
            hit_marker_ticks: 0,
            hit_marker_headshot: false,
            hit_marker_kill: false,
            next_entity_id: 1,
            rng_state: 0x9E37_79B9_7F4A_7C15,
            bleed_tick_accum: 0,
            shot_counter: 0,
        }
    }

    #[inline]
    fn alloc_id(&mut self) -> u32 {
        let id = self.next_entity_id;
        self.next_entity_id = self.next_entity_id.wrapping_add(1).max(1);
        id
    }

    /// Deterministic xorshift64 float in `[-1.0, 1.0]`.
    #[inline]
    fn next_rand_signed(&mut self) -> f32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        let norm = ((x >> 40) as f32) / ((1u32 << 24) as f32); // [0, 1)
        norm * 2.0 - 1.0
    }

    /// Current player camera / eye position in Quake Units.
    #[inline]
    pub fn eye_position(&self) -> Vec3 {
        Vec3::new(
            self.player.pos.x,
            self.player.pos.y,
            self.player.pos.z + self.player.view_height,
        )
    }

    #[inline]
    pub fn active_weapon_spec(&self) -> WeaponSpec {
        self.weapon_state.active_spec()
    }

    #[inline]
    pub fn current_zoom_factor(&self) -> f32 {
        self.weapon_state.current_zoom_factor()
    }

    /// Drains all discrete simulation & audio events emitted since the last call.
    pub fn take_events(&mut self) -> Vec<SimEvent> {
        std::mem::take(&mut self.events)
    }

    /// Switches to a populated weapon slot (`0`=Primary, `1`=Secondary, `2`=Sidearm, `3`=Knife).
    pub fn select_weapon_slot(&mut self, slot: u8) -> bool {
        if !self.weapon_state.slots.iter().any(|s| s.slot == slot) {
            return false;
        }
        if self.weapon_state.active_slot != slot {
            self.weapon_state.active_slot = slot;
            self.weapon_state.reload_ticks_remaining = 0;
            self.weapon_state.reload_total_ticks = 0;
            self.weapon_state.burst_shots_remaining = 0;
            self.weapon_state.scope_stage = 0;
            self.weapon_state.fire_cooldown_ticks = self.weapon_state.fire_cooldown_ticks.max(18);
            self.weapon_state.refresh_attachments(&self.loadout);
        }
        true
    }

    /// Equips any of the 17 UrT weapons into its canonical slot with fresh ammo and selects it.
    pub fn equip_weapon(&mut self, weapon_id: WeaponId) {
        let slot = weapon_id.default_slot();
        match slot {
            0 => self.loadout.primary = weapon_id,
            1 => self.loadout.secondary = Some(weapon_id),
            2 => self.loadout.sidearm = weapon_id,
            _ => {}
        }

        let extra = self.loadout.has_gear(GearItem::ExtraAmmo);
        let fresh = SlotAmmoState::full_for(slot, weapon_id, extra);
        if let Some(existing) = self.weapon_state.slots.iter_mut().find(|s| s.slot == slot) {
            *existing = fresh;
        } else {
            self.weapon_state.slots.push(fresh);
            self.weapon_state.slots.sort_by_key(|s| s.slot);
        }

        self.weapon_state.active_slot = slot;
        self.weapon_state.reload_ticks_remaining = 0;
        self.weapon_state.reload_total_ticks = 0;
        self.weapon_state.burst_shots_remaining = 0;
        self.weapon_state.fire_cooldown_ticks = 0;
        self.weapon_state.scope_stage = 0;
        self.weapon_state.refresh_attachments(&self.loadout);
    }

    /// Updates the player's gear (up to 3 unique UrT gear items) and refreshes active attachments/ammo.
    pub fn set_gear(&mut self, gear_list: Vec<GearItem>) {
        let had_extra = self.loadout.has_gear(GearItem::ExtraAmmo);
        self.loadout.set_gear(gear_list);
        let has_extra = self.loadout.has_gear(GearItem::ExtraAmmo);

        if has_extra != had_extra {
            for slot_state in &mut self.weapon_state.slots {
                let spec = weapon_spec(slot_state.weapon_id);
                if spec.reserve_mags == 0 {
                    continue;
                }
                if has_extra {
                    slot_state.reserve = slot_state.reserve.saturating_add(spec.mag_size);
                } else {
                    let normal_cap = spec.mag_size.saturating_mul(spec.reserve_mags);
                    slot_state.reserve = slot_state.reserve.min(normal_cap);
                }
            }
            if has_extra {
                match self.loadout.grenade {
                    GrenadeType::He => self.weapon_state.he_grenades = self.weapon_state.he_grenades.saturating_add(1),
                    GrenadeType::Smoke => self.weapon_state.smoke_grenades = self.weapon_state.smoke_grenades.saturating_add(1),
                }
            }
        }

        self.weapon_state.refresh_attachments(&self.loadout);
    }

    pub fn set_grenade_type(&mut self, grenade: GrenadeType) {
        self.loadout.grenade = grenade;
        let extra_nade = if self.loadout.has_gear(GearItem::ExtraAmmo) {
            1
        } else {
            0
        };
        let (he, smoke) = match grenade {
            GrenadeType::He => (2 + extra_nade, 1),
            GrenadeType::Smoke => (1, 2 + extra_nade),
        };
        self.weapon_state.he_grenades = he;
        self.weapon_state.smoke_grenades = smoke;
    }

    /// Cycles fire mode (`Auto -> Burst -> Semi`) through the active weapon's supported modes.
    pub fn toggle_fire_mode(&mut self) -> FireMode {
        let spec = self.weapon_state.active_spec();
        let slot = self.weapon_state.active_slot_state_mut();
        if spec.supported_fire_modes.len() <= 1 {
            return slot.fire_mode;
        }
        let cur_idx = spec
            .supported_fire_modes
            .iter()
            .position(|&m| m == slot.fire_mode)
            .unwrap_or(0);
        let next_idx = (cur_idx + 1) % spec.supported_fire_modes.len();
        slot.fire_mode = spec.supported_fire_modes[next_idx];
        slot.fire_mode
    }

    /// Cycles ADS / optical scope stage (`0 -> 1 -> ... -> 0`).
    pub fn toggle_ads(&mut self) -> u8 {
        let spec = self.weapon_state.active_spec();
        if spec.id == WeaponId::Knife || spec.id == WeaponId::Hk69 {
            self.weapon_state.scope_stage = 0;
            return 0;
        }
        let max_stage = if spec.scope_levels.is_empty() {
            1u8
        } else {
            spec.scope_levels.len() as u8
        };
        self.weapon_state.scope_stage = (self.weapon_state.scope_stage + 1) % (max_stage + 1);
        self.weapon_state.scope_stage
    }

    /// Starts reloading the active weapon if magazine is below full and reserve ammo exists.
    pub fn start_reload(&mut self) -> bool {
        if self.weapon_state.reload_ticks_remaining > 0
            || self.weapon_state.bandage_ticks_remaining > 0
        {
            return false;
        }
        let spec = self.weapon_state.active_spec();
        if spec.reload_ticks == 0 {
            return false;
        }
        let slot = self.weapon_state.active_slot_state();
        if slot.mag >= spec.mag_size || slot.reserve == 0 {
            return false;
        }
        self.weapon_state.reload_ticks_remaining = spec.reload_ticks;
        self.weapon_state.reload_total_ticks = spec.reload_ticks;
        self.weapon_state.burst_shots_remaining = 0;
        self.weapon_state.scope_stage = 0;
        self.events.push(SimEvent::Reload);
        true
    }

    /// Starts UrT bandaging (stops bleeding, clears leg limp, heals up to 50 HP or 90 HP with Medkit).
    pub fn start_bandage(&mut self) -> bool {
        if self.weapon_state.bandage_ticks_remaining > 0 {
            return false;
        }
        let has_medkit = self.loadout.has_gear(GearItem::Medkit);
        let heal_cap = if has_medkit { 90.0 } else { 50.0 };
        let needs_bandage = self.player.bleed_stacks > 0
            || self.player.limp_ticks > 0
            || self.player.leg_wound
            || self.player.health < heal_cap;
        if !needs_bandage {
            return false;
        }
        let ticks = if has_medkit {
            BANDAGE_TICKS_MEDKIT
        } else {
            BANDAGE_TICKS_STANDARD
        };
        self.weapon_state.bandage_ticks_remaining = ticks;
        self.weapon_state.bandage_total_ticks = ticks;
        self.weapon_state.reload_ticks_remaining = 0;
        self.weapon_state.burst_shots_remaining = 0;
        self.weapon_state.scope_stage = 0;
        true
    }

    /// Throws either a Smoke Grenade (`is_smoke = true`) or HE Grenade (`is_smoke = false`).
    pub fn throw_grenade(&mut self, is_smoke: bool) -> bool {
        if is_smoke {
            if self.weapon_state.smoke_grenades == 0 {
                return false;
            }
            self.weapon_state.smoke_grenades -= 1;
        } else {
            if self.weapon_state.he_grenades == 0 {
                return false;
            }
            self.weapon_state.he_grenades -= 1;
        }

        let (fwd, _, _) = angle_vectors(self.player.yaw, self.player.pitch);
        let eye = self.eye_position();
        let spawn_target = eye.add(fwd.mul(18.0));
        let spawn_tr = self.world.ray_trace(eye, spawn_target);
        let spawn_pos = if spawn_tr.fraction < 1.0 {
            eye.lerp(spawn_target, (spawn_tr.fraction - 0.1).max(0.0))
        } else {
            spawn_target
        };

        let vel = fwd
            .mul(620.0)
            .add(Vec3::new(0.0, 0.0, 140.0))
            .add(self.player.vel.mul(0.25));
        let id = self.alloc_id();
        self.projectiles.push(Projectile {
            id,
            kind: if is_smoke {
                ProjectileKind::SmokeGrenade
            } else {
                ProjectileKind::HeGrenade
            },
            owner_id: 0,
            pos: spawn_pos,
            vel,
            fuse_ticks: if is_smoke {
                SMOKE_FUSE_TICKS
            } else {
                HE_FUSE_TICKS
            },
            age_ticks: 0,
            bounces: 0,
            active: true,
        });
        true
    }

    /// Toggles Tactical Goggles (night-vision / thermal outline mode) if equipped in gear.
    pub fn toggle_tac_goggles(&mut self) -> bool {
        if !self.loadout.has_gear(GearItem::TacGoggles) {
            self.weapon_state.tac_goggles_active = false;
            return false;
        }
        self.weapon_state.tac_goggles_active = !self.weapon_state.tac_goggles_active;
        self.weapon_state.tac_goggles_active
    }

    /// Saves the current player pose as a Jump Mode checkpoint.
    pub fn save_checkpoint(&mut self) {
        self.checkpoint = Some(JumpCheckpoint {
            pos: self.player.pos,
            yaw: self.player.yaw,
            pitch: self.player.pitch,
            is_crouched: self.player.is_crouched,
        });
    }

    /// Teleports back to the saved Jump Mode checkpoint with crisp reset velocity & full stamina.
    pub fn load_checkpoint(&mut self) -> bool {
        let Some(cp) = self.checkpoint.clone() else {
            return false;
        };
        self.player.pos = cp.pos;
        self.player.vel = Vec3::ZERO;
        self.player.yaw = cp.yaw;
        self.player.pitch = cp.pitch;
        self.player.is_crouched = cp.is_crouched;
        self.player.stamina = self.cfg.stamina_max;
        self.player.is_exhausted = false;
        self.player.health = 100.0;
        self.player.bleed_stacks = 0;
        self.player.limp_ticks = 0;
        self.player.landing_slow_ticks = 0;
        self.player.wall_jumps_used = 0;
        self.player.wall_jump_cooldown = 0;
        self.player.mode = MovementMode::Airborne;
        self.player.on_ground = false;
        self.player.tracking_jump = false;
        self.weapon_state.bandage_ticks_remaining = 0;
        true
    }

    /// Respawns the player cleanly at the arena spawn point with full ammo, stamina, and health.
    pub fn respawn(&mut self) {
        self.player = PlayerState::spawn(self.arena.spawn_pos, self.arena.spawn_yaw, &self.cfg);
        self.weapon_state = WeaponRuntimeState::from_loadout(&self.loadout);
        self.bleed_tick_accum = 0;
        self.jump_timer_ticks = 0;
        self.jump_timer_running = true;
    }

    pub fn reset_peak_speed(&mut self) {
        self.player.peak_speed = self.player.horizontal_speed;
        self.player.last_jump_distance = 0.0;
    }

    pub fn reset_jump_timer(&mut self) {
        self.jump_timer_ticks = 0;
        self.jump_timer_running = true;
    }

    pub fn set_config(&mut self, cfg: PhysicsConfig) {
        self.cfg = cfg;
        if self.cfg.infinite_stamina {
            self.player.stamina = self.cfg.stamina_max;
            self.player.is_exhausted = false;
        }
    }

    pub fn apply_preset(&mut self, preset: &str) {
        let cfg = match preset {
            "urt_jump_mode" => PhysicsConfig::urt_jump_mode(),
            "quake3_classic" => PhysicsConfig::quake3_classic(),
            _ => PhysicsConfig::urt_authentic(),
        };
        self.set_config(cfg);
    }

    pub fn set_teleporters(&mut self, teleporters: Vec<TeleporterVolume>) {
        self.teleporters = teleporters;
    }

    pub fn set_liquid_volumes(&mut self, liquid_volumes: Vec<LiquidVolume>) {
        self.world.set_liquid_volumes(liquid_volumes);
    }

    pub fn set_push_triggers(&mut self, push_triggers: Vec<PushTrigger>) {
        self.push_triggers = push_triggers;
    }

    pub fn set_noclip(&mut self, enabled: bool) {
        if self.noclip == enabled {
            return;
        }
        self.noclip = enabled;
        self.player.vel = Vec3::ZERO;
        self.player.horizontal_speed = 0.0;
        self.player.on_ground = false;
        self.player.mode = MovementMode::Airborne;
    }

    pub fn set_god_mode(&mut self, enabled: bool) {
        self.god_mode = enabled;
        if enabled {
            self.player.health = 100.0;
            self.player.bleed_stacks = 0;
            self.player.limp_ticks = 0;
            self.player.stamina = self.cfg.stamina_max;
            self.player.is_exhausted = false;
        }
    }

    /// Executes one complete deterministic 125Hz (`8ms`) world simulation tick.
    pub fn step_tick(&mut self, input: &PlayerInput) {
        let dt = TICK_DT;

        // 1. Sync weapon weight speed multiplier and run UrT 4.3 movement physics (or free-fly noclip)
        if self.noclip {
            self.step_noclip(input, dt);
        } else {
            self.player.weapon_speed_mult = self.weapon_state.active_spec().weight_speed_mult;
            pmove_step_with_events(
                &mut self.player,
                input,
                &self.world,
                &self.cfg,
                &mut self.events,
            );
            self.check_teleporters();
            self.check_push_triggers();
        }

        if self.god_mode {
            self.player.health = 100.0;
            self.player.bleed_stacks = 0;
            self.player.limp_ticks = 0;
            self.player.leg_wound = false;
            self.player.stamina = self.cfg.stamina_max;
            self.player.is_exhausted = false;
        }

        if self.jump_timer_running {
            self.jump_timer_ticks = self.jump_timer_ticks.saturating_add(1);
        }

        if self.hit_marker_ticks > 0 {
            self.hit_marker_ticks -= 1;
        }

        // 2. Player bleeding & bandaging
        self.step_player_medical(input);

        // 3. Weapon actions, firing, reload, recoil recovery, and dynamic spread
        self.step_weapons(input, dt);

        // 4. Patrolling combat targets / bots
        self.step_bots(dt);

        // 5. Projectiles (HE, Smoke, HK69 40mm, Thrown Knives)
        self.step_projectiles(dt);

        // 6. Smoke clouds, tracers & decals aging
        self.smoke_clouds.retain_mut(|cloud| cloud.step_tick());
        self.tracers.retain_mut(|t| {
            t.age_ticks = t.age_ticks.saturating_add(1);
            t.age_ticks < t.max_ticks
        });
        self.decals.retain_mut(|d| {
            d.age_ticks = d.age_ticks.saturating_add(1);
            d.age_ticks < d.max_ticks
        });

        // Keep kill feed bounded
        if self.kill_feed.len() > MAX_KILL_FEED {
            let excess = self.kill_feed.len() - MAX_KILL_FEED;
            self.kill_feed.drain(0..excess);
        }
    }

    fn step_noclip(&mut self, input: &PlayerInput, dt: f32) {
        self.player.tick = input.tick;
        self.player.yaw = input.yaw;
        self.player.pitch = input.pitch.clamp(-1.5533, 1.5533);
        self.player.just_jumped = false;
        self.player.just_wall_jumped = false;
        self.player.just_landed_speed = 0.0;
        self.player.on_ground = false;
        self.player.mode = MovementMode::Airborne;

        let (fwd, right, _) = angle_vectors(self.player.yaw, self.player.pitch);
        let mut wish = fwd
            .mul(input.forward.clamp(-1.0, 1.0))
            .add(right.mul(input.right.clamp(-1.0, 1.0)));
        if input.has_button(buttons::JUMP) {
            wish.z += 1.0;
        }
        if input.has_button(buttons::CROUCH) {
            wish.z -= 1.0;
        }

        let fly_speed = if input.has_button(buttons::SPRINT) {
            960.0
        } else {
            480.0
        };
        let vel = wish.normalize_or_zero().mul(fly_speed);
        self.player.vel = vel;
        self.player.pos = self.player.pos.add(vel.mul(dt));
        self.player.horizontal_speed = vel.length_2d();
        self.player.view_height = self.cfg.stand_view_height;
    }

    fn check_teleporters(&mut self) -> bool {
        if self.teleporters.is_empty() {
            return false;
        }
        let player_aabb = Aabb::new(
            self.player.pos.add(self.cfg.hull_mins),
            self.player.pos.add(self.player.current_hull_maxs(&self.cfg)),
        );
        for tp in &self.teleporters {
            if player_aabb.intersects(tp.bounds()) {
                self.player.pos = tp.dest_pos;
                self.player.yaw = tp.dest_yaw;
                self.player.vel = Vec3::ZERO;
                self.player.horizontal_speed = 0.0;
                self.player.on_ground = false;
                self.player.mode = MovementMode::Airborne;
                self.player.wall_jumps_used = 0;
                self.player.wall_jump_cooldown = 0;
                self.player.landing_slow_ticks = 0;
                self.player.tracking_jump = false;
                self.player.waterjump_time_ms = 0;
                return true;
            }
        }
        false
    }

    fn check_push_triggers(&mut self) -> bool {
        if self.push_triggers.is_empty() {
            return false;
        }
        let player_aabb = Aabb::new(
            self.player.pos.add(self.cfg.hull_mins),
            self.player.pos.add(self.player.current_hull_maxs(&self.cfg)),
        );
        for trigger in &self.push_triggers {
            if player_aabb.intersects(trigger.bounds) {
                self.player.vel = trigger.launch_vel;
                self.player.horizontal_speed = trigger.launch_vel.length_2d();
                self.player.on_ground = false;
                self.player.has_ground_plane = false;
                self.player.has_ground_entity = false;
                self.player.mode = MovementMode::Airborne;
                self.player.jump_held = false;
                self.player.jump_queue_remaining = 0;
                self.player.wall_jumps_used = 0;
                self.player.wall_jump_cooldown = 0;
                self.player.waterjump_time_ms = 0;
                return true;
            }
        }
        false
    }

    fn step_player_medical(&mut self, input: &PlayerInput) {
        if input.has_button(buttons::BANDAGE) && self.weapon_state.bandage_ticks_remaining == 0 {
            self.start_bandage();
        }

        if self.weapon_state.bandage_ticks_remaining > 0 {
            self.weapon_state.bandage_ticks_remaining -= 1;
            if self.weapon_state.bandage_ticks_remaining == 0 {
                let has_medkit = self.loadout.has_gear(GearItem::Medkit);
                let heal_cap = if has_medkit { 90.0 } else { 50.0 };
                let heal_amount = if has_medkit { 50.0 } else { 20.0 };
                self.player.bleed_stacks = 0;
                self.player.limp_ticks = 0;
                self.player.leg_wound = false;
                self.bleed_tick_accum = 0;
                if self.player.health < heal_cap {
                    self.player.health = (self.player.health + heal_amount).min(heal_cap);
                }
                self.events.push(SimEvent::BandageComplete);
            }
            return;
        }

        // Progressive bleed tick drain (pauses while actively bandaging)
        if self.player.bleed_stacks > 0 && !self.cfg.infinite_stamina {
            self.bleed_tick_accum += 1;
            if self.bleed_tick_accum >= BLEED_INTERVAL_TICKS {
                self.bleed_tick_accum = 0;
                let drain = (self.player.bleed_stacks as f32) * 1.5;
                self.player.health = (self.player.health - drain).max(0.0);
                self.events.push(SimEvent::BleedTick);
            }
        } else {
            self.bleed_tick_accum = 0;
        }
    }

    fn step_weapons(&mut self, input: &PlayerInput, dt: f32) {
        // Tick timers
        if self.weapon_state.fire_cooldown_ticks > 0 {
            self.weapon_state.fire_cooldown_ticks -= 1;
        }
        if self.weapon_state.burst_delay_ticks > 0 {
            self.weapon_state.burst_delay_ticks -= 1;
        }

        // Smooth recoil recovery
        let recover = (10.0 * dt).min(1.0);
        self.weapon_state.recoil_pitch_offset *= 1.0 - recover;
        self.weapon_state.recoil_yaw_offset *= 1.0 - recover;
        if self.weapon_state.recoil_pitch_offset.abs() < 1e-5 {
            self.weapon_state.recoil_pitch_offset = 0.0;
        }
        if self.weapon_state.recoil_yaw_offset.abs() < 1e-5 {
            self.weapon_state.recoil_yaw_offset = 0.0;
        }

        // Reload completion
        if self.weapon_state.reload_ticks_remaining > 0 {
            self.weapon_state.reload_ticks_remaining -= 1;
            if self.weapon_state.reload_ticks_remaining == 0 {
                let spec = self.weapon_state.active_spec();
                let slot = self.weapon_state.active_slot_state_mut();
                let needed = spec.mag_size.saturating_sub(slot.mag);
                let taken = needed.min(slot.reserve);
                slot.mag = slot.mag.saturating_add(taken);
                slot.reserve = slot.reserve.saturating_sub(taken);
            }
        }

        // Compute live dynamic spread
        let spec = self.weapon_state.active_spec();
        let speed_ratio = (self.player.horizontal_speed / self.cfg.sprint_speed.max(1.0)).clamp(0.0, 1.5);
        let laser_mult = if self.weapon_state.laser_active { 0.65 } else { 1.0 };
        let crouch_mult = if self.player.is_crouched { 0.78 } else { 1.0 };
        let mut spread = (spec.base_spread + spec.move_spread * speed_ratio) * laser_mult * crouch_mult;
        if !self.player.on_ground && self.player.mode != MovementMode::Ladder {
            spread += spec.jump_spread;
        }
        // Authentic sniper hipfire penalty vs pinpoint scope precision
        let is_sniper = matches!(spec.id, WeaponId::Sr8 | WeaponId::Psg1);
        if is_sniper {
            if self.weapon_state.scope_stage == 0 {
                spread += 0.045;
            } else {
                spread = spec.base_spread + if !self.player.on_ground { spec.jump_spread } else { spec.move_spread * speed_ratio * 0.65 };
            }
        } else if self.weapon_state.scope_stage > 0 {
            spread *= 0.55;
        }
        self.weapon_state.current_spread = spread;

        // Edge-triggered weapon utility buttons
        let fire_mode_pressed = input.has_button(buttons::FIRE_MODE);
        if fire_mode_pressed && !self.weapon_state.fire_mode_held {
            self.toggle_fire_mode();
        }
        self.weapon_state.fire_mode_held = fire_mode_pressed;

        if input.has_button(buttons::RELOAD) {
            self.start_reload();
        }

        let nade_pressed = input.has_button(buttons::THROW_GRENADE);
        if nade_pressed && !self.weapon_state.throw_grenade_held {
            let is_smoke = self.loadout.grenade == GrenadeType::Smoke;
            self.throw_grenade(is_smoke);
        }
        self.weapon_state.throw_grenade_held = nade_pressed;

        let alt_pressed = input.has_button(buttons::ALT_FIRE);
        let fresh_alt = alt_pressed && !self.weapon_state.alt_fire_held;
        self.weapon_state.alt_fire_held = alt_pressed;

        let fire_pressed = input.has_button(buttons::FIRE);
        let fresh_fire = fire_pressed && !self.weapon_state.fire_held;
        self.weapon_state.fire_held = fire_pressed;

        // Cannot shoot or ADS while bandaging or climbing a ladder
        if self.weapon_state.bandage_ticks_remaining > 0 || self.player.mode == MovementMode::Ladder {
            return;
        }

        if fresh_alt {
            if spec.id == WeaponId::Knife {
                if self.weapon_state.fire_cooldown_ticks == 0 {
                    self.throw_knife();
                }
            } else {
                self.toggle_ads();
            }
        }

        // Cannot shoot while reloading
        if self.weapon_state.reload_ticks_remaining > 0 {
            return;
        }

        // Continue queued 3-round burst shots
        if self.weapon_state.burst_shots_remaining > 0 && self.weapon_state.burst_delay_ticks == 0 {
            let has_ammo = self.weapon_state.active_slot_state().mag > 0;
            if has_ammo {
                self.weapon_state.burst_shots_remaining -= 1;
                self.weapon_state.burst_delay_ticks = 7;
                self.execute_shot();
                if self.weapon_state.burst_shots_remaining == 0 {
                    self.weapon_state.fire_cooldown_ticks = spec.fire_interval_ticks.saturating_mul(2);
                }
                return;
            } else {
                self.weapon_state.burst_shots_remaining = 0;
            }
        }

        // Trigger new shot according to active fire mode
        let mode = self.weapon_state.active_slot_state().fire_mode;
        let wants_fire = match mode {
            FireMode::Auto => fire_pressed,
            FireMode::Semi | FireMode::Burst => fresh_fire,
        };

        if wants_fire && self.weapon_state.fire_cooldown_ticks == 0 {
            if spec.id != WeaponId::Knife && self.weapon_state.active_slot_state().mag == 0 {
                self.start_reload();
                return;
            }
            self.execute_shot();
            if mode == FireMode::Burst && self.weapon_state.active_slot_state().mag > 0 {
                self.weapon_state.burst_shots_remaining = 2;
                self.weapon_state.burst_delay_ticks = 7;
            }
        }
    }

    fn throw_knife(&mut self) {
        let slot = self.weapon_state.active_slot_state_mut();
        if slot.weapon_id != WeaponId::Knife || slot.mag == 0 {
            return;
        }
        slot.mag -= 1;
        self.weapon_state.fire_cooldown_ticks = 45;

        let (fwd, _, _) = angle_vectors(self.player.yaw, self.player.pitch);
        let eye = self.eye_position();
        let spawn_target = eye.add(fwd.mul(14.0));
        let spawn_tr = self.world.ray_trace(eye, spawn_target);
        let spawn_pos = if spawn_tr.fraction < 1.0 {
            eye.lerp(spawn_target, (spawn_tr.fraction - 0.1).max(0.0))
        } else {
            spawn_target
        };

        let id = self.alloc_id();
        self.projectiles.push(Projectile {
            id,
            kind: ProjectileKind::ThrownKnife,
            owner_id: 0,
            pos: spawn_pos,
            vel: fwd.mul(1080.0).add(Vec3::new(0.0, 0.0, 35.0)),
            fuse_ticks: THROWN_KNIFE_MAX_TICKS,
            age_ticks: 0,
            bounces: 0,
            active: true,
        });
        self.events.push(SimEvent::WeaponFire {
            weapon_id: WeaponId::Knife,
            silenced: true,
        });
    }

    fn execute_shot(&mut self) {
        let spec = self.weapon_state.active_spec();
        if spec.id != WeaponId::Knife {
            let slot = self.weapon_state.active_slot_state_mut();
            if slot.mag == 0 {
                return;
            }
            slot.mag -= 1;
        }

        self.shot_counter = self.shot_counter.wrapping_add(1);
        self.weapon_state.fire_cooldown_ticks = spec.fire_interval_ticks;

        let silenced = self.weapon_state.silencer_active;
        let recoil_mult = if silenced { 0.88 } else { 1.0 };

        self.events.push(SimEvent::WeaponFire {
            weapon_id: spec.id,
            silenced,
        });

        // HK69 40mm Grenade Launcher fires a bouncing/impact explosive projectile
        if spec.is_projectile && spec.id == WeaponId::Hk69 {
            let (fwd, _, _) = angle_vectors(
                self.player.yaw + self.weapon_state.recoil_yaw_offset,
                (self.player.pitch + self.weapon_state.recoil_pitch_offset).clamp(-1.55, 1.55),
            );
            let eye = self.eye_position();
            let spawn_target = eye.add(fwd.mul(18.0));
            let spawn_tr = self.world.ray_trace(eye, spawn_target);
            let spawn_pos = if spawn_tr.fraction < 1.0 {
                eye.lerp(spawn_target, (spawn_tr.fraction - 0.1).max(0.0))
            } else {
                spawn_target
            };
            let id = self.alloc_id();
            self.projectiles.push(Projectile {
                id,
                kind: ProjectileKind::Hk69Grenade,
                owner_id: 0,
                pos: spawn_pos,
                vel: fwd.mul(920.0).add(Vec3::new(0.0, 0.0, 75.0)),
                fuse_ticks: HK69_FUSE_TICKS,
                age_ticks: 0,
                bounces: 0,
                active: true,
            });
            self.weapon_state.recoil_pitch_offset =
                (self.weapon_state.recoil_pitch_offset + spec.recoil_pitch).min(0.28);
            return;
        }

        // Hitscan firearms (all bullets / SPAS-12 8-pellet blast / Knife melee slash)
        let eye = self.eye_position();
        let spread = self.weapon_state.current_spread;
        let base_yaw = self.player.yaw + self.weapon_state.recoil_yaw_offset;
        let base_pitch = (self.player.pitch + self.weapon_state.recoil_pitch_offset).clamp(-1.55, 1.55);

        let mut any_hit = false;
        let mut any_headshot = false;
        let mut any_kill = false;

        for pellet_idx in 0..spec.pellets.max(1) {
            let (dyaw, dpitch) = if spread > 1e-6 {
                // Keep first pellet of pinpoint sniper / single shots cleanly within spread cone
                let rx = self.next_rand_signed();
                let ry = self.next_rand_signed();
                let r_scale = if spec.pellets > 1 && pellet_idx == 0 {
                    0.35
                } else {
                    1.0
                };
                (rx * spread * r_scale, ry * spread * r_scale)
            } else {
                (0.0, 0.0)
            };

            let (shot_dir, _, _) = angle_vectors(base_yaw + dyaw, (base_pitch + dpitch).clamp(-1.55, 1.55));
            let pen_hits = self
                .world
                .ray_trace_penetration(eye, shot_dir, spec.max_range, spec.penetration_power);

            let bullet_stop_dist = pen_hits
                .last()
                .filter(|h| !h.penetrated)
                .map(|h| h.distance)
                .unwrap_or(spec.max_range);

            // Check closest alive bot hit within bullet_stop_dist
            let mut best_bot: Option<(usize, HitZone, f32, Vec3)> = None;
            for (idx, bot) in self.bots.iter().enumerate() {
                if let Some(hit) = bot.intersect_ray(eye, shot_dir, bullet_stop_dist) {
                    if best_bot.is_none_or(|b| hit.distance < b.2) {
                        best_bot = Some((idx, hit.zone, hit.distance, hit.point));
                    }
                }
            }

            let mut final_end = eye.add(shot_dir.mul(bullet_stop_dist));
            let mut hit_target = false;

            // Spawn surface decals for wall hits occurring BEFORE the target (or terminal wall)
            let decal_limit = best_bot.map(|b| b.2).unwrap_or(bullet_stop_dist + 1.0);
            for ph in &pen_hits {
                if ph.distance <= decal_limit {
                    self.push_decal(ph.entry_pos, ph.normal, ph.material_id.clone(), false);
                }
            }

            if let Some((bot_idx, zone, dist, hit_point)) = best_bot {
                // Determine wallbang damage multiplier from any penetrated brush in front of the bot
                let mut wallbang_mult = 1.0_f32;
                let mut wallbanged = false;
                for ph in &pen_hits {
                    if ph.penetrated && ph.distance < dist {
                        wallbang_mult = ph.remaining_damage_mult;
                        wallbanged = true;
                    }
                }

                let (_dmg_res, killed) =
                    self.bots[bot_idx].apply_weapon_hit(&spec, zone, wallbang_mult);
                let victim_name = self.bots[bot_idx].name.clone();

                hit_target = true;
                final_end = hit_point;
                any_hit = true;
                if zone == HitZone::Head {
                    any_headshot = true;
                }
                if killed {
                    any_kill = true;
                    self.player_kills += 1;
                    if zone == HitZone::Head {
                        self.player_headshots += 1;
                    }
                    self.kill_feed.push(KillFeedEntry {
                        tick: self.player.tick,
                        attacker: "Player".to_string(),
                        victim: victim_name,
                        weapon: spec.name.clone(),
                        headshot: zone == HitZone::Head,
                        wallbang: wallbanged,
                    });
                }

                self.push_decal(hit_point, shot_dir.mul(-1.0), "flesh/blood".to_string(), true);
            }

            if spec.id != WeaponId::Knife {
                let tid = self.alloc_id();
                self.tracers.push(TracerSegment {
                    id: tid,
                    start: eye.add(shot_dir.mul(14.0)),
                    end: final_end,
                    age_ticks: 0,
                    max_ticks: TRACER_LIFETIME_TICKS,
                    silenced,
                    hit_target,
                });
            }
        }

        if any_hit {
            self.hit_marker_ticks = 22;
            self.hit_marker_headshot = any_headshot;
            self.hit_marker_kill = any_kill;
            self.events.push(SimEvent::HitMarker {
                headshot: any_headshot,
                kill: any_kill,
            });
        }

        // Apply deterministic recoil kick AFTER firing this shot
        let yaw_kick = self.next_rand_signed() * spec.recoil_yaw * recoil_mult;
        self.weapon_state.recoil_pitch_offset =
            (self.weapon_state.recoil_pitch_offset + spec.recoil_pitch * recoil_mult).min(0.28);
        self.weapon_state.recoil_yaw_offset =
            (self.weapon_state.recoil_yaw_offset + yaw_kick).clamp(-0.18, 0.18);
    }

    fn push_decal(&mut self, pos: Vec3, normal: Vec3, material_id: String, is_blood: bool) {
        if self.decals.len() >= MAX_DECALS {
            self.decals.remove(0);
        }
        let id = self.alloc_id();
        self.decals.push(ImpactDecal {
            id,
            pos,
            normal,
            material_id,
            age_ticks: 0,
            max_ticks: DECAL_LIFETIME_TICKS,
            is_blood,
        });
    }

    fn step_bots(&mut self, dt: f32) {
        let tick = self.player.tick;
        for bot in &mut self.bots {
            if bot.step_tick(dt) {
                self.player_kills += 1;
                self.kill_feed.push(KillFeedEntry {
                    tick,
                    attacker: "Player".to_string(),
                    victim: bot.name.clone(),
                    weapon: "Bleeding".to_string(),
                    headshot: false,
                    wallbang: false,
                });
            }
        }
    }

    fn step_projectiles(&mut self, dt: f32) {
        let gravity = self.cfg.gravity;
        let tick = self.player.tick;
        let mut pending_explosions: Vec<(Vec3, f32, f32, &'static str)> = Vec::new();
        let mut pending_smokes: Vec<Vec3> = Vec::new();
        let mut pending_decals: Vec<(Vec3, Vec3, String, bool)> = Vec::new();

        for proj in &mut self.projectiles {
            if !proj.active {
                continue;
            }
            proj.age_ticks = proj.age_ticks.saturating_add(1);
            if proj.fuse_ticks > 0 {
                proj.fuse_ticks -= 1;
            }

            let grav_scale = match proj.kind {
                ProjectileKind::ThrownKnife => 0.45,
                ProjectileKind::Hk69Grenade => 0.85,
                ProjectileKind::HeGrenade | ProjectileKind::SmokeGrenade => 1.0,
            };
            proj.vel.z -= gravity * grav_scale * dt;
            let next_pos = proj.pos.add(proj.vel.mul(dt));
            let seg = next_pos.sub(proj.pos);
            let seg_len = seg.length();

            match proj.kind {
                ProjectileKind::ThrownKnife => {
                    let world_tr = self.world.ray_trace(proj.pos, next_pos);
                    let max_d = seg_len * world_tr.fraction;

                    // Test thrown knife against bot locational hitboxes
                    let mut hit_bot: Option<(usize, HitZone, Vec3)> = None;
                    if seg_len > 1e-4 {
                        let dir = seg.mul(1.0 / seg_len);
                        let mut best_d = max_d;
                        for (idx, bot) in self.bots.iter().enumerate() {
                            if let Some(hit) = bot.intersect_ray(proj.pos, dir, best_d) {
                                best_d = hit.distance;
                                hit_bot = Some((idx, hit.zone, hit.point));
                            }
                        }
                    }

                    if let Some((bot_idx, zone, hit_pt)) = hit_bot {
                        let dmg = match zone {
                            HitZone::Head => 120.0,
                            HitZone::Torso => 75.0,
                            HitZone::Arms | HitZone::Legs => 55.0,
                        };
                        let killed = self.bots[bot_idx].apply_direct_damage(
                            dmg,
                            2,
                            zone == HitZone::Legs,
                            Some(zone),
                        );
                        self.hit_marker_ticks = 22;
                        self.hit_marker_headshot = zone == HitZone::Head;
                        self.hit_marker_kill = killed;
                        self.events.push(SimEvent::HitMarker {
                            headshot: zone == HitZone::Head,
                            kill: killed,
                        });
                        if killed {
                            self.player_kills += 1;
                            if zone == HitZone::Head {
                                self.player_headshots += 1;
                            }
                            self.kill_feed.push(KillFeedEntry {
                                tick,
                                attacker: "Player".to_string(),
                                victim: self.bots[bot_idx].name.clone(),
                                weapon: "Thrown Knife".to_string(),
                                headshot: zone == HitZone::Head,
                                wallbang: false,
                            });
                        }
                        pending_decals.push((
                            hit_pt,
                            proj.vel.normalize_or_zero().mul(-1.0),
                            "flesh/blood".to_string(),
                            true,
                        ));
                        proj.pos = hit_pt;
                        proj.active = false;
                        continue;
                    }

                    if world_tr.fraction < 1.0 {
                        pending_decals.push((
                            world_tr.end_pos,
                            world_tr.plane_normal,
                            world_tr.material_id,
                            false,
                        ));
                        proj.pos = world_tr.end_pos;
                        proj.active = false;
                        continue;
                    }

                    proj.pos = next_pos;
                    if proj.fuse_ticks == 0 {
                        proj.active = false;
                    }
                }
                ProjectileKind::Hk69Grenade => {
                    let hull = Vec3::new(3.0, 3.0, 3.0);
                    let tr = self.world.box_trace(proj.pos, next_pos, hull.mul(-1.0), hull);

                    // Direct bot hit check
                    let mut direct_hit = false;
                    if seg_len > 1e-4 {
                        let dir = seg.mul(1.0 / seg_len);
                        for bot in &self.bots {
                            if bot.intersect_ray(proj.pos, dir, seg_len * tr.fraction).is_some() {
                                direct_hit = true;
                                break;
                            }
                        }
                    }

                    if direct_hit {
                        proj.pos = tr.end_pos;
                        proj.active = false;
                        pending_explosions.push((proj.pos, 220.0, 120.0, "H&K 69 40mm"));
                        continue;
                    }

                    if tr.fraction < 1.0 {
                        proj.pos = tr.end_pos;
                        proj.bounces = proj.bounces.saturating_add(1);
                        // Authentic HK69: explodes on armed impact or second bounce
                        if proj.age_ticks >= 15 || proj.bounces >= 2 {
                            proj.active = false;
                            pending_explosions.push((proj.pos, 220.0, 120.0, "H&K 69 40mm"));
                            continue;
                        }
                        let vn = proj.vel.dot(tr.plane_normal);
                        let tangent = clip_velocity(proj.vel, tr.plane_normal, 1.0);
                        proj.vel = tangent
                            .mul(0.75)
                            .add(tr.plane_normal.mul(-vn * 0.55));
                    } else {
                        proj.pos = next_pos;
                    }

                    if proj.fuse_ticks == 0 {
                        proj.active = false;
                        pending_explosions.push((proj.pos, 220.0, 120.0, "H&K 69 40mm"));
                    }
                }
                ProjectileKind::HeGrenade | ProjectileKind::SmokeGrenade => {
                    let hull = Vec3::new(3.0, 3.0, 3.0);
                    let tr = self.world.box_trace(proj.pos, next_pos, hull.mul(-1.0), hull);
                    if tr.fraction < 1.0 {
                        proj.pos = tr.end_pos;
                        proj.bounces = proj.bounces.saturating_add(1);
                        let vn = proj.vel.dot(tr.plane_normal);
                        let tangent = clip_velocity(proj.vel, tr.plane_normal, 1.0);
                        let bounced = tangent
                            .mul(0.76)
                            .add(tr.plane_normal.mul(-vn * 0.52));
                        proj.vel = if bounced.length_sq() < 225.0 && tr.plane_normal.z > 0.7 {
                            Vec3::ZERO
                        } else {
                            bounced
                        };
                    } else {
                        proj.pos = next_pos;
                    }

                    if proj.fuse_ticks == 0 {
                        proj.active = false;
                        if proj.kind == ProjectileKind::HeGrenade {
                            pending_explosions.push((proj.pos, 260.0, 115.0, "HE Grenade"));
                        } else {
                            pending_smokes.push(proj.pos);
                        }
                    }
                }
            }
        }

        self.projectiles.retain(|p| p.active);

        for (pos, normal, mat, blood) in pending_decals {
            self.push_decal(pos, normal, mat, blood);
        }

        for (pos, radius, max_dmg, label) in pending_explosions {
            let (hit, killed) = detonate_explosive(
                pos,
                radius,
                max_dmg,
                label,
                tick,
                &self.world,
                &mut self.player,
                self.cfg.infinite_stamina,
                &mut self.bots,
                &mut self.events,
                &mut self.kill_feed,
            );
            if hit {
                self.hit_marker_ticks = 22;
                self.hit_marker_headshot = false;
                self.hit_marker_kill = killed > 0;
            }
            self.player_kills += killed;
        }

        for pos in pending_smokes {
            let cid = self.alloc_id();
            self.smoke_clouds.push(SmokeCloud::spawn(cid, pos));
            self.events.push(SimEvent::SmokeDeploy { pos });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collision::ConvexBrush;
    use crate::combat::{apply_damage_to_player, compute_locational_damage};
    use crate::pmove::pmove_step_with_events;
    use crate::state::surface_flags;
    use crate::weapons::ALL_WEAPONS;

    fn flat_arena() -> ArenaDefinition {
        ArenaDefinition {
            name: "test_flat".to_string(),
            spawn_pos: Vec3::new(0.0, 0.0, 24.03125),
            spawn_yaw: 0.0,
            brushes: vec![ConvexBrush::from_box(
                1,
                Vec3::new(-4000.0, -4000.0, -64.0),
                Vec3::new(4000.0, 4000.0, 0.0),
                "concrete/floor_grid",
                surface_flags::NONE,
                Some("floor"),
            )],
        }
    }

    #[test]
    fn circle_jump_ground_arc_overshoots_sprint_speed_before_takeoff() {
        let cfg = PhysicsConfig::urt_jump_mode();
        let world = CollisionWorld::new(flat_arena().brushes);
        let mut state = PlayerState::spawn(Vec3::new(0.0, 0.0, 24.03125), 0.0, &cfg);

        // Settle on ground and build initial sprint speed
        let mut yaw = 0.0_f32;
        for _ in 0..80 {
            let inp = PlayerInput {
                forward: 1.0,
                yaw,
                buttons: buttons::SPRINT,
                ..Default::default()
            };
            pmove_step_with_events(&mut state, &inp, &world, &cfg, &mut Vec::new());
        }

        // Build full UrT 4.3.4 sprint speed (329 QU/s) straight ahead before jump takeoff
        for _ in 0..100 {
            let inp = PlayerInput {
                forward: 1.0,
                yaw,
                buttons: buttons::SPRINT,
                ..Default::default()
            };
            pmove_step_with_events(&mut state, &inp, &world, &cfg, &mut Vec::new());
        }

        // Press JUMP cleanly and verify takeoff_speed telemetry & Jump event
        let mut events = Vec::new();
        let jump_in = PlayerInput {
            forward: 1.0,
            right: 1.0,
            yaw,
            buttons: buttons::SPRINT | buttons::JUMP,
            ..Default::default()
        };
        pmove_step_with_events(&mut state, &jump_in, &world, &cfg, &mut events);

        assert!(state.just_jumped);
        assert!(events.contains(&SimEvent::Jump));
        assert!(
            (state.takeoff_speed - 329.0).abs() < 2.0,
            "sprint jump takeoff_speed telemetry must record ~329.0 QU/s, got {:.1} QU/s",
            state.takeoff_speed
        );

        // Execute authentic Q3/UrT 4.3.4 air-strafe arc during the jump -> accelerates well past 340 sprint cap!
        let mut peak_air_speed = state.takeoff_speed;
        for _ in 0..88 {
            let speed = state.vel.length_2d().max(1.0);
            let vel_angle = state.vel.y.atan2(state.vel.x);
            let wish_spd = cfg.run_speed;
            let opt_cos = ((wish_spd - cfg.air_accelerate * TICK_DT * wish_spd) / speed).clamp(-1.0, 1.0);
            let wish_target = vel_angle - (opt_cos.acos() + 0.035);
            yaw = wish_target + std::f32::consts::FRAC_PI_4;

            let inp = PlayerInput {
                forward: 1.0,
                right: 1.0,
                yaw,
                buttons: buttons::SPRINT,
                ..Default::default()
            };
            pmove_step_with_events(&mut state, &inp, &world, &cfg, &mut Vec::new());
            peak_air_speed = peak_air_speed.max(state.horizontal_speed);
            if state.on_ground {
                break;
            }
        }
        assert!(
            peak_air_speed > cfg.sprint_speed + 40.0,
            "UrT 4.3.4 air-strafe jump must accelerate past sprint_speed + 40 ({:.1}), got {:.1} QU/s",
            cfg.sprint_speed + 40.0,
            peak_air_speed
        );
    }

    #[test]
    fn downhill_powerslide_accelerates_past_sprint_speed_and_slide_jump_preserves_speed() {
        let arena = build_calibration_arena();
        let world = CollisionWorld::new(arena.brushes);
        let cfg = PhysicsConfig::urt_jump_mode();

        // Launch crouched onto the West Wing Downhill Powerslide Ramp (-700..-460, Z=0..88, +x)
        // just like real UrT 4.3.4 `powerslide_downhill.json`: sprint horizontal speed + downward fall
        // velocity projects cleanly along the ramp normal via Q3 3D-speed-preserving `clip_velocity`!
        let mut state = PlayerState::spawn(Vec3::new(-485.0, -60.0, 118.0), std::f32::consts::PI, &cfg);
        state.on_ground = false;
        state.mode = MovementMode::Airborne;
        state.vel = Vec3::new(-340.0, 0.0, -240.0);
        let start_horiz_speed = state.vel.length_2d();

        let slide_in = PlayerInput {
            forward: 1.0,
            yaw: std::f32::consts::PI,
            buttons: buttons::SPRINT | buttons::CROUCH,
            ..Default::default()
        };
        let mut events = Vec::new();
        let mut max_slide_speed = 0.0_f32;
        let mut saw_slide_event = false;
        for _ in 0..40 {
            pmove_step_with_events(&mut state, &slide_in, &world, &cfg, &mut events);
            if events.contains(&SimEvent::PowerslideStart) {
                saw_slide_event = true;
            }
            if state.mode == MovementMode::Powersliding {
                max_slide_speed = max_slide_speed.max(state.horizontal_speed);
            }
        }

        assert!(saw_slide_event, "must emit PowerslideStart event on downhill crouch-landing");
        assert!(
            max_slide_speed > cfg.sprint_speed + 40.0 && max_slide_speed > start_horiz_speed + 40.0,
            "downhill powerslide must boost well past sprint speed ({}), got {:.1} QU/s",
            cfg.sprint_speed,
            max_slide_speed
        );

        // Execute slide-jump cancel and confirm velocity is preserved cleanly
        let pre_jump_speed = state.vel.length_2d();
        let jump_in = PlayerInput {
            forward: 1.0,
            yaw: std::f32::consts::PI,
            buttons: buttons::SPRINT | buttons::CROUCH | buttons::JUMP,
            ..Default::default()
        };
        pmove_step_with_events(&mut state, &jump_in, &world, &cfg, &mut events);
        assert!(state.just_jumped);
        assert!(
            state.takeoff_speed >= pre_jump_speed - 1.5,
            "slide-jump cancel must preserve horizontal velocity cleanly"
        );
    }

    #[test]
    fn ladder_climbing_and_jump_off_impulse_on_east_deck_ladder() {
        let arena = build_calibration_arena();
        let world = CollisionWorld::new(arena.brushes);
        let cfg = PhysicsConfig::urt_authentic();

        // Spawn right in front of East Deck Steel Ladder (604..612, -36..12, 0..96) facing +X
        let mut state = PlayerState::spawn(Vec3::new(586.0, -12.0, 24.03125), 0.0, &cfg);
        let climb_in = PlayerInput {
            forward: 1.0,
            yaw: 0.0,
            pitch: 0.3,
            buttons: buttons::NONE,
            ..Default::default()
        };

        let mut entered_ladder = false;
        let mut max_z = state.pos.z;
        for _ in 0..45 {
            pmove_step_with_events(&mut state, &climb_in, &world, &cfg, &mut Vec::new());
            if state.mode == MovementMode::Ladder {
                entered_ladder = true;
            }
            max_z = max_z.max(state.pos.z);
        }

        assert!(entered_ladder, "player should latch onto LADDER brush face");
        assert!(
            max_z > 65.0,
            "player should climb substantially upward on ladder, max_z = {:.1}",
            max_z
        );

        // Jump off ladder -> receives outward -X impulse and upward Z velocity
        let mut events = Vec::new();
        let jump_off = PlayerInput {
            forward: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            buttons: buttons::JUMP,
            ..Default::default()
        };
        pmove_step_with_events(&mut state, &jump_off, &world, &cfg, &mut events);
        assert_eq!(state.mode, MovementMode::Airborne);
        assert!(state.vel.x < -150.0, "ladder jump-off must push outward along normal (-X), vel.x = {:.1}", state.vel.x);
        assert!(state.vel.z > 150.0, "ladder jump-off must give upward impulse, vel.z = {:.1}", state.vel.z);
        assert!(events.contains(&SimEvent::Jump));
    }

    #[test]
    fn backpedal_ratio_ramp_jump_and_fall_damage() {
        let cfg = PhysicsConfig::urt_authentic();
        let world = CollisionWorld::new(flat_arena().brushes);

        // 1. Backpedal speed ratio (0.84 * run_speed)
        let mut state = PlayerState::spawn(Vec3::new(0.0, 0.0, 24.03125), 0.0, &cfg);
        let back_in = PlayerInput {
            forward: -1.0,
            ..Default::default()
        };
        for _ in 0..160 {
            pmove_step_with_events(&mut state, &back_in, &world, &cfg, &mut Vec::new());
        }
        let expected_back = cfg.run_speed * cfg.backpedal_scale;
        assert!(
            (state.horizontal_speed - expected_back).abs() < 2.5,
            "expected backpedal speed ~{:.1}, got {:.1}",
            expected_back,
            state.horizontal_speed
        );

        // 2. Severe fall damage + leg-impact limp & bleed
        let mut fall_state = PlayerState::spawn(Vec3::new(0.0, 0.0, 320.0), 0.0, &cfg);
        fall_state.vel = Vec3::new(0.0, 0.0, -740.0);
        let mut events = Vec::new();
        for _ in 0..80 {
            pmove_step_with_events(&mut fall_state, &PlayerInput::default(), &world, &cfg, &mut events);
            if fall_state.on_ground {
                break;
            }
        }
        assert!(fall_state.health < 100.0, "severe fall must deal fall damage");
        assert!(fall_state.limp_ticks > 0, "severe fall (>680 QU/s) must cause temporary leg limp");
        assert!(fall_state.bleed_stacks > 0, "severe fall (>680 QU/s) must cause bleeding");
        assert!(events.iter().any(|e| matches!(e, SimEvent::Land { .. })));

        // 3. Authentic UrT 4.3.4 ramp-jump has ramp_jump_boost = 0.0 (no artificial Z boost);
        //    verifying both authentic zero-boost and configurable ramp_jump_boost = 0.75!
        let arena = build_calibration_arena();
        let arena_world = CollisionWorld::new(arena.brushes);
        let auth_cfg = PhysicsConfig::urt_jump_mode();
        assert_eq!(auth_cfg.ramp_jump_boost, 0.0);
        let mut boost_cfg = PhysicsConfig::urt_jump_mode();
        boost_cfg.ramp_jump_boost = 0.75;
        // East Ramp: (380..612, 80..240, 0..96, +x)
        let mut ramp_state = PlayerState::spawn(Vec3::new(330.0, 160.0, 24.03125), 0.0, &boost_cfg);
        let run_up = PlayerInput {
            forward: 1.0,
            buttons: buttons::SPRINT,
            ..Default::default()
        };
        for _ in 0..75 {
            pmove_step_with_events(&mut ramp_state, &run_up, &arena_world, &boost_cfg, &mut Vec::new());
            if ramp_state.on_ground && ramp_state.ground_normal.z < 0.98 && ramp_state.vel.z > 70.0 {
                break;
            }
        }
        assert!(
            ramp_state.on_ground && ramp_state.vel.z > 40.0,
            "expected player running up East Ramp, on_ground={}, normal={:?}, vel={:?}, pos={:?}",
            ramp_state.on_ground,
            ramp_state.ground_normal,
            ramp_state.vel,
            ramp_state.pos
        );
        let ramp_jump_in = PlayerInput {
            forward: 1.0,
            buttons: buttons::SPRINT | buttons::JUMP,
            ..Default::default()
        };
        let mut auth_ramp_state = ramp_state.clone();
        pmove_step_with_events(&mut auth_ramp_state, &ramp_jump_in, &arena_world, &auth_cfg, &mut Vec::new());
        assert!(
            (auth_ramp_state.vel.z - 264.0).abs() <= 1.0,
            "authentic UrT 4.3.4 ramp-jump must overwrite vel.z cleanly without fake boost (expected ~264, got {:.1})",
            auth_ramp_state.vel.z
        );

        pmove_step_with_events(&mut ramp_state, &ramp_jump_in, &arena_world, &boost_cfg, &mut Vec::new());
        assert!(
            ramp_state.vel.z > boost_cfg.jump_velocity + 25.0,
            "configured ramp_jump_boost must boost vel.z above {}, got {:.1}",
            boost_cfg.jump_velocity,
            ramp_state.vel.z
        );
    }

    #[test]
    fn all_17_weapons_catalog_firing_reload_spread_and_recoil() {
        assert_eq!(ALL_WEAPONS.len(), 17);
        let mut gw = GameWorld::with_arena_and_config(flat_arena(), PhysicsConfig::urt_authentic());

        for &wid in WeaponId::all() {
            let spec = wid.spec();
            assert!(!spec.name.is_empty());
            assert!(spec.damage_head >= spec.damage_torso);
            assert!(spec.fire_interval_ticks > 0);
            assert!(!spec.supported_fire_modes.is_empty());
            assert_eq!(WeaponId::from_str_id(wid.str_id()), Some(wid));

            // Equip and fire every single weapon
            gw.equip_weapon(wid);
            gw.take_events();
            let pre_mag = gw.weapon_state.active_slot_state().mag;

            // Fire one clean shot (release trigger first so semi/burst always fires fresh)
            gw.step_tick(&PlayerInput::default());
            gw.step_tick(&PlayerInput {
                buttons: buttons::FIRE,
                ..Default::default()
            });

            let events = gw.take_events();
            assert!(
                events.iter().any(|e| matches!(e, SimEvent::WeaponFire { weapon_id, .. } if *weapon_id == wid)),
                "weapon {:?} failed to emit WeaponFire",
                wid
            );

            if wid != WeaponId::Knife {
                assert_eq!(
                    gw.weapon_state.active_slot_state().mag,
                    pre_mag - 1,
                    "weapon {:?} should consume 1 round",
                    wid
                );
                if spec.recoil_pitch > 0.0 {
                    assert!(
                        gw.weapon_state.recoil_pitch_offset > 0.0,
                        "weapon {:?} should apply pitch recoil",
                        wid
                    );
                }
            }
        }

        // Verify reload completes cleanly on LR300
        gw.equip_weapon(WeaponId::Lr300);
        gw.step_tick(&PlayerInput::default());
        gw.step_tick(&PlayerInput {
            buttons: buttons::FIRE,
            ..Default::default()
        });
        assert_eq!(gw.weapon_state.active_slot_state().mag, 29);
        assert!(gw.start_reload());
        assert!(gw.take_events().contains(&SimEvent::Reload));
        let reload_ticks = WeaponId::Lr300.spec().reload_ticks;
        for _ in 0..reload_ticks {
            gw.step_tick(&PlayerInput::default());
        }
        assert_eq!(gw.weapon_state.active_slot_state().mag, 30);

        // Verify SPAS-12 emits 8 pellet tracers in a single blast
        gw.equip_weapon(WeaponId::Spas12);
        gw.tracers.clear();
        gw.step_tick(&PlayerInput::default());
        gw.step_tick(&PlayerInput {
            buttons: buttons::FIRE,
            ..Default::default()
        });
        assert_eq!(gw.tracers.len(), 8, "SPAS-12 must fire 8 pellets per blast");

        // Verify LaserSight reduces spread and moving/jumping increases spread
        gw.equip_weapon(WeaponId::Lr300);
        gw.set_gear(vec![GearItem::Kevlar]);
        gw.step_tick(&PlayerInput::default());
        let no_laser_spread = gw.weapon_state.current_spread;
        gw.set_gear(vec![GearItem::LaserSight]);
        gw.step_tick(&PlayerInput::default());
        let laser_spread = gw.weapon_state.current_spread;
        assert!(laser_spread < no_laser_spread, "LaserSight must tighten spread");
    }

    #[test]
    fn locational_headshot_kevlar_torso_leg_limp_bleeding_and_bandaging() {
        let lr300 = WeaponId::Lr300.spec();
        let sr8 = WeaponId::Sr8.spec();

        // 1. Headshot vs Helmet vs Unarmored
        let hs_unarmored = compute_locational_damage(&lr300, HitZone::Head, false, false, 1.0);
        let hs_helmet = compute_locational_damage(&lr300, HitZone::Head, false, true, 1.0);
        assert_eq!(hs_unarmored.final_damage, 100.0);
        assert!(hs_helmet.final_damage < hs_unarmored.final_damage && hs_helmet.armor_mitigated > 15.0);

        // 2. Torso + Kevlar mitigates SR-8 body shot below 100 HP (authentic UrT!)
        let sr8_torso_raw = compute_locational_damage(&sr8, HitZone::Torso, false, false, 1.0);
        let sr8_torso_kevlar = compute_locational_damage(&sr8, HitZone::Torso, true, false, 1.0);
        assert_eq!(sr8_torso_raw.final_damage, 100.0);
        assert!(
            sr8_torso_kevlar.final_damage < 90.0 && sr8_torso_kevlar.final_damage > 60.0,
            "SR-8 torso vs Kevlar should be mitigated, got {:.1}",
            sr8_torso_kevlar.final_damage
        );

        // 3. Leg hit causes limp & bleeding; bandaging with Medkit stops bleed, clears limp & heals
        let mut gw = GameWorld::with_arena_and_config(flat_arena(), PhysicsConfig::urt_authentic());
        gw.set_gear(vec![GearItem::Kevlar, GearItem::Helmet, GearItem::Medkit]);
        let leg_res = apply_damage_to_player(&mut gw.player, &gw.loadout, &sr8, HitZone::Legs, 1.0);
        assert!(leg_res.caused_limp);
        assert!(gw.player.limp_ticks > 0);
        assert!(gw.player.bleed_stacks > 0);
        let hp_after_hit = gw.player.health;
        assert!(hp_after_hit < 50.0);

        // Let bleeding tick once and confirm BleedTick drains HP
        gw.take_events();
        for _ in 0..BLEED_INTERVAL_TICKS + 2 {
            gw.step_tick(&PlayerInput::default());
        }
        let bleed_events = gw.take_events();
        assert!(bleed_events.contains(&SimEvent::BleedTick));
        assert!(gw.player.health < hp_after_hit);
        let hp_before_bandage = gw.player.health;

        // Bandage with Medkit (175 ticks)
        assert!(gw.start_bandage());
        for _ in 0..BANDAGE_TICKS_MEDKIT + 2 {
            gw.step_tick(&PlayerInput::default());
        }
        let bandage_events = gw.take_events();
        assert!(bandage_events.contains(&SimEvent::BandageComplete));
        assert_eq!(gw.player.bleed_stacks, 0);
        assert_eq!(gw.player.limp_ticks, 0);
        assert!(
            gw.player.health > hp_before_bandage + 30.0 && gw.player.health <= 90.0,
            "Medkit bandage should heal cleanly up to 90 HP, got {:.1}",
            gw.player.health
        );
    }

    #[test]
    fn wallbang_penetration_through_wood_crate_damages_bot_behind_cover() {
        let mut arena = flat_arena();
        // Place an 80 QU thick military wood crate between player (x=0) and bot (x=280)
        arena.brushes.push(ConvexBrush::from_box(
            2,
            Vec3::new(100.0, -40.0, 0.0),
            Vec3::new(180.0, 40.0, 96.0),
            "wood/crate_military",
            surface_flags::NONE,
            Some("Wood Crate"),
        ));

        let mut gw = GameWorld::with_arena_and_config(arena, PhysicsConfig::urt_authentic());
        gw.bots.push(BotEntity::new(
            1,
            "TargetBehindCrate",
            Vec3::new(280.0, 0.0, 24.0),
            Vec3::new(280.0, 0.0, 24.0),
            0.0,
            false,
            false,
        ));

        // Direct ray-penetration verification
        let eye = gw.eye_position();
        let pen = gw
            .world
            .ray_trace_penetration(eye, Vec3::new(1.0, 0.0, 0.0), 1000.0, WeaponId::Sr8.spec().penetration_power);
        assert_eq!(pen.len(), 1);
        assert!(pen[0].penetrated, "SR-8 must penetrate 80 QU wood crate");
        assert!(
            pen[0].remaining_damage_mult > 0.4 && pen[0].remaining_damage_mult < 0.85,
            "expected wood wallbang falloff, got {:.2}",
            pen[0].remaining_damage_mult
        );

        // Shoot bot through wood crate with scoped SR-8 aimed at head (z = 24 + 25.5 = 49.5; eye z = 50.03)
        gw.equip_weapon(WeaponId::Sr8);
        gw.toggle_ads();
        gw.step_tick(&PlayerInput::default());
        gw.step_tick(&PlayerInput {
            yaw: 0.0,
            pitch: 0.0,
            buttons: buttons::FIRE,
            ..Default::default()
        });

        assert!(
            gw.bots[0].health < 100.0,
            "SR-8 shot through wood crate must damage bot behind cover, hp = {:.1}",
            gw.bots[0].health
        );
        let events = gw.take_events();
        assert!(events.iter().any(|e| matches!(e, SimEvent::HitMarker { .. })));

        // Meanwhile SPAS-12 (low penetration 0.15) must NOT wallbang through 80 QU wood crate
        let pen_shotgun = gw.world.ray_trace_penetration(
            eye,
            Vec3::new(1.0, 0.0, 0.0),
            1000.0,
            WeaponId::Spas12.spec().penetration_power,
        );
        assert_eq!(pen_shotgun.len(), 1);
        assert!(!pen_shotgun[0].penetrated, "SPAS-12 pellets must stop inside 80 QU wood crate");
    }

    #[test]
    fn he_grenade_explosion_smoke_cloud_spawn_and_thrown_knife_hit() {
        let mut gw = GameWorld::with_arena_and_config(flat_arena(), PhysicsConfig::urt_jump_mode());
        // Stationary target 220 QU directly ahead along +X
        gw.bots.push(BotEntity::new(
            1,
            "TargetDummy",
            Vec3::new(220.0, 0.0, 24.0),
            Vec3::new(220.0, 0.0, 24.0),
            0.0,
            false,
            false,
        ));

        // 1. Thrown Combat Knife hits target ahead
        gw.equip_weapon(WeaponId::Knife);
        gw.step_tick(&PlayerInput::default());
        gw.step_tick(&PlayerInput {
            yaw: 0.0,
            pitch: -0.02,
            buttons: buttons::ALT_FIRE,
            ..Default::default()
        });
        assert_eq!(gw.projectiles.len(), 1);
        assert_eq!(gw.projectiles[0].kind, ProjectileKind::ThrownKnife);

        let mut knife_hit = false;
        for _ in 0..60 {
            gw.step_tick(&PlayerInput::default());
            if gw.bots[0].health < 100.0 || !gw.bots[0].alive {
                knife_hit = true;
                break;
            }
        }
        assert!(knife_hit, "thrown combat knife must hit bot ahead");

        // Reset bot for HE test (place near landing spot of HE throw)
        gw.bots[0].alive = true;
        gw.bots[0].health = 100.0;
        gw.bots[0].bleed_stacks = 0;

        // 2. Throw HE Grenade -> bounces & explodes with Explosion event + splash damage
        assert!(gw.throw_grenade(false));
        // Move bot near projected HE blast point
        let mut saw_explosion = false;
        for tick in 0..(HE_FUSE_TICKS + 10) {
            if tick == HE_FUSE_TICKS - 2 {
                if let Some(he) = gw.projectiles.first() {
                    gw.bots[0].pos = Vec3::new(he.pos.x + 30.0, he.pos.y, 24.0);
                }
            }
            gw.step_tick(&PlayerInput::default());
            let evs = gw.take_events();
            if evs.iter().any(|e| matches!(e, SimEvent::Explosion { .. })) {
                saw_explosion = true;
            }
        }
        assert!(saw_explosion, "HE grenade must detonate and emit Explosion event");
        assert!(
            gw.bots[0].health < 50.0 || !gw.bots[0].alive,
            "HE blast must deal radial splash damage to nearby bot, hp = {:.1}",
            gw.bots[0].health
        );

        // 3. Throw Smoke Grenade -> deploys expanding SmokeCloud & emits SmokeDeploy
        assert!(gw.throw_grenade(true));
        let mut saw_smoke = false;
        for _ in 0..(SMOKE_FUSE_TICKS + 10) {
            gw.step_tick(&PlayerInput::default());
            let evs = gw.take_events();
            if evs.iter().any(|e| matches!(e, SimEvent::SmokeDeploy { .. })) {
                saw_smoke = true;
            }
        }
        assert!(saw_smoke, "Smoke grenade must emit SmokeDeploy event");
        assert_eq!(gw.smoke_clouds.len(), 1, "SmokeCloud must spawn on detonation");
        let r0 = gw.smoke_clouds[0].radius;
        for _ in 0..40 {
            gw.step_tick(&PlayerInput::default());
        }
        assert!(
            gw.smoke_clouds[0].radius > r0 + 20.0,
            "SmokeCloud must expand smoothly over time"
        );
    }

    #[test]
    fn jump_mode_checkpoints_and_calibration_bots_work_cleanly() {
        let mut gw = GameWorld::new();
        assert_eq!(gw.bots.len(), 6, "Calibration Yard must spawn 6 tactical bots");

        gw.player.pos = Vec3::new(100.0, 200.0, 64.0);
        gw.player.yaw = 1.25;
        gw.save_checkpoint();

        gw.player.pos = Vec3::new(-500.0, -300.0, 24.0);
        gw.player.vel = Vec3::new(300.0, 0.0, 0.0);
        gw.player.stamina = 10.0;
        assert!(gw.load_checkpoint());

        assert_eq!(gw.player.pos, Vec3::new(100.0, 200.0, 64.0));
        assert_eq!(gw.player.vel, Vec3::ZERO);
        assert_eq!(gw.player.stamina, gw.cfg.stamina_max);
    }

    #[test]
    fn hk69_burst_mode_attachments_and_bot_respawn_lifecycle() {
        let mut gw = GameWorld::with_arena_and_config(flat_arena(), PhysicsConfig::urt_jump_mode());
        gw.bots.push(BotEntity::new(
            1,
            "RespawnDummy",
            Vec3::new(260.0, 0.0, 24.0),
            Vec3::new(260.0, 0.0, 24.0),
            0.0,
            false,
            false,
        ));

        // 1. Silencer + TacGoggles + Burst fire mode on LR300
        gw.set_gear(vec![GearItem::Silencer, GearItem::TacGoggles, GearItem::ExtraAmmo]);
        gw.equip_weapon(WeaponId::Lr300);
        assert!(gw.weapon_state.silencer_active);
        assert!(gw.toggle_tac_goggles());
        assert_eq!(gw.toggle_fire_mode(), FireMode::Burst);
        let mag_before = gw.weapon_state.active_slot_state().mag;
        gw.step_tick(&PlayerInput::default());
        gw.step_tick(&PlayerInput {
            buttons: buttons::FIRE,
            ..Default::default()
        });
        for _ in 0..25 {
            gw.step_tick(&PlayerInput::default());
        }
        assert_eq!(
            gw.weapon_state.active_slot_state().mag,
            mag_before - 3,
            "3-round burst must fire exactly 3 rounds"
        );
        let evs = gw.take_events();
        assert!(evs.iter().any(|e| matches!(
            e,
            SimEvent::WeaponFire {
                weapon_id: WeaponId::Lr300,
                silenced: true
            }
        )));

        // 2. HK69 40mm grenade launcher kills bot -> kill feed + 3s respawn
        gw.equip_weapon(WeaponId::Hk69);
        gw.step_tick(&PlayerInput::default());
        gw.step_tick(&PlayerInput {
            yaw: 0.0,
            pitch: -0.05,
            buttons: buttons::FIRE,
            ..Default::default()
        });
        let mut exploded = false;
        for _ in 0..80 {
            gw.step_tick(&PlayerInput::default());
            if gw.take_events().iter().any(|e| matches!(e, SimEvent::Explosion { .. })) {
                exploded = true;
                break;
            }
        }
        assert!(exploded, "HK69 40mm grenade must detonate on impact/target");
        assert!(!gw.bots[0].alive, "HK69 direct/close blast should eliminate unarmored bot");
        assert!(!gw.kill_feed.is_empty(), "bot elimination must append kill_feed entry");

        // Advance 3 seconds (375 ticks) and confirm bot respawns with full HP
        for _ in 0..380 {
            gw.step_tick(&PlayerInput::default());
        }
        assert!(gw.bots[0].alive && (gw.bots[0].health - 100.0).abs() < 0.1);
    }

    #[test]
    fn wall_jump_chain_decay_and_events_emit_cleanly() {
        let cfg = PhysicsConfig::urt_jump_mode();
        let world = CollisionWorld::new(vec![
            ConvexBrush::from_box(
                1,
                Vec3::new(-500.0, -500.0, -32.0),
                Vec3::new(500.0, 500.0, 0.0),
                "concrete/floor_grid",
                surface_flags::NONE,
                None,
            ),
            ConvexBrush::from_box(
                2,
                Vec3::new(-500.0, 20.0, 0.0),
                Vec3::new(500.0, 52.0, 512.0),
                "metal/walljump_panel",
                surface_flags::NONE,
                None,
            ),
        ]);
        let mut state = PlayerState::spawn(Vec3::new(0.0, 2.0, 120.0), 0.0, &cfg);
        let mut vzs = Vec::new();
        let mut events = Vec::new();

        for _ in 0..3 {
            // Release jump & glide into the +Y wall (`y = 20`, hull maxs.y = 15 -> flush at y = 4.875)
            // so authentic `PM_SlideMove` wall contact registers while descending
            for _ in 0..cfg.wall_jump_cooldown_ticks + 2 {
                state.pos = Vec3::new(0.0, 4.5, 120.0);
                state.vel = Vec3::new(0.0, 120.0, -250.0);
                state.on_ground = false;
                pmove_step_with_events(
                    &mut state,
                    &PlayerInput {
                        right: -1.0,
                        ..Default::default()
                    },
                    &world,
                    &cfg,
                    &mut Vec::new(),
                );
            }
            assert!(state.wall_contact, "must have active PM_SlideMove wall contact against +Y wall");
            pmove_step_with_events(
                &mut state,
                &PlayerInput {
                    right: -1.0,
                    buttons: buttons::JUMP,
                    ..Default::default()
                },
                &world,
                &cfg,
                &mut events,
            );
            assert!(state.just_wall_jumped);
            vzs.push(state.vel.z);
        }

        // Real UrT 4.3.4 (`wall_jump_3x.json`): equal-strength [1.0, 1.0, 1.0] chain (270 - 6.4 -> 264 QU/s)
        // and all 3 cleanly reset negative downward fall velocity!
        assert_eq!(
            vzs,
            vec![264.0, 264.0, 264.0],
            "expected UrT 4.3.4 equal-strength [1.0, 1.0, 1.0] wall-jump vertical velocity [264, 264, 264], got {:?}",
            vzs
        );
        assert!(events.contains(&SimEvent::WallJump { chain: 1 }));
        assert!(events.contains(&SimEvent::WallJump { chain: 2 }));
        assert!(events.contains(&SimEvent::WallJump { chain: 3 }));
    }

    #[test]
    fn bsp_teleporter_volume_teleports_player_and_zeros_velocity() {
        let mut gw = GameWorld::with_arena_and_config(flat_arena(), PhysicsConfig::urt_jump_mode());
        gw.teleporters.push(TeleporterVolume {
            min: Vec3::new(90.0, -64.0, 0.0),
            max: Vec3::new(140.0, 64.0, 96.0),
            dest_pos: Vec3::new(600.0, -250.0, 128.0),
            dest_yaw: 1.5708,
        });

        // Sprint straight into the teleporter portal along +X
        let mut teleported = false;
        for tick in 1..=100 {
            gw.step_tick(&PlayerInput {
                tick,
                forward: 1.0,
                buttons: buttons::SPRINT,
                ..Default::default()
            });
            if (gw.player.pos.x - 600.0).abs() < 1e-3 && (gw.player.pos.y + 250.0).abs() < 1e-3 {
                teleported = true;
                assert!((gw.player.pos.z - 128.0).abs() < 1e-3);
                assert!((gw.player.yaw - 1.5708).abs() < 1e-3);
                assert_eq!(gw.player.vel, Vec3::ZERO);
                break;
            }
        }
        assert!(teleported, "player hull intersecting TeleporterVolume must teleport cleanly");
    }

    #[test]
    fn noclip_and_god_mode_work_cleanly() {
        let mut arena = flat_arena();
        // Solid wall directly in front of spawn at X = 40..80
        arena.brushes.push(ConvexBrush::from_box(
            2,
            Vec3::new(40.0, -200.0, 0.0),
            Vec3::new(80.0, 200.0, 256.0),
            "concrete/urban_wall",
            surface_flags::NONE,
            None,
        ));
        let mut gw = GameWorld::with_arena_and_config(arena, PhysicsConfig::urt_authentic());

        // God mode prevents fall damage/bleed/stamina loss
        gw.set_god_mode(true);
        gw.player.pos = Vec3::new(0.0, 0.0, 200.0);
        gw.player.vel = Vec3::new(0.0, 0.0, -800.0);
        for tick in 1..=60 {
            gw.step_tick(&PlayerInput {
                tick,
                ..Default::default()
            });
        }
        assert_eq!(gw.player.health, 100.0);
        assert_eq!(gw.player.bleed_stacks, 0);
        assert_eq!(gw.player.stamina, gw.cfg.stamina_max);

        // Noclip flies cleanly right through the solid wall at X = 40..80
        gw.set_noclip(true);
        for tick in 61..=100 {
            gw.step_tick(&PlayerInput {
                tick,
                forward: 1.0,
                buttons: buttons::SPRINT,
                ..Default::default()
            });
        }
        assert!(
            gw.player.pos.x > 120.0,
            "noclip must pass straight through solid wall, got x={:.1}",
            gw.player.pos.x
        );
    }

    #[test]
    fn push_trigger_launches_player_ballistically_and_clears_ground_state() {
        let mut gw = GameWorld::with_arena_and_config(flat_arena(), PhysicsConfig::urt_jump_mode());
        gw.set_push_triggers(vec![PushTrigger {
            bounds: Aabb::new(Vec3::new(60.0, -48.0, 0.0), Vec3::new(120.0, 48.0, 32.0)),
            launch_vel: Vec3::new(150.0, 0.0, 900.0),
        }]);

        let mut launched = false;
        let mut max_z = gw.player.pos.z;
        for tick in 1..=160 {
            gw.step_tick(&PlayerInput {
                tick,
                forward: if launched { 0.0 } else { 1.0 },
                buttons: if launched { 0 } else { buttons::SPRINT },
                ..Default::default()
            });
            if !launched && gw.player.vel.z > 800.0 {
                launched = true;
                assert!(!gw.player.on_ground);
                assert!(!gw.player.jump_held);
            }
            max_z = max_z.max(gw.player.pos.z);
        }
        assert!(launched, "player walking into PushTrigger must launch");
        assert!(
            max_z > 450.0,
            "900 QU/s vertical push pad should lift player > 450 QU, got max_z={max_z:.1}"
        );
    }
}
