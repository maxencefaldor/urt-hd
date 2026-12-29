use crate::collision::CollisionWorld;
use crate::events::SimEvent;
use crate::math::{flat_angle_vectors, Aabb, Vec3};
use crate::state::PlayerState;
use crate::weapons::{GearItem, Loadout, WeaponSpec};
use serde::{Deserialize, Serialize};

/// Timing constants at locked 125Hz simulation tick.
pub const HE_FUSE_TICKS: u16 = 250; // 2.0s
pub const SMOKE_FUSE_TICKS: u16 = 188; // 1.5s
pub const HK69_FUSE_TICKS: u16 = 188; // 1.5s max fuse
pub const THROWN_KNIFE_MAX_TICKS: u16 = 250; // 2.0s flight cap
pub const SMOKE_EXPAND_TICKS: u16 = 188; // 1.5s expansion
pub const SMOKE_DURATION_TICKS: u16 = 2250; // 18.0s cloud lifetime
pub const BOT_RESPAWN_TICKS: u16 = 375; // 3.0s respawn timer
pub const BLEED_INTERVAL_TICKS: u16 = 62; // ~0.5s bleed pulse
pub const BANDAGE_TICKS_STANDARD: u16 = 300; // 2.4s standard bandage
pub const BANDAGE_TICKS_MEDKIT: u16 = 175; // 1.4s fast Medkit bandage
pub const LEG_LIMP_DURATION_TICKS: u16 = 500; // 4.0s leg limp

/// Urban Terror locational hitbox regions.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum HitZone {
    Head,
    Torso,
    Arms,
    Legs,
}

/// Closest ray intersection against a character's locational hitboxes.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HitboxHit {
    pub zone: HitZone,
    pub distance: f32,
    pub point: Vec3,
}

/// Detailed output of an UrT locational damage & armor calculation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DamageResult {
    pub hit_zone: HitZone,
    pub raw_damage: f32,
    pub final_damage: f32,
    pub armor_mitigated: f32,
    pub bleed_added: u8,
    pub caused_limp: bool,
}

/// Exact slab ray-vs-AABB intersection returning entry distance `t in [0.0, max_dist]`.
pub fn ray_intersect_aabb(origin: Vec3, dir: Vec3, max_dist: f32, aabb: Aabb) -> Option<f32> {
    let mut tmin = 0.0_f32;
    let mut tmax = max_dist;

    for axis in 0..3 {
        let o = origin.component(axis);
        let d = dir.component(axis);
        let bmin = aabb.min.component(axis);
        let bmax = aabb.max.component(axis);

        if d.abs() < 1e-7 {
            if o < bmin || o > bmax {
                return None;
            }
        } else {
            let inv_d = 1.0 / d;
            let mut t1 = (bmin - o) * inv_d;
            let mut t2 = (bmax - o) * inv_d;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }

    if tmax < 0.0 || tmin > max_dist {
        None
    } else {
        Some(tmin.max(0.0))
    }
}

/// Constructs exact locational AABB hitboxes (`Head`, `Torso`, `Arms` L/R, `Legs`)
/// around a player/bot hull origin `pos` (where feet are at `pos.z - 24.0`,
/// standing eye height is `pos.z + 38.0`, and crouched eye height is `pos.z + 20.0`).
pub fn character_hitboxes(pos: Vec3, yaw: f32, is_crouched: bool) -> [(HitZone, Aabb); 5] {
    let (_, right) = flat_angle_vectors(yaw);
    let left_arm_center = pos.sub(right.mul(12.5));
    let right_arm_center = pos.add(right.mul(12.5));

    if !is_crouched {
        let head = Aabb::new(
            Vec3::new(pos.x - 7.0, pos.y - 7.0, pos.z + 31.0),
            Vec3::new(pos.x + 7.0, pos.y + 7.0, pos.z + 44.0),
        );
        let torso = Aabb::new(
            Vec3::new(pos.x - 9.0, pos.y - 9.0, pos.z + 4.0),
            Vec3::new(pos.x + 9.0, pos.y + 9.0, pos.z + 31.0),
        );
        let left_arm = Aabb::new(
            Vec3::new(left_arm_center.x - 4.5, left_arm_center.y - 4.5, pos.z + 5.0),
            Vec3::new(left_arm_center.x + 4.5, left_arm_center.y + 4.5, pos.z + 29.0),
        );
        let right_arm = Aabb::new(
            Vec3::new(right_arm_center.x - 4.5, right_arm_center.y - 4.5, pos.z + 5.0),
            Vec3::new(right_arm_center.x + 4.5, right_arm_center.y + 4.5, pos.z + 29.0),
        );
        let legs = Aabb::new(
            Vec3::new(pos.x - 11.0, pos.y - 11.0, pos.z - 24.0),
            Vec3::new(pos.x + 11.0, pos.y + 11.0, pos.z + 4.0),
        );
        [
            (HitZone::Head, head),
            (HitZone::Torso, torso),
            (HitZone::Arms, left_arm),
            (HitZone::Arms, right_arm),
            (HitZone::Legs, legs),
        ]
    } else {
        let head = Aabb::new(
            Vec3::new(pos.x - 7.0, pos.y - 7.0, pos.z + 13.0),
            Vec3::new(pos.x + 7.0, pos.y + 7.0, pos.z + 26.0),
        );
        let torso = Aabb::new(
            Vec3::new(pos.x - 9.0, pos.y - 9.0, pos.z - 6.0),
            Vec3::new(pos.x + 9.0, pos.y + 9.0, pos.z + 13.0),
        );
        let left_arm = Aabb::new(
            Vec3::new(left_arm_center.x - 4.5, left_arm_center.y - 4.5, pos.z - 5.0),
            Vec3::new(left_arm_center.x + 4.5, left_arm_center.y + 4.5, pos.z + 12.0),
        );
        let right_arm = Aabb::new(
            Vec3::new(right_arm_center.x - 4.5, right_arm_center.y - 4.5, pos.z - 5.0),
            Vec3::new(right_arm_center.x + 4.5, right_arm_center.y + 4.5, pos.z + 12.0),
        );
        let legs = Aabb::new(
            Vec3::new(pos.x - 11.0, pos.y - 11.0, pos.z - 24.0),
            Vec3::new(pos.x + 11.0, pos.y + 11.0, pos.z - 6.0),
        );
        [
            (HitZone::Head, head),
            (HitZone::Torso, torso),
            (HitZone::Arms, left_arm),
            (HitZone::Arms, right_arm),
            (HitZone::Legs, legs),
        ]
    }
}

/// Tests a ray `(origin, dir_norm, max_dist)` against a character's locational hitboxes
/// and returns the closest hit zone and world hit point.
pub fn intersect_character_hitboxes(
    origin: Vec3,
    dir: Vec3,
    max_dist: f32,
    pos: Vec3,
    yaw: f32,
    is_crouched: bool,
) -> Option<HitboxHit> {
    let dir_norm = dir.normalize_or_zero();
    if dir_norm.length_sq() < 0.5 || max_dist <= 0.0 {
        return None;
    }

    // Fast broad-phase bounding sphere/box check before testing all 5 hitboxes
    let broad = Aabb::new(
        Vec3::new(pos.x - 18.0, pos.y - 18.0, pos.z - 24.0),
        Vec3::new(pos.x + 18.0, pos.y + 18.0, pos.z + 44.0),
    );
    ray_intersect_aabb(origin, dir_norm, max_dist, broad)?;

    let boxes = character_hitboxes(pos, yaw, is_crouched);
    let mut best: Option<HitboxHit> = None;

    for (zone, aabb) in boxes {
        if let Some(t) = ray_intersect_aabb(origin, dir_norm, max_dist, aabb) {
            if best.is_none_or(|b| t < b.distance) {
                best = Some(HitboxHit {
                    zone,
                    distance: t,
                    point: origin.add(dir_norm.mul(t)),
                });
            }
        }
    }

    best
}

/// Computes authentic UrT locational damage, Helmet/Kevlar armor mitigation, bleeding, and leg limp.
pub fn compute_locational_damage(
    spec: &WeaponSpec,
    hit_zone: HitZone,
    has_kevlar: bool,
    has_helmet: bool,
    wallbang_mult: f32,
) -> DamageResult {
    let base = match hit_zone {
        HitZone::Head => spec.damage_head,
        HitZone::Torso => spec.damage_torso,
        HitZone::Arms => spec.damage_arms,
        HitZone::Legs => spec.damage_legs,
    };
    let raw_damage = base * wallbang_mult.clamp(0.0, 1.0);

    // Helmet mitigates headshots; Kevlar mitigates torso hits (partially pierced by high penetration_power)
    let mit_ratio = match hit_zone {
        HitZone::Head if has_helmet => 0.38 * (1.0 - 0.35 * spec.penetration_power.clamp(0.0, 1.0)),
        HitZone::Torso if has_kevlar => 0.35 * (1.0 - 0.30 * spec.penetration_power.clamp(0.0, 1.0)),
        _ => 0.0,
    };

    let armor_mitigated = raw_damage * mit_ratio;
    let final_damage = (raw_damage - armor_mitigated).max(0.0);

    let bleed_added = if final_damage >= 50.0 {
        spec.bleed_power.max(2)
    } else if final_damage >= 18.0 {
        spec.bleed_power.max(1)
    } else {
        0
    };

    let caused_limp = hit_zone == HitZone::Legs && final_damage >= 10.0;

    DamageResult {
        hit_zone,
        raw_damage,
        final_damage,
        armor_mitigated,
        bleed_added,
        caused_limp,
    }
}

/// Applies locational weapon damage directly to a `PlayerState` respecting `Loadout` armor.
pub fn apply_damage_to_player(
    player: &mut PlayerState,
    loadout: &Loadout,
    spec: &WeaponSpec,
    hit_zone: HitZone,
    wallbang_mult: f32,
) -> DamageResult {
    let res = compute_locational_damage(
        spec,
        hit_zone,
        loadout.has_gear(GearItem::Kevlar),
        loadout.has_gear(GearItem::Helmet),
        wallbang_mult,
    );
    player.health = (player.health - res.final_damage).max(0.0);
    if res.bleed_added > 0 {
        player.bleed_stacks = player.bleed_stacks.saturating_add(res.bleed_added).min(5);
    }
    if res.caused_limp {
        player.limp_ticks = player.limp_ticks.max(LEG_LIMP_DURATION_TICKS);
    }
    res
}

/// Articulated patrolling tactical combat target / bot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BotEntity {
    pub id: u32,
    pub name: String,
    pub pos: Vec3,
    pub vel: Vec3,
    pub yaw: f32,
    pub is_crouched: bool,
    pub health: f32,
    pub max_health: f32,
    pub has_kevlar: bool,
    pub has_helmet: bool,
    pub bleed_stacks: u8,
    pub bleed_tick_accum: u16,
    pub limp_ticks: u16,
    pub alive: bool,
    pub respawn_ticks: u16,
    pub last_hit_zone: Option<HitZone>,
    pub last_hit_ticks_ago: u16,
    pub patrol_start: Vec3,
    pub patrol_end: Vec3,
    pub patrol_speed: f32,
    pub patrol_phase: f32,
}

impl BotEntity {
    pub fn new(
        id: u32,
        name: impl Into<String>,
        patrol_start: Vec3,
        patrol_end: Vec3,
        patrol_speed: f32,
        has_kevlar: bool,
        has_helmet: bool,
    ) -> Self {
        let dir = patrol_end.sub(patrol_start);
        let yaw = if dir.length_2d_sq() > 1e-4 {
            dir.y.atan2(dir.x)
        } else {
            0.0
        };
        Self {
            id,
            name: name.into(),
            pos: patrol_start,
            vel: Vec3::ZERO,
            yaw,
            is_crouched: false,
            health: 100.0,
            max_health: 100.0,
            has_kevlar,
            has_helmet,
            bleed_stacks: 0,
            bleed_tick_accum: 0,
            limp_ticks: 0,
            alive: true,
            respawn_ticks: 0,
            last_hit_zone: None,
            last_hit_ticks_ago: u16::MAX,
            patrol_start,
            patrol_end,
            patrol_speed,
            patrol_phase: 0.0,
        }
    }

    pub fn intersect_ray(&self, origin: Vec3, dir: Vec3, max_dist: f32) -> Option<HitboxHit> {
        if !self.alive {
            return None;
        }
        intersect_character_hitboxes(origin, dir, max_dist, self.pos, self.yaw, self.is_crouched)
    }

    /// Applies locational weapon hit damage; returns `(DamageResult, killed)`.
    pub fn apply_weapon_hit(
        &mut self,
        spec: &WeaponSpec,
        hit_zone: HitZone,
        wallbang_mult: f32,
    ) -> (DamageResult, bool) {
        let res = compute_locational_damage(
            spec,
            hit_zone,
            self.has_kevlar,
            self.has_helmet,
            wallbang_mult,
        );
        let killed = self.apply_direct_damage(
            res.final_damage,
            res.bleed_added,
            res.caused_limp,
            Some(hit_zone),
        );
        (res, killed)
    }

    /// Applies raw damage (explosions, thrown knives, bleed); returns `true` if this killed the bot.
    pub fn apply_direct_damage(
        &mut self,
        damage: f32,
        bleed_added: u8,
        caused_limp: bool,
        zone: Option<HitZone>,
    ) -> bool {
        if !self.alive {
            return false;
        }
        self.health = (self.health - damage).max(0.0);
        if bleed_added > 0 {
            self.bleed_stacks = self.bleed_stacks.saturating_add(bleed_added).min(5);
        }
        if caused_limp {
            self.limp_ticks = self.limp_ticks.max(LEG_LIMP_DURATION_TICKS);
        }
        if zone.is_some() {
            self.last_hit_zone = zone;
            self.last_hit_ticks_ago = 0;
        }
        if self.health <= 0.0 {
            self.alive = false;
            self.respawn_ticks = BOT_RESPAWN_TICKS;
            self.vel = Vec3::ZERO;
            self.bleed_stacks = 0;
            self.limp_ticks = 0;
            true
        } else {
            false
        }
    }

    /// Advances bot patrol, bleed drain, limp decay, and 3-second respawn timer.
    /// Returns `true` if the bot bled out to death on this tick.
    pub fn step_tick(&mut self, dt: f32) -> bool {
        if self.last_hit_ticks_ago < u16::MAX {
            self.last_hit_ticks_ago = self.last_hit_ticks_ago.saturating_add(1);
        }

        if !self.alive {
            if self.respawn_ticks > 0 {
                self.respawn_ticks -= 1;
            }
            if self.respawn_ticks == 0 {
                self.alive = true;
                self.health = self.max_health;
                self.pos = self.patrol_start;
                self.vel = Vec3::ZERO;
                self.patrol_phase = 0.0;
                self.bleed_stacks = 0;
                self.bleed_tick_accum = 0;
                self.limp_ticks = 0;
                self.last_hit_zone = None;
            }
            return false;
        }

        if self.limp_ticks > 0 {
            self.limp_ticks -= 1;
        }

        // Smooth sinusoidal ping-pong patrol along [patrol_start, patrol_end]
        let span = self.patrol_end.sub(self.patrol_start);
        let span_len = span.length();
        if span_len > 1.0 && self.patrol_speed > 0.1 {
            let speed_scale = if self.limp_ticks > 0 { 0.65 } else { 1.0 };
            let angular_speed = (self.patrol_speed * speed_scale) / (span_len * 0.5);
            self.patrol_phase += angular_speed * dt;
            let prev_pos = self.pos;
            let t = 0.5 - 0.5 * self.patrol_phase.cos();
            self.pos = self.patrol_start.lerp(self.patrol_end, t);
            self.vel = self.pos.sub(prev_pos).mul(1.0 / dt);
            if self.vel.length_2d_sq() > 1.0 {
                self.yaw = self.vel.y.atan2(self.vel.x);
            }
        } else {
            self.vel = Vec3::ZERO;
        }

        // Progressive bleeding damage
        if self.bleed_stacks > 0 {
            self.bleed_tick_accum += 1;
            if self.bleed_tick_accum >= BLEED_INTERVAL_TICKS {
                self.bleed_tick_accum = 0;
                let bleed_dmg = (self.bleed_stacks as f32) * 1.5;
                return self.apply_direct_damage(bleed_dmg, 0, false, None);
            }
        }

        false
    }
}

/// Builds the 6 tactical combat targets positioned cleanly across `ut_calibration_yard`.
pub fn build_calibration_bots() -> Vec<BotEntity> {
    vec![
        // 1. Courtyard Left Strafer
        BotEntity::new(
            1,
            "Alpha-1 (Courtyard)",
            Vec3::new(40.0, 120.0, 24.0),
            Vec3::new(40.0, 250.0, 24.0),
            125.0,
            true,
            false,
        ),
        // 2. Courtyard Right Armored Strafer
        BotEntity::new(
            2,
            "Bravo-2 (Courtyard)",
            Vec3::new(160.0, -140.0, 24.0),
            Vec3::new(220.0, -50.0, 24.0),
            115.0,
            true,
            true,
        ),
        // 3. Wood Crate Cover Peek / Wallbang Target (behind Courtyard Cover Crate X=-160..-80, Y=220..300)
        BotEntity::new(
            3,
            "Charlie-3 (Crate Cover)",
            Vec3::new(-45.0, 240.0, 24.0),
            Vec3::new(-45.0, 285.0, 24.0),
            70.0,
            false,
            false,
        ),
        // 4. East Tactical Deck Sniper Balcony (deck Z=96 -> feet at 96 -> center at 120)
        BotEntity::new(
            4,
            "Delta-4 (East Balcony)",
            Vec3::new(670.0, -120.0, 120.0),
            Vec3::new(670.0, 120.0, 120.0),
            135.0,
            true,
            true,
        ),
        // 5. North Strafe Platform Target (Platform 2: X=0..180, Y=560..760, Z=64 -> center Z=88)
        BotEntity::new(
            5,
            "Echo-5 (North Platform)",
            Vec3::new(45.0, 620.0, 88.0),
            Vec3::new(140.0, 700.0, 88.0),
            110.0,
            false,
            false,
        ),
        // 6. South Wall-Jump Alley Target (between Y=-748 and Y=-612 -> center Y=-680)
        BotEntity::new(
            6,
            "Foxtrot-6 (South Alley)",
            Vec3::new(-80.0, -680.0, 24.0),
            Vec3::new(180.0, -680.0, 24.0),
            145.0,
            true,
            false,
        ),
    ]
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ProjectileKind {
    HeGrenade,
    SmokeGrenade,
    Hk69Grenade,
    ThrownKnife,
}

/// Active physical projectile (HE grenade, Smoke grenade, HK69 40mm, or Thrown Combat Knife).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Projectile {
    pub id: u32,
    pub kind: ProjectileKind,
    pub owner_id: u32,
    pub pos: Vec3,
    pub vel: Vec3,
    pub fuse_ticks: u16,
    pub age_ticks: u16,
    pub bounces: u8,
    pub active: bool,
}

/// Active tactical smoke cloud deployed by a Smoke Grenade (persists 18s).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmokeCloud {
    pub id: u32,
    pub pos: Vec3,
    pub radius: f32,
    pub max_radius: f32,
    pub age_ticks: u16,
    pub max_ticks: u16,
}

impl SmokeCloud {
    pub fn spawn(id: u32, pos: Vec3) -> Self {
        Self {
            id,
            pos,
            radius: 18.0,
            max_radius: 175.0,
            age_ticks: 0,
            max_ticks: SMOKE_DURATION_TICKS,
        }
    }

    /// Advances age & expansion; returns `true` while cloud remains active.
    pub fn step_tick(&mut self) -> bool {
        self.age_ticks = self.age_ticks.saturating_add(1);
        let t = (self.age_ticks as f32 / SMOKE_EXPAND_TICKS as f32).clamp(0.0, 1.0);
        // Smooth ease-out bloom
        let ease = 1.0 - (1.0 - t) * (1.0 - t);
        self.radius = 18.0 + (self.max_radius - 18.0) * ease;
        self.age_ticks < self.max_ticks
    }
}

/// Short-lived visual bullet tracer segment from muzzle to impact/exit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TracerSegment {
    pub id: u32,
    pub start: Vec3,
    pub end: Vec3,
    pub age_ticks: u16,
    pub max_ticks: u16,
    pub silenced: bool,
    pub hit_target: bool,
}

/// Persistent world surface impact decal (bullet hole or blood spatter).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImpactDecal {
    pub id: u32,
    pub pos: Vec3,
    pub normal: Vec3,
    pub material_id: String,
    pub age_ticks: u16,
    pub max_ticks: u16,
    pub is_blood: bool,
}

/// Structured kill-feed event emitted when a bot or player is eliminated.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KillFeedEntry {
    pub tick: u32,
    pub attacker: String,
    pub victim: String,
    pub weapon: String,
    pub headshot: bool,
    pub wallbang: bool,
}

/// Computes radial LOS explosive splash damage for HE and HK69 detonations.
#[allow(clippy::too_many_arguments)]
pub fn detonate_explosive(
    pos: Vec3,
    radius: f32,
    max_damage: f32,
    weapon_label: &str,
    tick: u32,
    world: &CollisionWorld,
    player: &mut PlayerState,
    infinite_stamina: bool,
    bots: &mut [BotEntity],
    events: &mut Vec<SimEvent>,
    kill_feed: &mut Vec<KillFeedEntry>,
) -> (bool /* any_bot_hit */, u32 /* bots_killed */) {
    events.push(SimEvent::Explosion { pos });

    let blast_origin = Vec3::new(pos.x, pos.y, pos.z + 6.0);
    let mut any_bot_hit = false;
    let mut bots_killed = 0u32;

    for bot in bots.iter_mut() {
        if !bot.alive {
            continue;
        }
        let target_center = Vec3::new(bot.pos.x, bot.pos.y, bot.pos.z + 6.0);
        let dist = target_center.sub(blast_origin).length();
        if dist > radius {
            continue;
        }
        let los = world.ray_trace(blast_origin, target_center);
        if los.fraction < 0.96 {
            continue;
        }
        let falloff = (1.0 - dist / radius).clamp(0.0, 1.0);
        let dmg = max_damage * falloff;
        if dmg > 1.0 {
            let bleed = if dmg >= 35.0 { 2 } else { 1 };
            let killed = bot.apply_direct_damage(dmg, bleed, false, Some(HitZone::Torso));
            any_bot_hit = true;
            events.push(SimEvent::HitMarker {
                headshot: false,
                kill: killed,
            });
            if killed {
                bots_killed += 1;
                kill_feed.push(KillFeedEntry {
                    tick,
                    attacker: "Player".to_string(),
                    victim: bot.name.clone(),
                    weapon: weapon_label.to_string(),
                    headshot: false,
                    wallbang: false,
                });
            }
        }
    }

    // Apply radial self-blast knockback & damage (unless in jump mode infinite stamina)
    let player_center = Vec3::new(player.pos.x, player.pos.y, player.pos.z + 6.0);
    let p_delta = player_center.sub(blast_origin);
    let p_dist = p_delta.length();
    if p_dist <= radius {
        let los = world.ray_trace(blast_origin, player_center);
        if los.fraction >= 0.96 {
            let falloff = (1.0 - p_dist / radius).clamp(0.0, 1.0);
            let knock_dir = if p_dist > 1.0 {
                p_delta.mul(1.0 / p_dist)
            } else {
                Vec3::UP
            };
            player.vel = player.vel.add(knock_dir.mul(220.0 * falloff));
            if !infinite_stamina {
                let self_dmg = max_damage * 0.65 * falloff;
                player.health = (player.health - self_dmg).max(0.0);
                if self_dmg >= 25.0 {
                    player.bleed_stacks = player.bleed_stacks.saturating_add(1).min(5);
                }
            }
        }
    }

    (any_bot_hit, bots_killed)
}
