use serde::{Deserialize, Serialize};
use sim_core::{Aabb, PhysicsConfig, PlayerState, Vec3};
use std::collections::HashMap;

/// Rolling antilag history capacity: 32 ticks = 256 ms at locked 125Hz simulation.
pub const ANTILAG_HISTORY_TICKS: usize = 32;

/// Fair maximum server-side rewind cap: 25 ticks = 200 ms at locked 125Hz simulation.
pub const MAX_ANTILAG_REWIND_TICKS: u32 = 25;

/// Recorded authoritative player hitbox pose at a specific 125Hz simulation tick.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HistoricalPose {
    pub tick: u32,
    pub player_id: u32,
    pub pos: Vec3,
    pub hull_mins: Vec3,
    pub hull_maxs: Vec3,
    pub view_height: f32,
    pub is_crouched: bool,
    pub yaw: f32,
}

/// Output of a hitscan ray test against a rewound `HistoricalPose`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct HitboxRayHit {
    pub distance: f32,
    pub point: Vec3,
    pub headshot: bool,
}

impl HistoricalPose {
    /// Captures a player's exact hull & crouch state at `tick`.
    pub fn from_state(tick: u32, player_id: u32, state: &PlayerState, cfg: &PhysicsConfig) -> Self {
        Self {
            tick,
            player_id,
            pos: state.pos,
            hull_mins: cfg.hull_mins,
            hull_maxs: state.current_hull_maxs(cfg),
            view_height: state.view_height,
            is_crouched: state.is_crouched,
            yaw: state.yaw,
        }
    }

    /// World-space full player bounding box (`pos + hull_mins .. pos + hull_maxs`).
    #[inline]
    pub fn world_aabb(&self) -> Aabb {
        Aabb::new(self.pos.add(self.hull_mins), self.pos.add(self.hull_maxs))
    }

    /// Locational head hitbox (top 12 QU of current standing/crouched hull, 15x15 QU width).
    #[inline]
    pub fn head_aabb(&self) -> Aabb {
        let top_z = self.hull_maxs.z;
        let head_min = Vec3::new(-7.5, -7.5, (top_z - 12.0).max(self.hull_mins.z));
        let head_max = Vec3::new(7.5, 7.5, top_z);
        Aabb::new(self.pos.add(head_min), self.pos.add(head_max))
    }

    /// Locational torso/limbs hitbox (lower body below the head volume).
    #[inline]
    pub fn body_aabb(&self) -> Aabb {
        let split_z = (self.hull_maxs.z - 12.0).max(self.hull_mins.z + 1.0);
        let body_max = Vec3::new(self.hull_maxs.x, self.hull_maxs.y, split_z);
        Aabb::new(self.pos.add(self.hull_mins), self.pos.add(body_max))
    }

    /// Tests a normalized ray `(origin, dir)` up to `max_dist` against this historical pose.
    /// Checks the tighter head hitbox first so clean headshots always register accurately.
    pub fn ray_hit(&self, origin: Vec3, dir: Vec3, max_dist: f32) -> Option<HitboxRayHit> {
        let head_t = ray_intersect_aabb(origin, dir, self.head_aabb(), max_dist);
        let body_t = ray_intersect_aabb(origin, dir, self.body_aabb(), max_dist);

        match (head_t, body_t) {
            (Some(ht), Some(bt)) => {
                if ht <= bt + 1.0 {
                    Some(HitboxRayHit {
                        distance: ht,
                        point: origin.add(dir.mul(ht)),
                        headshot: true,
                    })
                } else {
                    Some(HitboxRayHit {
                        distance: bt,
                        point: origin.add(dir.mul(bt)),
                        headshot: false,
                    })
                }
            }
            (Some(ht), None) => Some(HitboxRayHit {
                distance: ht,
                point: origin.add(dir.mul(ht)),
                headshot: true,
            }),
            (None, Some(bt)) => Some(HitboxRayHit {
                distance: bt,
                point: origin.add(dir.mul(bt)),
                headshot: false,
            }),
            (None, None) => None,
        }
    }
}

/// Exact slab ray-vs-AABB intersection returning nearest hit distance `t` in `[0, max_dist]`.
pub fn ray_intersect_aabb(origin: Vec3, dir: Vec3, aabb: Aabb, max_dist: f32) -> Option<f32> {
    let mut t_min = 0.0_f32;
    let mut t_max = max_dist;

    for axis in 0..3 {
        let o = origin.component(axis);
        let d = dir.component(axis);
        let min_b = aabb.min.component(axis);
        let max_b = aabb.max.component(axis);

        if d.abs() < 1e-6 {
            if o < min_b || o > max_b {
                return None;
            }
        } else {
            let inv_d = 1.0 / d;
            let mut t1 = (min_b - o) * inv_d;
            let mut t2 = (max_b - o) * inv_d;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            t_min = t_min.max(t1);
            t_max = t_max.min(t2);
            if t_min > t_max {
                return None;
            }
        }
    }

    if t_min >= 0.0 && t_min <= max_dist {
        Some(t_min)
    } else {
        None
    }
}

/// Per-player fixed 32-tick rolling ring buffer (`256 ms` at 125Hz).
#[derive(Clone, Debug)]
struct PlayerRing {
    slots: [Option<HistoricalPose>; ANTILAG_HISTORY_TICKS],
}

impl Default for PlayerRing {
    fn default() -> Self {
        Self {
            slots: [None; ANTILAG_HISTORY_TICKS],
        }
    }
}

impl PlayerRing {
    fn push(&mut self, pose: HistoricalPose) {
        let idx = (pose.tick as usize) % ANTILAG_HISTORY_TICKS;
        self.slots[idx] = Some(pose);
    }

    fn get_exact(&self, tick: u32) -> Option<HistoricalPose> {
        let idx = (tick as usize) % ANTILAG_HISTORY_TICKS;
        self.slots[idx].filter(|p| p.tick == tick)
    }

    fn get_nearest_in_window(&self, target_tick: u32, min_tick: u32, max_tick: u32) -> Option<HistoricalPose> {
        if let Some(exact) = self.get_exact(target_tick) {
            return Some(exact);
        }

        let mut best: Option<(u32, HistoricalPose)> = None;
        for pose in self.slots.iter().flatten() {
            if pose.tick < min_tick || pose.tick > max_tick {
                continue;
            }
            let dist = pose.tick.abs_diff(target_tick);
            match best {
                Some((best_dist, _)) if dist >= best_dist => {}
                _ => best = Some((dist, *pose)),
            }
        }
        best.map(|(_, pose)| pose)
    }
}

/// Deterministic server-side antilag hitbox rewind buffer (32-tick ring buffer, 200ms default cap).
#[derive(Clone, Debug)]
pub struct AntilagHistory {
    players: HashMap<u32, PlayerRing>,
    latest_tick: u32,
    max_rewind_ticks: u32,
}

impl Default for AntilagHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl AntilagHistory {
    /// Creates an antilag history buffer storing 32 ticks (256ms) with a 25-tick (200ms) fair rewind cap.
    pub fn new() -> Self {
        Self::with_max_rewind_ticks(MAX_ANTILAG_REWIND_TICKS)
    }

    /// Creates an antilag history buffer with a custom fair rewind cap (clamped to ring capacity).
    pub fn with_max_rewind_ticks(max_rewind_ticks: u32) -> Self {
        let capped = max_rewind_ticks.min((ANTILAG_HISTORY_TICKS - 1) as u32);
        Self {
            players: HashMap::new(),
            latest_tick: 0,
            max_rewind_ticks: capped,
        }
    }

    #[inline]
    pub fn latest_tick(&self) -> u32 {
        self.latest_tick
    }

    #[inline]
    pub fn max_rewind_ticks(&self) -> u32 {
        self.max_rewind_ticks
    }

    /// Records a player's authoritative position and crouch hull for `tick`.
    pub fn record_pose(
        &mut self,
        tick: u32,
        player_id: u32,
        state: &PlayerState,
        cfg: &PhysicsConfig,
    ) {
        let pose = HistoricalPose::from_state(tick, player_id, state, cfg);
        self.record_raw_pose(pose);
    }

    /// Records an explicit `HistoricalPose` into the ring buffer.
    pub fn record_raw_pose(&mut self, pose: HistoricalPose) {
        if pose.tick > self.latest_tick {
            self.latest_tick = pose.tick;
        }
        self.players
            .entry(pose.player_id)
            .or_default()
            .push(pose);
    }

    /// Removes a disconnected player from the rewind history.
    pub fn remove_player(&mut self, player_id: u32) {
        self.players.remove(&player_id);
    }

    /// Samples a player's authoritative historical pose at `target_tick`, clamped strictly to the
    /// fair rewind window `[latest_tick - max_rewind_ticks, latest_tick]`.
    pub fn sample_pose_at_tick(&self, player_id: u32, target_tick: u32) -> Option<HistoricalPose> {
        let ring = self.players.get(&player_id)?;
        let min_allowed_tick = self.latest_tick.saturating_sub(self.max_rewind_ticks);
        let clamped_tick = target_tick.clamp(min_allowed_tick, self.latest_tick);
        ring.get_nearest_in_window(clamped_tick, min_allowed_tick, self.latest_tick)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewinds_exact_position_and_crouch_hull_within_window() {
        let cfg = PhysicsConfig::urt_authentic();
        let mut history = AntilagHistory::new();
        let mut state = PlayerState::spawn(Vec3::new(0.0, 0.0, 24.0), 0.0, &cfg);

        for tick in 1..=30u32 {
            state.pos.x = (tick as f32) * 4.0;
            state.is_crouched = tick >= 15 && tick <= 20;
            history.record_pose(tick, 2, &state, &cfg);
        }

        // Tick 12: standing, X = 48.0 (18 ticks = 144ms rewind, within 200ms fair cap)
        let pose_12 = history
            .sample_pose_at_tick(2, 12)
            .expect("pose at tick 12 must exist");
        assert_eq!(pose_12.tick, 12);
        assert_eq!(pose_12.pos.x, 48.0);
        assert!(!pose_12.is_crouched);
        assert_eq!(pose_12.hull_maxs, cfg.stand_hull_maxs);

        // Tick 18: crouched, X = 72.0
        let pose_18 = history
            .sample_pose_at_tick(2, 18)
            .expect("pose at tick 18 must exist");
        assert_eq!(pose_18.tick, 18);
        assert_eq!(pose_18.pos.x, 72.0);
        assert!(pose_18.is_crouched);
        assert_eq!(pose_18.hull_maxs, cfg.crouch_hull_maxs);
    }

    #[test]
    fn enforces_200ms_fair_rewind_cap_and_32_tick_ring_wraparound() {
        let cfg = PhysicsConfig::urt_authentic();
        let mut history = AntilagHistory::new();
        let mut state = PlayerState::spawn(Vec3::ZERO, 0.0, &cfg);

        // Advance 64 ticks (wraps 32-tick ring buffer twice)
        for tick in 1..=64u32 {
            state.pos.x = (tick as f32) * 10.0;
            history.record_pose(tick, 9, &state, &cfg);
        }

        // Requesting tick 10 (54 ticks / 432ms ago) must clamp to latest_tick - 25 = tick 39 (200ms)
        let clamped = history
            .sample_pose_at_tick(9, 10)
            .expect("clamped pose at max rewind boundary must exist");
        assert_eq!(clamped.tick, 64 - MAX_ANTILAG_REWIND_TICKS);
        assert_eq!(clamped.pos.x, 390.0);

        // Requesting future tick 999 clamps to latest_tick (64)
        let future = history
            .sample_pose_at_tick(9, 999)
            .expect("future tick must clamp to latest");
        assert_eq!(future.tick, 64);
        assert_eq!(future.pos.x, 640.0);
    }

    #[test]
    fn server_side_hitbox_rewind_distinguishes_headshot_bodyshot_and_miss() {
        let cfg = PhysicsConfig::urt_authentic();
        let mut history = AntilagHistory::new();
        let mut target = PlayerState::spawn(Vec3::new(0.0, 200.0, 24.0), 0.0, &cfg);

        // Target strafes +X at 8 QU/tick from tick 1..=25 (X = 8 -> 200)
        for tick in 1..=25u32 {
            target.pos.x = (tick as f32) * 8.0;
            history.record_pose(tick, 7, &target, &cfg);
        }

        // Shooter aims at where target stood at tick 10: X = 80.0, Y = 200.0,
        // Z_head = 24 + 39 = 63.0 (authentic UrT 4.3.4 standing hull maxs.z = 45.0, head = [33, 45])
        let shooter_origin = Vec3::new(80.0, 0.0, 63.0);
        let aim_dir = Vec3::new(0.0, 1.0, 0.0);

        // Without rewind (tick 25, target is now at X = 200): ray misses completely!
        let current_pose = history.sample_pose_at_tick(7, 25).unwrap();
        assert!(
            current_pose.ray_hit(shooter_origin, aim_dir, 1000.0).is_none(),
            "ray at tick 25 should miss moved target"
        );

        // With antilag rewind to tick 10: exact headshot hit!
        let rewound_pose = history.sample_pose_at_tick(7, 10).unwrap();
        let head_hit = rewound_pose
            .ray_hit(shooter_origin, aim_dir, 1000.0)
            .expect("rewound ray at tick 10 must hit target head");
        assert!(head_hit.headshot);
        assert!((head_hit.distance - 192.5).abs() < 0.05);

        // Lower ray aimed at torso (Z = 24.0) registers body shot (headshot == false)
        let body_hit = rewound_pose
            .ray_hit(Vec3::new(80.0, 0.0, 24.0), aim_dir, 1000.0)
            .expect("rewound torso ray must hit body");
        assert!(!body_hit.headshot);
        assert!((body_hit.distance - 185.0).abs() < 0.05);
    }
}
