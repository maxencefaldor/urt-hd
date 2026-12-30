use serde::{Deserialize, Serialize};
use sim_core::world_sim::TeleporterVolume;
use sim_core::{
    all_weapon_specs, build_calibration_bots, weapon_spec, Aabb, ArenaDefinition, BotEntity,
    ConvexBrush, FireMode, GameWorld, GearItem, GrenadeType, ImpactDecal, KillFeedEntry,
    LiquidKind, LiquidVolume, MovementMode, PhysicsConfig, Plane, PlayerInput, Projectile,
    PushTrigger, SmokeCloud, TracerSegment, Vec3, WeaponId, WeaponRuntimeState, WeaponSpec,
    ALL_GEAR, TICK_DT, TICK_RATE,
};
use wasm_bindgen::prelude::*;

#[derive(Deserialize)]
struct BspTeleporterInputDto {
    #[serde(default)]
    bounds: Option<Aabb>,
    #[serde(default)]
    min: Option<Vec3>,
    #[serde(default)]
    max: Option<Vec3>,
    dest_pos: Vec3,
    #[serde(default)]
    dest_yaw: f32,
}

#[derive(Deserialize)]
struct BspLiquidVolumeInputDto {
    kind: LiquidKind,
    bounds: Aabb,
    #[serde(default)]
    planes: Vec<Plane>,
}

#[derive(Deserialize)]
struct BspPushTriggerInputDto {
    bounds: Aabb,
    launch_vel: Vec3,
}

#[derive(Deserialize)]
struct BspMapInputDto {
    #[serde(default, alias = "name")]
    map_name: String,
    spawn_pos: Vec3,
    #[serde(default)]
    spawn_yaw: f32,
    #[serde(default, alias = "brushes")]
    collision_brushes: Vec<ConvexBrush>,
    #[serde(default)]
    liquid_volumes: Vec<BspLiquidVolumeInputDto>,
    #[serde(default)]
    push_triggers: Vec<BspPushTriggerInputDto>,
    #[serde(default)]
    teleporters: Vec<BspTeleporterInputDto>,
}

#[derive(Serialize)]
struct WeaponCatalogEntry {
    str_id: &'static str,
    default_slot: u8,
    #[serde(flatten)]
    spec: WeaponSpec,
}

#[derive(Serialize)]
struct GearCatalogEntry {
    id: &'static str,
    enum_id: GearItem,
    name: &'static str,
    description: &'static str,
}

#[derive(Serialize)]
struct WeaponsCatalogDto {
    weapons: Vec<WeaponCatalogEntry>,
    gear: Vec<GearCatalogEntry>,
}

#[derive(Serialize)]
struct LoadoutSlotDto {
    slot: u8,
    weapon_id: &'static str,
    name: String,
    mag: u16,
    mag_size: u16,
    reserve: u16,
    fire_mode: &'static str,
}

#[derive(Serialize)]
struct LoadoutStateDto {
    primary: &'static str,
    secondary: Option<&'static str>,
    sidearm: &'static str,
    grenade: &'static str,
    gear: Vec<&'static str>,
    active_slot: u8,
    slots: Vec<LoadoutSlotDto>,
    he_grenades: u8,
    smoke_grenades: u8,
    silencer_active: bool,
    laser_active: bool,
    tac_goggles_active: bool,
}

#[derive(Serialize)]
struct CombatStateDto<'a> {
    bots: &'a [BotEntity],
    projectiles: &'a [Projectile],
    smoke_clouds: &'a [SmokeCloud],
    tracers: &'a [TracerSegment],
    decals: &'a [ImpactDecal],
    kill_feed: &'a [KillFeedEntry],
}

#[inline]
fn fire_mode_str(mode: FireMode) -> &'static str {
    match mode {
        FireMode::Auto => "auto",
        FireMode::Burst => "burst",
        FireMode::Semi => "semi",
    }
}

#[inline]
fn grenade_type_str(grenade: GrenadeType) -> &'static str {
    match grenade {
        GrenadeType::He => "he",
        GrenadeType::Smoke => "smoke",
    }
}

fn gear_catalog_entry(item: GearItem) -> GearCatalogEntry {
    let (name, description) = match item {
        GearItem::Kevlar => (
            "Kevlar Vest",
            "Mitigates torso ballistic damage by up to 35%",
        ),
        GearItem::Helmet => (
            "Tactical Helmet",
            "Mitigates headshot ballistic damage by up to 38%",
        ),
        GearItem::Silencer => (
            "Suppressor",
            "Dampens report, muzzle flash, and recoil on compatible weapons",
        ),
        GearItem::LaserSight => (
            "Laser Sight",
            "Reduces spread by 35% and projects tactical laser dot",
        ),
        GearItem::Medkit => (
            "Medkit",
            "Fast 1.4s bandaging and heals up to 90 HP",
        ),
        GearItem::ExtraAmmo => (
            "Extra Ammo",
            "+1 reserve magazine per firearm and +1 primary grenade",
        ),
        GearItem::TacGoggles => (
            "Tac Goggles",
            "Toggleable thermal / night-vision enemy highlight",
        ),
    };
    GearCatalogEntry {
        id: item.str_id(),
        enum_id: item,
        name,
        description,
    }
}

/// Browser-side handle to the deterministic 125Hz Rust UrT simulation world.
#[wasm_bindgen]
pub struct SimWorld {
    world: GameWorld,
}

impl SimWorld {
    fn from_arena_json_inner(arena_json: &str) -> Result<Self, String> {
        let arena: ArenaDefinition =
            serde_json::from_str(arena_json).map_err(|e| e.to_string())?;
        let is_calibration = arena.name == "ut_calibration_yard";
        let mut world = GameWorld::with_arena_and_config(arena, PhysicsConfig::urt_authentic());
        if is_calibration {
            world.bots = build_calibration_bots();
        }
        Ok(Self { world })
    }

    fn load_arena_json_inner(&mut self, arena_json: &str) -> Result<(), String> {
        let arena: ArenaDefinition =
            serde_json::from_str(arena_json).map_err(|e| e.to_string())?;
        let cfg = self.world.cfg.clone();
        let loadout = self.world.loadout.clone();
        let god_mode = self.world.god_mode;
        let is_calibration = arena.name == "ut_calibration_yard";
        let mut next = GameWorld::with_arena_and_config(arena, cfg);
        next.loadout = loadout.clone();
        next.weapon_state = WeaponRuntimeState::from_loadout(&loadout);
        next.set_god_mode(god_mode);
        if is_calibration {
            next.bots = build_calibration_bots();
        }
        self.world = next;
        Ok(())
    }

    fn load_bsp_map_json_inner(&mut self, bsp_json: &str) -> Result<(), String> {
        let dto: BspMapInputDto = serde_json::from_str(bsp_json).map_err(|e| e.to_string())?;
        let arena = ArenaDefinition {
            name: if dto.map_name.is_empty() {
                "bsp_map".to_string()
            } else {
                dto.map_name
            },
            spawn_pos: dto.spawn_pos,
            spawn_yaw: dto.spawn_yaw,
            brushes: dto.collision_brushes,
        };

        let mut teleporters = Vec::with_capacity(dto.teleporters.len());
        for tp in dto.teleporters {
            let bounds = if let Some(b) = tp.bounds {
                Some(b)
            } else if let (Some(min), Some(max)) = (tp.min, tp.max) {
                Some(Aabb::new(min, max))
            } else {
                None
            };
            if let Some(b) = bounds {
                teleporters.push(TeleporterVolume {
                    min: b.min,
                    max: b.max,
                    dest_pos: tp.dest_pos,
                    dest_yaw: tp.dest_yaw,
                });
            }
        }

        let liquid_volumes: Vec<LiquidVolume> = dto
            .liquid_volumes
            .into_iter()
            .map(|lv| LiquidVolume {
                kind: lv.kind,
                bounds: lv.bounds,
                planes: lv.planes,
            })
            .collect();

        let push_triggers: Vec<PushTrigger> = dto
            .push_triggers
            .into_iter()
            .map(|pt| PushTrigger {
                bounds: pt.bounds,
                launch_vel: pt.launch_vel,
            })
            .collect();

        let cfg = self.world.cfg.clone();
        let loadout = self.world.loadout.clone();
        let god_mode = self.world.god_mode;
        let mut next = GameWorld::with_arena_and_config(arena, cfg);
        next.loadout = loadout.clone();
        next.weapon_state = WeaponRuntimeState::from_loadout(&loadout);
        next.set_liquid_volumes(liquid_volumes);
        next.set_push_triggers(push_triggers);
        next.set_teleporters(teleporters);
        next.set_god_mode(god_mode);
        self.world = next;
        Ok(())
    }

    fn set_config_json_inner(&mut self, json: &str) -> Result<(), String> {
        let parsed: PhysicsConfig = serde_json::from_str(json).map_err(|e| e.to_string())?;
        self.world.set_config(parsed);
        Ok(())
    }

    fn set_gear_json_inner(&mut self, gear_ids_json: &str) -> Result<(), String> {
        let ids: Vec<String> = serde_json::from_str(gear_ids_json).map_err(|e| e.to_string())?;
        let mut parsed = Vec::with_capacity(ids.len());
        for raw in ids {
            let item = GearItem::from_str_id(&raw)
                .ok_or_else(|| format!("unknown gear item id: '{raw}'"))?;
            parsed.push(item);
        }
        self.world.set_gear(parsed);
        Ok(())
    }

    fn weapons_catalog_json_inner(&self) -> Result<String, String> {
        let weapons = all_weapon_specs()
            .into_iter()
            .map(|spec| WeaponCatalogEntry {
                str_id: spec.id.str_id(),
                default_slot: spec.id.default_slot(),
                spec,
            })
            .collect();
        let gear = ALL_GEAR.iter().copied().map(gear_catalog_entry).collect();
        serde_json::to_string(&WeaponsCatalogDto { weapons, gear }).map_err(|e| e.to_string())
    }

    fn loadout_json_inner(&self) -> Result<String, String> {
        let ws = &self.world.weapon_state;
        let lo = &self.world.loadout;
        let slots = ws
            .slots
            .iter()
            .map(|s| {
                let spec = weapon_spec(s.weapon_id);
                LoadoutSlotDto {
                    slot: s.slot,
                    weapon_id: s.weapon_id.str_id(),
                    name: spec.name,
                    mag: s.mag,
                    mag_size: spec.mag_size,
                    reserve: s.reserve,
                    fire_mode: fire_mode_str(s.fire_mode),
                }
            })
            .collect();

        let dto = LoadoutStateDto {
            primary: lo.primary.str_id(),
            secondary: lo.secondary.map(WeaponId::str_id),
            sidearm: lo.sidearm.str_id(),
            grenade: grenade_type_str(lo.grenade),
            gear: lo.gear.iter().copied().map(GearItem::str_id).collect(),
            active_slot: ws.active_slot,
            slots,
            he_grenades: ws.he_grenades,
            smoke_grenades: ws.smoke_grenades,
            silencer_active: ws.silencer_active,
            laser_active: ws.laser_active,
            tac_goggles_active: ws.tac_goggles_active,
        };
        serde_json::to_string(&dto).map_err(|e| e.to_string())
    }

    fn combat_state_json_inner(&self) -> Result<String, String> {
        let dto = CombatStateDto {
            bots: &self.world.bots,
            projectiles: &self.world.projectiles,
            smoke_clouds: &self.world.smoke_clouds,
            tracers: &self.world.tracers,
            decals: &self.world.decals,
            kill_feed: &self.world.kill_feed,
        };
        serde_json::to_string(&dto).map_err(|e| e.to_string())
    }

    fn take_events_json_inner(&mut self) -> Result<String, String> {
        let events = self.world.take_events();
        serde_json::to_string(&events).map_err(|e| e.to_string())
    }
}

#[wasm_bindgen]
impl SimWorld {
    /// Initializes the UrT Calibration Yard with authentic 125Hz UrT 4.3 physics,
    /// full 17-weapon combat simulation, default loadout, and 6 tactical bots.
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self {
            world: GameWorld::new(),
        }
    }

    /// Constructs a `SimWorld` directly from a compiled `ArenaDefinition` JSON string
    /// (e.g. compiled TrenchBroom maps like `ut_turnpike_mini.json`).
    pub fn from_arena_json(arena_json: &str) -> Result<SimWorld, JsValue> {
        Self::from_arena_json_inner(arena_json).map_err(|e| JsValue::from_str(&e))
    }

    pub fn tick_rate(&self) -> u32 {
        TICK_RATE
    }

    pub fn tick_dt(&self) -> f32 {
        TICK_DT
    }

    /// Executes exactly one deterministic 125Hz (`8ms`) world tick (movement + combat + bots + VFX).
    pub fn step(&mut self, forward: f32, right: f32, yaw: f32, pitch: f32, buttons: u32) {
        let input = PlayerInput {
            tick: self.world.player.tick.wrapping_add(1),
            forward,
            right,
            yaw,
            pitch,
            buttons,
        };
        self.world.step_tick(&input);
    }

    /// Packs player movement, strafe telemetry, combat HUD, Jump Mode, and water state into a flat
    /// 57-float buffer (zero JSON overhead on the 125Hz / 240Hz hot path).
    ///
    /// Layout (57 floats; indices `0..=54` preserved identically):
    /// `[0..3]`   pos (x, y, z) in Quake Units (Z-up)
    /// `[3..6]`   vel (x, y, z) in QU/s
    /// `[6..8]`   yaw, pitch (radians)
    /// `[8]`      view_height (QU)
    /// `[9]`      horizontal_speed (QU/s)
    /// `[10]`     peak_speed (QU/s)
    /// `[11]`     stamina
    /// `[12]`     effective_max_stamina
    /// `[13]`     wall_jumps_used
    /// `[14]`     wall_jump_max_chain
    /// `[15]`     mode (0=Grounded, 1=Airborne, 2=Powersliding, 3=LedgeGrab, 4=Ladder)
    /// `[16]`     on_ground (0 or 1)
    /// `[17]`     is_crouched (0 or 1)
    /// `[18]`     is_sprinting (0 or 1)
    /// `[19]`     is_exhausted (0 or 1)
    /// `[20]`     last_jump_distance (QU)
    /// `[21]`     optimal_strafe_angle_deg
    /// `[22]`     actual_strafe_angle_deg
    /// `[23]`     strafe_efficiency (0..1)
    /// `[24]`     just_jumped (0 or 1)
    /// `[25]`     just_wall_jumped (0 or 1)
    /// `[26]`     just_landed_speed (QU/s)
    /// `[27]`     tick
    /// `[28]`     health (0..100)
    /// `[29]`     bleed_stacks
    /// `[30]`     limp_ticks
    /// `[31]`     takeoff_speed (QU/s — live Circle-Jump takeoff readout)
    /// `[32]`     active_slot (0..3)
    /// `[33]`     mag_ammo
    /// `[34]`     reserve_ammo
    /// `[35]`     is_reloading (0 or 1)
    /// `[36]`     reload_progress (0..1)
    /// `[37]`     is_bandaging (0 or 1)
    /// `[38]`     bandage_progress (0..1)
    /// `[39]`     ads_stage (0, 1, 2)
    /// `[40]`     zoom_factor (1.0, 1.25, 2.0, 2.5, 5.0, 6.0)
    /// `[41]`     current_spread
    /// `[42]`     recoil_pitch
    /// `[43]`     recoil_yaw
    /// `[44]`     he_grenades
    /// `[45]`     smoke_grenades
    /// `[46]`     tac_goggles_active (0 or 1)
    /// `[47]`     hit_marker_ticks
    /// `[48]`     hit_marker_headshot (0 or 1)
    /// `[49]`     hit_marker_kill (0 or 1)
    /// `[50]`     player_kills
    /// `[51]`     jump_timer_secs (`jump_timer_ticks / 125.0`)
    /// `[52]`     has_checkpoint (0 or 1)
    /// `[53]`     silencer_active (0 or 1)
    /// `[54]`     laser_active (0 or 1)
    /// `[55]`     water_level (0=dry, 1=feet, 2=waist/swim, 3=eyes submerged)
    /// `[56]`     water_type (0=none, 1=water, 2=slime, 3=lava)
    pub fn snapshot_f32(&self) -> Vec<f32> {
        let p = &self.world.player;
        let ws = &self.world.weapon_state;
        let slot = ws.active_slot_state();

        let mode_id = match p.mode {
            MovementMode::Grounded => 0.0,
            MovementMode::Airborne => 1.0,
            MovementMode::Powersliding => 2.0,
            MovementMode::LedgeGrab => 3.0,
            MovementMode::Ladder => 4.0,
        };

        let is_reloading = ws.reload_ticks_remaining > 0;
        let reload_progress = if is_reloading && ws.reload_total_ticks > 0 {
            (1.0 - (ws.reload_ticks_remaining as f32 / ws.reload_total_ticks as f32))
                .clamp(0.0, 1.0)
        } else {
            0.0
        };

        let is_bandaging = ws.bandage_ticks_remaining > 0;
        let bandage_progress = if is_bandaging && ws.bandage_total_ticks > 0 {
            (1.0 - (ws.bandage_ticks_remaining as f32 / ws.bandage_total_ticks as f32))
                .clamp(0.0, 1.0)
        } else {
            0.0
        };

        vec![
            p.pos.x,
            p.pos.y,
            p.pos.z,
            p.vel.x,
            p.vel.y,
            p.vel.z,
            p.yaw,
            p.pitch,
            p.view_height,
            p.horizontal_speed,
            p.peak_speed,
            p.stamina,
            p.effective_max_stamina(&self.world.cfg),
            p.wall_jumps_used as f32,
            self.world.cfg.wall_jump_max_chain as f32,
            mode_id,
            if p.on_ground { 1.0 } else { 0.0 },
            if p.is_crouched { 1.0 } else { 0.0 },
            if p.is_sprinting { 1.0 } else { 0.0 },
            if p.is_exhausted { 1.0 } else { 0.0 },
            p.last_jump_distance,
            p.optimal_strafe_angle_deg,
            p.actual_strafe_angle_deg,
            p.strafe_efficiency,
            if p.just_jumped { 1.0 } else { 0.0 },
            if p.just_wall_jumped { 1.0 } else { 0.0 },
            p.just_landed_speed,
            p.tick as f32,
            // Extended combat & telemetry [28..=54]
            p.health,
            p.bleed_stacks as f32,
            p.limp_ticks as f32,
            p.takeoff_speed,
            ws.active_slot as f32,
            slot.mag as f32,
            slot.reserve as f32,
            if is_reloading { 1.0 } else { 0.0 },
            reload_progress,
            if is_bandaging { 1.0 } else { 0.0 },
            bandage_progress,
            ws.scope_stage as f32,
            self.world.current_zoom_factor(),
            ws.current_spread,
            ws.recoil_pitch_offset,
            ws.recoil_yaw_offset,
            ws.he_grenades as f32,
            ws.smoke_grenades as f32,
            if ws.tac_goggles_active { 1.0 } else { 0.0 },
            self.world.hit_marker_ticks as f32,
            if self.world.hit_marker_headshot { 1.0 } else { 0.0 },
            if self.world.hit_marker_kill { 1.0 } else { 0.0 },
            self.world.player_kills as f32,
            self.world.jump_timer_ticks as f32 / (TICK_RATE as f32),
            if self.world.checkpoint.is_some() { 1.0 } else { 0.0 },
            if ws.silencer_active { 1.0 } else { 0.0 },
            if ws.laser_active { 1.0 } else { 0.0 },
            // Water submersion state [55..=56]
            p.water_level as f32,
            p.water_type as f32,
        ]
    }

    pub fn ground_material_id(&self) -> String {
        self.world.player.ground_material_id.clone()
    }

    pub fn respawn(&mut self) {
        self.world.respawn();
    }

    pub fn reset_peak_speed(&mut self) {
        self.world.reset_peak_speed();
    }

    /// Exports the exact collision brush geometry + semantic material IDs for rendering.
    pub fn arena_json(&self) -> Result<String, JsValue> {
        serde_json::to_string(&self.world.arena).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// Hot-swaps the active arena geometry (e.g. compiled `ut_turnpike_mini.json`)
    /// without reloading the page, preserving current physics config and loadout.
    pub fn load_arena_json(&mut self, arena_json: &str) -> Result<(), JsValue> {
        self.load_arena_json_inner(arena_json)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Loads a `crates/bsp-loader` JSON map (`{ map_name, spawn_pos, spawn_yaw, collision_brushes, teleporters }`),
    /// builds the exact `CollisionWorld` BVH, registers all native `TeleporterVolume` triggers, and spawns the player.
    pub fn load_bsp_map_json(&mut self, bsp_json: &str) -> Result<(), JsValue> {
        self.load_bsp_map_json_inner(bsp_json)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Alias for `load_bsp_map_json`: loads BSP collision brushes + native teleporter triggers from JSON.
    pub fn load_bsp_collision_json(&mut self, bsp_json: &str) -> Result<(), JsValue> {
        self.load_bsp_map_json_inner(bsp_json)
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn set_noclip(&mut self, enabled: bool) {
        self.world.set_noclip(enabled);
    }

    pub fn is_noclip(&self) -> bool {
        self.world.noclip
    }

    pub fn set_god_mode(&mut self, enabled: bool) {
        self.world.set_god_mode(enabled);
    }

    pub fn is_god_mode(&self) -> bool {
        self.world.god_mode
    }

    pub fn teleporter_count(&self) -> u32 {
        self.world.teleporters.len() as u32
    }

    pub fn liquid_volume_count(&self) -> u32 {
        self.world.world.liquid_volumes().len() as u32
    }

    pub fn push_trigger_count(&self) -> u32 {
        self.world.push_triggers.len() as u32
    }

    pub fn config_json(&self) -> Result<String, JsValue> {
        serde_json::to_string(&self.world.cfg).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    pub fn set_config_json(&mut self, json: &str) -> Result<(), JsValue> {
        self.set_config_json_inner(json)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Switches between built-in verified physics presets ("urt_authentic", "urt_jump_mode", "quake3_classic").
    pub fn apply_preset(&mut self, preset: &str) -> Result<String, JsValue> {
        self.world.apply_preset(preset);
        self.config_json()
    }

    // =========================================================================
    // Weapons, Armory & Tactical Combat Bridge
    // =========================================================================

    pub fn active_weapon_id(&self) -> String {
        self.world.weapon_state.active_weapon_id().str_id().to_string()
    }

    pub fn active_fire_mode(&self) -> String {
        fire_mode_str(self.world.weapon_state.active_slot_state().fire_mode).to_string()
    }

    /// Returns JSON catalog of all 17 UrT weapon specs and 7 tactical gear items.
    pub fn weapons_catalog_json(&self) -> Result<String, JsValue> {
        self.weapons_catalog_json_inner()
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Returns JSON of active loadout selections, gear, attachments, and per-slot ammo state.
    pub fn loadout_json(&self) -> Result<String, JsValue> {
        self.loadout_json_inner()
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn select_weapon_slot(&mut self, slot: u8) -> bool {
        self.world.select_weapon_slot(slot)
    }

    pub fn equip_weapon(&mut self, weapon_id: &str) -> bool {
        match WeaponId::from_str_id(weapon_id) {
            Some(id) => {
                self.world.equip_weapon(id);
                true
            }
            None => false,
        }
    }

    pub fn set_gear_json(&mut self, gear_ids_json: &str) -> Result<(), JsValue> {
        self.set_gear_json_inner(gear_ids_json)
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn set_grenade_type(&mut self, is_smoke: bool) {
        self.world.set_grenade_type(if is_smoke {
            GrenadeType::Smoke
        } else {
            GrenadeType::He
        });
    }

    pub fn toggle_fire_mode(&mut self) -> String {
        fire_mode_str(self.world.toggle_fire_mode()).to_string()
    }

    pub fn toggle_ads(&mut self) -> u8 {
        self.world.toggle_ads()
    }

    pub fn start_reload(&mut self) -> bool {
        self.world.start_reload()
    }

    pub fn start_bandage(&mut self) -> bool {
        self.world.start_bandage()
    }

    pub fn throw_grenade(&mut self, is_smoke: bool) -> bool {
        self.world.throw_grenade(is_smoke)
    }

    pub fn toggle_tac_goggles(&mut self) -> bool {
        self.world.toggle_tac_goggles()
    }

    // =========================================================================
    // Jump Mode Checkpoints & Timer
    // =========================================================================

    pub fn save_checkpoint(&mut self) {
        self.world.save_checkpoint();
    }

    pub fn load_checkpoint(&mut self) -> bool {
        self.world.load_checkpoint()
    }

    pub fn reset_jump_timer(&mut self) {
        self.world.reset_jump_timer();
    }

    // =========================================================================
    // Discrete Audio/VFX Event Stream & Renderable Combat Snapshot
    // =========================================================================

    /// Drains all discrete simulation & audio events emitted since the last call.
    pub fn take_events_json(&mut self) -> Result<String, JsValue> {
        self.take_events_json_inner()
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Serializes `{ bots, projectiles, smoke_clouds, tracers, decals, kill_feed }` for 3D rendering.
    pub fn combat_state_json(&self) -> Result<String, JsValue> {
        self.combat_state_json_inner()
            .map_err(|e| JsValue::from_str(&e))
    }
}

impl Default for SimWorld {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim_core::buttons;

    #[test]
    fn snapshot_has_57_floats_and_preserves_legacy_indices() {
        let mut sim = SimWorld::new();
        sim.step(0.0, 0.0, 0.0, 0.0, 0);
        let snap = sim.snapshot_f32();
        assert_eq!(snap.len(), 57);
        assert_eq!(snap[27], 1.0); // tick
        assert_eq!(snap[28], 100.0); // health
        assert_eq!(snap[32], 0.0); // active_slot (Primary = LR300)
        assert_eq!(snap[33], 30.0); // LR300 mag_ammo
        assert_eq!(snap[34], 60.0); // LR300 reserve_ammo
        assert_eq!(snap[40], 1.0); // zoom_factor hipfire
        assert_eq!(snap[44], 2.0); // default HE grenades
        assert_eq!(snap[45], 1.0); // default smoke grenades
        assert_eq!(snap[52], 0.0); // no checkpoint yet
        assert_eq!(snap[55], 0.0); // dry water_level
        assert_eq!(snap[56], 0.0); // no water_type
    }

    #[test]
    fn weapons_catalog_and_armory_controls_work_end_to_end() {
        let mut sim = SimWorld::new();
        let catalog_raw = sim.weapons_catalog_json_inner().expect("catalog json");
        let catalog: serde_json::Value = serde_json::from_str(&catalog_raw).unwrap();
        assert_eq!(catalog["weapons"].as_array().unwrap().len(), 17);
        assert_eq!(catalog["gear"].as_array().unwrap().len(), 7);

        assert_eq!(sim.active_weapon_id(), "lr300");
        assert_eq!(sim.active_fire_mode(), "auto");
        assert_eq!(sim.toggle_fire_mode(), "burst");
        assert_eq!(sim.toggle_fire_mode(), "semi");
        assert_eq!(sim.toggle_fire_mode(), "auto");

        // Equip SR-8 and verify 2-stage scope zoom (2.5x -> 6.0x -> 1.0x)
        assert!(sim.equip_weapon("sr8"));
        assert_eq!(sim.active_weapon_id(), "sr8");
        assert_eq!(sim.toggle_ads(), 1);
        assert!((sim.snapshot_f32()[40] - 2.5).abs() < 1e-4);
        assert_eq!(sim.toggle_ads(), 2);
        assert!((sim.snapshot_f32()[40] - 6.0).abs() < 1e-4);
        assert_eq!(sim.toggle_ads(), 0);
        assert!((sim.snapshot_f32()[40] - 1.0).abs() < 1e-4);

        // Equip Silencer + LaserSight + TacGoggles on LR300
        assert!(sim.equip_weapon("lr300"));
        sim.set_gear_json_inner(r#"["silencer","laser_sight","tac_goggles"]"#)
            .expect("valid gear");
        assert!(sim.toggle_tac_goggles());
        let snap = sim.snapshot_f32();
        assert_eq!(snap[46], 1.0); // tac_goggles_active
        assert_eq!(snap[53], 1.0); // silencer_active
        assert_eq!(snap[54], 1.0); // laser_active

        // Reject invalid gear cleanly
        assert!(sim.set_gear_json_inner(r#"["jetpack"]"#).is_err());

        // Checkpoints & jump timer
        sim.save_checkpoint();
        assert_eq!(sim.snapshot_f32()[52], 1.0);
        sim.step(1.0, 0.0, 0.0, 0.0, buttons::SPRINT);
        assert!(sim.load_checkpoint());
        sim.reset_jump_timer();
        assert_eq!(sim.snapshot_f32()[51], 0.0);
    }

    #[test]
    fn combat_state_events_and_arena_hot_swap_work_cleanly() {
        let mut sim = SimWorld::new();
        assert!(sim.throw_grenade(false));
        sim.step(0.0, 0.0, 0.0, 0.0, buttons::FIRE);

        let events_raw = sim.take_events_json_inner().expect("events json");
        let events: Vec<serde_json::Value> = serde_json::from_str(&events_raw).unwrap();
        assert!(events.iter().any(|e| e["type"] == "WeaponFire"));

        // Second call drains empty
        let empty_raw = sim.take_events_json_inner().expect("drained events");
        assert_eq!(empty_raw, "[]");

        let combat_raw = sim.combat_state_json_inner().expect("combat json");
        let combat: serde_json::Value = serde_json::from_str(&combat_raw).unwrap();
        assert_eq!(combat["bots"].as_array().unwrap().len(), 6);
        assert_eq!(combat["projectiles"].as_array().unwrap().len(), 1);
        assert!(!combat["tracers"].as_array().unwrap().is_empty());

        // Hot-swap to a custom arena JSON and verify loadout/config preservation
        let custom_arena = r#"{
            "name": "ut_turnpike_test",
            "spawn_pos": { "x": 0.0, "y": 0.0, "z": 28.0 },
            "spawn_yaw": 1.57,
            "brushes": []
        }"#;
        assert!(sim.equip_weapon("ak103"));
        sim.load_arena_json_inner(custom_arena)
            .expect("hot-swap arena");
        assert_eq!(sim.world.arena.name, "ut_turnpike_test");
        assert_eq!(sim.active_weapon_id(), "ak103");
        assert!(sim.world.bots.is_empty());

        let loaded = SimWorld::from_arena_json_inner(custom_arena).expect("from_arena_json");
        assert_eq!(loaded.world.arena.name, "ut_turnpike_test");
    }

    #[test]
    fn load_bsp_map_json_populates_bvh_teleporters_and_noclip_god_mode() {
        let mut sim = SimWorld::new();
        let floor_brush = ConvexBrush::from_box(
            1,
            Vec3::new(-512.0, -512.0, -32.0),
            Vec3::new(1024.0, 512.0, 0.0),
            "concrete/floor_grid",
            0,
            None,
        );
        let bsp_json = serde_json::json!({
            "map_name": "ut42_bstjumps_u2",
            "spawn_pos": { "x": 0.0, "y": 0.0, "z": 24.03125 },
            "spawn_yaw": 0.0,
            "collision_brushes": [floor_brush],
            "render_meshes": [],
            "lightmap_atlas_png_b64": "",
            "teleporters": [
                {
                    "target": "stage_2",
                    "model_index": 1,
                    "bounds": {
                        "min": { "x": 70.0, "y": -64.0, "z": 0.0 },
                        "max": { "x": 120.0, "y": 64.0, "z": 96.0 }
                    },
                    "dest_pos": { "x": 500.0, "y": 120.0, "z": 64.0 },
                    "dest_yaw": 1.5708
                }
            ]
        })
        .to_string();

        sim.load_bsp_map_json_inner(&bsp_json)
            .expect("load_bsp_map_json");
        assert_eq!(sim.world.arena.name, "ut42_bstjumps_u2");
        assert_eq!(sim.teleporter_count(), 1);

        // Sprint straight into the stage portal and verify teleport
        let mut reached = false;
        for _ in 0..80 {
            sim.step(1.0, 0.0, 0.0, 0.0, buttons::SPRINT);
            let snap = sim.snapshot_f32();
            if (snap[0] - 500.0).abs() < 1e-2 && (snap[1] - 120.0).abs() < 1e-2 {
                reached = true;
                assert_eq!(snap[3], 0.0);
                assert_eq!(snap[4], 0.0);
                assert_eq!(snap[5], 0.0);
                break;
            }
        }
        assert!(reached, "BSP teleporter volume must teleport player cleanly");

        // Verify noclip & god_mode toggles
        sim.set_god_mode(true);
        assert!(sim.is_god_mode());
        sim.set_noclip(true);
        assert!(sim.is_noclip());
        let x0 = sim.snapshot_f32()[0];
        for _ in 0..20 {
            sim.step(1.0, 0.0, 0.0, 0.0, buttons::SPRINT);
        }
        assert!(sim.snapshot_f32()[0] > x0 + 100.0);
        sim.set_noclip(false);
        assert!(!sim.is_noclip());
    }

    #[test]
    fn load_bsp_map_json_loads_liquids_and_push_triggers_and_exposes_water_snapshot() {
        let mut sim = SimWorld::new();
        let pool_floor = ConvexBrush::from_box(
            1,
            Vec3::new(-512.0, -512.0, -320.0),
            Vec3::new(512.0, 512.0, -256.0),
            "concrete/floor_grid",
            0,
            None,
        );
        let water_vol = LiquidVolume::from_box(
            LiquidKind::Water,
            Vec3::new(-256.0, -256.0, -256.0),
            Vec3::new(256.0, 256.0, 0.0),
        );
        let bsp_json = serde_json::json!({
            "map_name": "water_and_push_test",
            "spawn_pos": { "x": 0.0, "y": 0.0, "z": -120.0 },
            "spawn_yaw": 0.0,
            "collision_brushes": [pool_floor],
            "liquid_volumes": [
                {
                    "kind": "Water",
                    "contents": 32,
                    "shader_name": "textures/bstjumps1_sfx/water",
                    "bounds": water_vol.bounds,
                    "planes": water_vol.planes
                }
            ],
            "push_triggers": [
                {
                    "target": "pad_apex",
                    "model_index": 1,
                    "bounds": {
                        "min": { "x": 300.0, "y": -64.0, "z": -256.0 },
                        "max": { "x": 364.0, "y": 64.0, "z": -220.0 }
                    },
                    "launch_vel": { "x": 0.0, "y": 0.0, "z": 1000.0 }
                }
            ],
            "teleporters": []
        })
        .to_string();

        sim.load_bsp_map_json_inner(&bsp_json)
            .expect("load_bsp_map_json with liquids & push triggers");
        assert_eq!(sim.liquid_volume_count(), 1);
        assert_eq!(sim.push_trigger_count(), 1);

        // Swim upward inside the water volume and check snapshot indices [55]=water_level, [56]=water_type
        for _ in 0..80 {
            sim.step(0.0, 0.0, 0.0, 0.0, buttons::JUMP);
        }
        let snap = sim.snapshot_f32();
        assert_eq!(snap.len(), 57);
        assert_eq!(snap[55], 3.0, "eyes submerged must report water_level == 3");
        assert_eq!(snap[56], 1.0, "Water volume must report water_type == 1");
        assert!(snap[5] > 80.0, "holding JUMP underwater must swim upward, vz={}", snap[5]);
    }
}
