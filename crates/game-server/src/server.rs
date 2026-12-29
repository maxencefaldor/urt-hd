use net_protocol::{
    AntilagHistory, ClientInputPacket, ClientMessage, GameModeKind, PlayerSnapshot, ServerMessage,
    ServerSnapshotPacket, Team, PROTOCOL_VERSION,
};
use sim_core::{
    build_calibration_arena, pmove_step, ArenaDefinition, CollisionWorld, PhysicsConfig,
    PlayerInput, PlayerState, Vec3, TICK_DT, TICK_RATE,
};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::Path;

/// Maximum buffered future input ticks retained per player (256ms at 125Hz).
const MAX_QUEUED_INPUTS: usize = 32;

/// Maximum hitscan trace distance in Quake Units (~256 meters).
const MAX_FIRE_RANGE: f32 = 8192.0;

/// Broadcast snapshots at 62.5Hz (every 2nd 125Hz simulation tick).
pub const SNAPSHOT_INTERVAL_TICKS: u32 = 2;

/// Outgoing message routing produced by authoritative server logic.
#[derive(Clone, Debug, PartialEq)]
pub enum ServerEvent {
    Direct {
        player_id: u32,
        message: ServerMessage,
    },
    Broadcast(ServerMessage),
}

#[derive(Clone, Debug)]
struct ConnectedPlayer {
    name: String,
    team: Team,
    state: PlayerState,
    input_queue: VecDeque<PlayerInput>,
    last_processed_input_tick: u32,
    last_yaw: f32,
    last_pitch: f32,
    kills: u32,
    deaths: u32,
}

/// Authoritative 125Hz Urban Terror HD game simulation & combat referee.
/// Shares `sim_core::pmove_step` and `CollisionWorld` bit-for-bit with browser WASM clients.
pub struct AuthoritativeServer {
    arena_name: String,
    spawn_pos: Vec3,
    spawn_yaw: f32,
    world: CollisionWorld,
    cfg: PhysicsConfig,
    tick: u32,
    mode: GameModeKind,
    red_score: u32,
    blue_score: u32,
    round_timer_secs: f32,
    bomb_planted: bool,
    antilag: AntilagHistory,
    players: HashMap<u32, ConnectedPlayer>,
}

impl AuthoritativeServer {
    /// Creates a server from an explicit `ArenaDefinition`, physics config, and initial mode.
    pub fn new(arena: ArenaDefinition, cfg: PhysicsConfig, mode: GameModeKind) -> Self {
        let world = CollisionWorld::new(arena.brushes);
        let round_timer_secs = default_round_duration(mode);
        Self {
            arena_name: arena.name,
            spawn_pos: arena.spawn_pos,
            spawn_yaw: arena.spawn_yaw,
            world,
            cfg,
            tick: 0,
            mode,
            red_score: 0,
            blue_score: 0,
            round_timer_secs,
            bomb_planted: false,
            antilag: AntilagHistory::new(),
            players: HashMap::new(),
        }
    }

    /// Creates a server loaded with the built-in UrT Calibration Arena.
    pub fn with_default_arena(cfg: PhysicsConfig) -> Self {
        Self::new(build_calibration_arena(), cfg, GameModeKind::TeamDeathmatch)
    }

    /// Loads a compiled TrenchBroom `ArenaDefinition` JSON file into a new server instance.
    pub fn from_arena_json_file(path: &Path, cfg: PhysicsConfig) -> Result<Self, String> {
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("failed to read map JSON '{}': {e}", path.display()))?;
        let arena: ArenaDefinition = serde_json::from_str(&raw)
            .map_err(|e| format!("failed to parse ArenaDefinition '{}': {e}", path.display()))?;
        Ok(Self::new(arena, cfg, GameModeKind::BombDefuse))
    }

    #[inline]
    pub fn tick(&self) -> u32 {
        self.tick
    }

    #[inline]
    pub fn mode(&self) -> GameModeKind {
        self.mode
    }

    #[inline]
    pub fn arena_name(&self) -> &str {
        &self.arena_name
    }

    #[inline]
    pub fn brush_count(&self) -> usize {
        self.world.brushes().len()
    }

    #[inline]
    pub fn config(&self) -> &PhysicsConfig {
        &self.cfg
    }

    #[inline]
    pub fn player_count(&self) -> usize {
        self.players.len()
    }

    #[inline]
    pub fn round_state_message(&self) -> ServerMessage {
        ServerMessage::RoundState {
            mode: self.mode,
            red_score: self.red_score,
            blue_score: self.blue_score,
            round_timer_secs: self.round_timer_secs,
            bomb_planted: self.bomb_planted,
        }
    }

    /// Picks a clear spawn point near `arena.spawn_pos` with slight lateral spread per player ID.
    fn pick_spawn_position(&self, player_id: u32) -> (Vec3, f32) {
        let offsets = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 48.0, 0.0),
            Vec3::new(0.0, -48.0, 0.0),
            Vec3::new(-48.0, 0.0, 0.0),
            Vec3::new(48.0, 0.0, 0.0),
            Vec3::new(-48.0, 48.0, 0.0),
            Vec3::new(-48.0, -48.0, 0.0),
            Vec3::new(48.0, 48.0, 0.0),
        ];

        let start_idx = (player_id as usize) % offsets.len();
        for step in 0..offsets.len() {
            let candidate = self.spawn_pos.add(offsets[(start_idx + step) % offsets.len()]);
            let tr = self.world.box_trace(
                candidate,
                candidate,
                self.cfg.hull_mins,
                self.cfg.stand_hull_maxs,
            );
            if !tr.start_solid && !tr.all_solid {
                return (candidate, self.spawn_yaw);
            }
        }
        (self.spawn_pos, self.spawn_yaw)
    }

    /// Registers a newly connected client with auto-balanced default team prior to `Join`.
    pub fn register_connection(&mut self, player_id: u32) {
        if self.players.contains_key(&player_id) {
            return;
        }
        let default_team = if player_id % 2 == 1 {
            Team::Blue
        } else {
            Team::Red
        };
        self.spawn_or_insert_player(player_id, format!("Player-{player_id}"), default_team);
    }

    /// Adds or updates a player with explicit name and team.
    pub fn spawn_or_insert_player(&mut self, player_id: u32, name: String, team: Team) {
        let (spawn_pos, spawn_yaw) = self.pick_spawn_position(player_id);
        let state = PlayerState::spawn(spawn_pos, spawn_yaw, &self.cfg);
        self.antilag
            .record_pose(self.tick, player_id, &state, &self.cfg);

        self.players.insert(
            player_id,
            ConnectedPlayer {
                name,
                team,
                state,
                input_queue: VecDeque::new(),
                last_processed_input_tick: 0,
                last_yaw: spawn_yaw,
                last_pitch: 0.0,
                kills: 0,
                deaths: 0,
            },
        );
    }

    /// Removes a disconnected player from simulation and antilag rewind history.
    pub fn remove_player(&mut self, player_id: u32) {
        self.players.remove(&player_id);
        self.antilag.remove_player(player_id);
    }

    /// Processes a decoded `ClientMessage` and returns any immediate outgoing server events.
    pub fn handle_client_message(
        &mut self,
        player_id: u32,
        msg: ClientMessage,
    ) -> Vec<ServerEvent> {
        let mut events = Vec::new();
        match msg {
            ClientMessage::Join { name, team } => {
                let sanitized = name.trim();
                let display_name = if sanitized.is_empty() {
                    format!("Player-{player_id}")
                } else {
                    sanitized.chars().take(32).collect()
                };
                self.spawn_or_insert_player(player_id, display_name, team);

                events.push(ServerEvent::Direct {
                    player_id,
                    message: ServerMessage::Welcome {
                        player_id,
                        tick_rate: TICK_RATE,
                        mode: self.mode,
                        arena_name: self.arena_name.clone(),
                    },
                });
                events.push(ServerEvent::Direct {
                    player_id,
                    message: self.round_state_message(),
                });
            }
            ClientMessage::Input(packet) => {
                self.enqueue_inputs(player_id, packet);
            }
            ClientMessage::Fire {
                tick,
                weapon_id,
                origin,
                dir,
            } => {
                self.resolve_fire(player_id, tick, &weapon_id, origin, dir, &mut events);
            }
            ClientMessage::SwitchMode(new_mode) => {
                self.switch_mode(new_mode);
                events.push(ServerEvent::Broadcast(self.round_state_message()));
            }
            ClientMessage::Ping { client_time_ms } => {
                events.push(ServerEvent::Direct {
                    player_id,
                    message: ServerMessage::Pong {
                        client_time_ms,
                        server_tick: self.tick,
                    },
                });
            }
        }
        events
    }

    fn enqueue_inputs(&mut self, player_id: u32, packet: ClientInputPacket) {
        if packet.protocol_version != PROTOCOL_VERSION {
            return;
        }
        let Some(player) = self.players.get_mut(&player_id) else {
            return;
        };

        for input in packet.inputs {
            if input.tick <= player.last_processed_input_tick {
                continue;
            }
            if player.input_queue.iter().any(|q| q.tick == input.tick) {
                continue;
            }
            if player.input_queue.len() >= MAX_QUEUED_INPUTS {
                player.input_queue.pop_front();
            }
            player.input_queue.push_back(input);
        }

        // Maintain ascending input tick order in case redundant packets arrived interleaved.
        player.input_queue.make_contiguous().sort_by_key(|i| i.tick);
    }

    fn switch_mode(&mut self, new_mode: GameModeKind) {
        self.mode = new_mode;
        self.cfg = match new_mode {
            GameModeKind::JumpMode => PhysicsConfig::urt_jump_mode(),
            _ => PhysicsConfig::urt_authentic(),
        };
        self.red_score = 0;
        self.blue_score = 0;
        self.round_timer_secs = default_round_duration(new_mode);
        self.bomb_planted = false;

        let ids: Vec<u32> = self.players.keys().copied().collect();
        for id in ids {
            let (pos, yaw) = self.pick_spawn_position(id);
            if let Some(p) = self.players.get_mut(&id) {
                p.state = PlayerState::spawn(pos, yaw, &self.cfg);
                p.kills = 0;
                p.deaths = 0;
                self.antilag.record_pose(self.tick, id, &p.state, &self.cfg);
            }
        }
    }

    /// Authoritative antilag-rewound hitscan fire verification against world geometry + historical hitboxes.
    fn resolve_fire(
        &mut self,
        attacker_id: u32,
        fire_tick: u32,
        weapon_id: &str,
        origin: Vec3,
        dir: Vec3,
        events: &mut Vec<ServerEvent>,
    ) {
        let dir_norm = dir.normalize_or_zero();
        if dir_norm.length_sq() < 1e-6 {
            return;
        }

        let (attacker_team, attacker_name) = match self.players.get(&attacker_id) {
            Some(p) if p.team != Team::Spectator => (p.team, p.name.clone()),
            _ => return,
        };

        // 1. Trace against world BVH geometry to find wall obstruction distance.
        let end = origin.add(dir_norm.mul(MAX_FIRE_RANGE));
        let world_trace = self.world.box_trace(origin, end, Vec3::ZERO, Vec3::ZERO);
        let wall_dist = world_trace.fraction * MAX_FIRE_RANGE;

        // 2. Test ray against every eligible enemy player's rewound AntilagHistory pose.
        let mut best_hit: Option<(u32, f32, bool)> = None;
        for (&victim_id, victim) in &self.players {
            if victim_id == attacker_id || victim.team == Team::Spectator {
                continue;
            }
            if !can_damage(self.mode, attacker_team, victim.team) {
                continue;
            }
            let Some(pose) = self.antilag.sample_pose_at_tick(victim_id, fire_tick) else {
                continue;
            };
            if let Some(hit) = pose.ray_hit(origin, dir_norm, wall_dist) {
                if hit.distance < wall_dist {
                    match best_hit {
                        Some((_, best_dist, _)) if hit.distance >= best_dist => {}
                        _ => best_hit = Some((victim_id, hit.distance, hit.headshot)),
                    }
                }
            }
        }

        let Some((victim_id, _dist, headshot)) = best_hit else {
            return;
        };

        let damage = if self.mode == GameModeKind::JumpMode {
            0.0
        } else {
            weapon_damage(weapon_id, headshot)
        };

        events.push(ServerEvent::Broadcast(ServerMessage::HitConfirmed {
            attacker_id,
            victim_id,
            headshot,
            damage,
        }));

        if damage <= 0.0 {
            return;
        }

        let mut killed_victim_name: Option<String> = None;
        if let Some(victim) = self.players.get_mut(&victim_id) {
            victim.state.health = (victim.state.health - damage).max(0.0);
            if victim.state.health <= 0.0 {
                victim.deaths += 1;
                killed_victim_name = Some(victim.name.clone());
            }
        }

        if let Some(victim_name) = killed_victim_name {
            if let Some(attacker) = self.players.get_mut(&attacker_id) {
                attacker.kills += 1;
            }
            match attacker_team {
                Team::Red => self.red_score += 1,
                Team::Blue => self.blue_score += 1,
                Team::Spectator => {}
            }

            // Respawn defeated player immediately with fresh health & stamina.
            let (respawn_pos, respawn_yaw) = self.pick_spawn_position(victim_id);
            if let Some(victim) = self.players.get_mut(&victim_id) {
                victim.state = PlayerState::spawn(respawn_pos, respawn_yaw, &self.cfg);
                victim.input_queue.clear();
                self.antilag
                    .record_pose(self.tick, victim_id, &victim.state, &self.cfg);
            }

            events.push(ServerEvent::Broadcast(ServerMessage::KillFeed {
                killer: attacker_name,
                victim: victim_name,
                weapon: weapon_id.to_string(),
                headshot,
            }));
            events.push(ServerEvent::Broadcast(self.round_state_message()));
        }
    }

    /// Advances the entire authoritative simulation by exactly one 125Hz tick (`8 ms`).
    /// Broadcasts `ServerSnapshotPacket` at 62.5Hz (every 2nd tick) with per-client acked ticks.
    pub fn step_tick(&mut self) -> Vec<ServerEvent> {
        self.tick = self.tick.wrapping_add(1);
        let mut events = Vec::new();

        // Advance round timer for timed modes
        if self.mode != GameModeKind::JumpMode && self.round_timer_secs > 0.0 {
            self.round_timer_secs = (self.round_timer_secs - TICK_DT).max(0.0);
            if self.round_timer_secs <= 0.0 {
                self.round_timer_secs = default_round_duration(self.mode);
                self.bomb_planted = false;
                events.push(ServerEvent::Broadcast(self.round_state_message()));
            }
        }

        // Deterministic sorted player iteration order
        let mut player_ids: Vec<u32> = self.players.keys().copied().collect();
        player_ids.sort_unstable();

        let mut snapshots = Vec::with_capacity(player_ids.len());
        for &player_id in &player_ids {
            if let Some(player) = self.players.get_mut(&player_id) {
                if player.team != Team::Spectator {
                    let input = match player.input_queue.pop_front() {
                        Some(queued) => {
                            player.last_processed_input_tick = queued.tick;
                            player.last_yaw = queued.yaw;
                            player.last_pitch = queued.pitch;
                            queued
                        }
                        None => PlayerInput {
                            tick: self.tick,
                            forward: 0.0,
                            right: 0.0,
                            yaw: player.last_yaw,
                            pitch: player.last_pitch,
                            buttons: 0,
                        },
                    };
                    pmove_step(&mut player.state, &input, &self.world, &self.cfg);
                    self.antilag
                        .record_pose(self.tick, player_id, &player.state, &self.cfg);
                }
                snapshots.push(PlayerSnapshot::from_state(player_id, &player.state));
            }
        }

        // Emit snapshots at 62.5Hz (every 2nd sim tick)
        if self.tick % SNAPSHOT_INTERVAL_TICKS == 0 && !player_ids.is_empty() {
            for &recipient_id in &player_ids {
                let last_acked = self
                    .players
                    .get(&recipient_id)
                    .map(|p| p.last_processed_input_tick)
                    .unwrap_or(0);
                events.push(ServerEvent::Direct {
                    player_id: recipient_id,
                    message: ServerMessage::Snapshot(ServerSnapshotPacket {
                        server_tick: self.tick,
                        last_processed_input_tick: last_acked,
                        players: snapshots.clone(),
                    }),
                });
            }
        }

        events
    }

    /// Runs a deterministic single-tick step with an explicit input map (used by `--soak` CI benchmark).
    pub fn step_soak_tick(&mut self, inputs: &HashMap<u32, PlayerInput>) -> ServerSnapshotPacket {
        self.tick = self.tick.wrapping_add(1);
        let mut player_ids: Vec<u32> = self.players.keys().copied().collect();
        player_ids.sort_unstable();
        let mut snapshots = Vec::with_capacity(player_ids.len());

        for player_id in player_ids {
            if let Some(player) = self.players.get_mut(&player_id) {
                let input = inputs.get(&player_id).copied().unwrap_or(PlayerInput {
                    tick: self.tick,
                    ..Default::default()
                });
                pmove_step(&mut player.state, &input, &self.world, &self.cfg);
                player.last_processed_input_tick = input.tick;
                self.antilag
                    .record_pose(self.tick, player_id, &player.state, &self.cfg);
                snapshots.push(PlayerSnapshot::from_state(player_id, &player.state));
            }
        }

        ServerSnapshotPacket {
            server_tick: self.tick,
            last_processed_input_tick: self.tick,
            players: snapshots,
        }
    }

    #[cfg(test)]
    pub(crate) fn player_state(&self, player_id: u32) -> Option<&PlayerState> {
        self.players.get(&player_id).map(|p| &p.state)
    }

    #[cfg(test)]
    pub(crate) fn set_player_pos_for_test(&mut self, player_id: u32, pos: Vec3) {
        if let Some(p) = self.players.get_mut(&player_id) {
            p.state.pos = pos;
            self.antilag
                .record_pose(self.tick, player_id, &p.state, &self.cfg);
        }
    }
}

fn default_round_duration(mode: GameModeKind) -> f32 {
    match mode {
        GameModeKind::BombDefuse | GameModeKind::TeamSurvivor => 180.0,
        GameModeKind::CaptureTheFlag | GameModeKind::TeamDeathmatch | GameModeKind::FreeForAll => {
            600.0
        }
        GameModeKind::JumpMode => 0.0,
    }
}

fn can_damage(mode: GameModeKind, attacker: Team, victim: Team) -> bool {
    match mode {
        GameModeKind::FreeForAll | GameModeKind::JumpMode => true,
        GameModeKind::BombDefuse
        | GameModeKind::CaptureTheFlag
        | GameModeKind::TeamSurvivor
        | GameModeKind::TeamDeathmatch => attacker != victim,
    }
}

/// Authentic Urban Terror weapon hitscan damage table.
pub fn weapon_damage(weapon_id: &str, headshot: bool) -> f32 {
    match (weapon_id.to_ascii_lowercase().as_str(), headshot) {
        ("sr8", _) => 100.0,
        ("psg1", true) => 100.0,
        ("psg1", false) => 90.0,
        ("ak103", true) => 100.0,
        ("ak103", false) => 40.0,
        ("lr300" | "g36", true) => 100.0,
        ("lr300" | "g36", false) => 35.0,
        ("m4a1", true) => 100.0,
        ("m4a1", false) => 33.0,
        ("mp5k", true) => 66.0,
        ("mp5k", false) => 28.0,
        ("ump45", true) => 75.0,
        ("ump45", false) => 33.0,
        ("spas12", true) => 100.0,
        ("spas12", false) => 60.0,
        ("deagle", true) => 100.0,
        ("deagle", false) => 50.0,
        ("beretta", true) => 60.0,
        ("beretta", false) => 25.0,
        ("knife", true) => 100.0,
        ("knife", false) => 55.0,
        (_, true) => 100.0,
        (_, false) => 34.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim_core::{ConvexBrush, surface_flags};

    fn flat_open_arena() -> ArenaDefinition {
        ArenaDefinition {
            name: "test_open_arena".to_string(),
            spawn_pos: Vec3::new(0.0, 0.0, 24.0),
            spawn_yaw: 0.0,
            brushes: vec![ConvexBrush::from_box(
                1,
                Vec3::new(-1024.0, -1024.0, -64.0),
                Vec3::new(1024.0, 1024.0, 0.0),
                "concrete/floor_grid",
                surface_flags::NONE,
                Some("Floor"),
            )],
        }
    }

    #[test]
    fn emits_snapshots_at_62_5hz_and_acks_client_input_ticks() {
        let mut server = AuthoritativeServer::new(
            flat_open_arena(),
            PhysicsConfig::urt_authentic(),
            GameModeKind::TeamDeathmatch,
        );
        let join_events = server.handle_client_message(
            1,
            ClientMessage::Join {
                name: "Alpha".to_string(),
                team: Team::Blue,
            },
        );
        assert!(matches!(
            join_events.first(),
            Some(ServerEvent::Direct {
                player_id: 1,
                message: ServerMessage::Welcome {
                    tick_rate: 125,
                    ..
                }
            })
        ));

        server.handle_client_message(
            1,
            ClientMessage::Input(ClientInputPacket {
                protocol_version: PROTOCOL_VERSION,
                client_id: 1,
                last_acked_snapshot_tick: 0,
                inputs: vec![
                    PlayerInput {
                        tick: 1,
                        forward: 1.0,
                        ..Default::default()
                    },
                    PlayerInput {
                        tick: 2,
                        forward: 1.0,
                        ..Default::default()
                    },
                ],
            }),
        );

        // Tick 1 (odd): no snapshot yet
        let t1 = server.step_tick();
        assert!(t1.is_empty(), "odd tick must not emit snapshot");

        // Tick 2 (even): emits 62.5Hz snapshot acknowledging input tick 2
        let t2 = server.step_tick();
        assert_eq!(t2.len(), 1);
        match &t2[0] {
            ServerEvent::Direct {
                player_id,
                message: ServerMessage::Snapshot(snap),
            } => {
                assert_eq!(*player_id, 1);
                assert_eq!(snap.server_tick, 2);
                assert_eq!(snap.last_processed_input_tick, 2);
                assert_eq!(snap.players.len(), 1);
                assert!(snap.players[0].pos.x > 0.0);
            }
            other => panic!("expected Snapshot event, got {other:?}"),
        }
    }

    #[test]
    fn antilag_fire_verification_hits_rewound_enemy_and_updates_killfeed() {
        let mut server = AuthoritativeServer::new(
            flat_open_arena(),
            PhysicsConfig::urt_authentic(),
            GameModeKind::TeamDeathmatch,
        );
        server.handle_client_message(
            1,
            ClientMessage::Join {
                name: "Sniper".to_string(),
                team: Team::Blue,
            },
        );
        server.handle_client_message(
            2,
            ClientMessage::Join {
                name: "Runner".to_string(),
                team: Team::Red,
            },
        );

        server.set_player_pos_for_test(1, Vec3::new(0.0, -240.0, 24.25));
        server.set_player_pos_for_test(2, Vec3::new(0.0, 0.0, 24.25));
        assert_eq!(server.player_count(), 2);

        // Runner sprints forward along +X for 65 ticks (feeding inputs live like a real client!)
        let mut victim_pos_at_tick_42 = Vec3::ZERO;
        for t in 1..=65u32 {
            server.handle_client_message(
                2,
                ClientMessage::Input(ClientInputPacket {
                    protocol_version: PROTOCOL_VERSION,
                    client_id: 2,
                    last_acked_snapshot_tick: 0,
                    inputs: vec![PlayerInput {
                        tick: t,
                        forward: 1.0,
                        buttons: sim_core::buttons::SPRINT,
                        ..Default::default()
                    }],
                }),
            );
            server.step_tick();
            if server.tick() == 42 {
                victim_pos_at_tick_42 = server.player_state(2).unwrap().pos;
            }
        }
        let victim_pos_now = server.player_state(2).unwrap().pos;
        assert!(
            (victim_pos_now.x - victim_pos_at_tick_42.x) > 32.0,
            "victim should have moved more than one hull width (30 QU) past tick 42 ({} -> {})",
            victim_pos_at_tick_42.x,
            victim_pos_now.x
        );

        // Firing at tick-42 head coordinates (authentic UrT 4.3.4 standing hull maxs.z = 45.0, head center +39.0)
        // using current tick 65 (no rewind) MUST miss!
        let fire_origin = Vec3::new(victim_pos_at_tick_42.x, -240.0, victim_pos_at_tick_42.z + 39.0);
        let unrewound_events = server.handle_client_message(
            1,
            ClientMessage::Fire {
                tick: 65,
                weapon_id: "sr8".to_string(),
                origin: fire_origin,
                dir: Vec3::new(0.0, 1.0, 0.0),
            },
        );
        assert!(
            unrewound_events.is_empty(),
            "firing at old coordinates with current tick 65 should miss moved victim"
        );

        // Sniper fires SR8 at victim's exact tick-42 head coordinates with antilag tick = 42 -> exact hit & kill!
        let fire_events = server.handle_client_message(
            1,
            ClientMessage::Fire {
                tick: 42,
                weapon_id: "sr8".to_string(),
                origin: fire_origin,
                dir: Vec3::new(0.0, 1.0, 0.0),
            },
        );

        assert!(fire_events.iter().any(|e| matches!(
            e,
            ServerEvent::Broadcast(ServerMessage::HitConfirmed {
                attacker_id: 1,
                victim_id: 2,
                headshot: true,
                damage,
            }) if (*damage - 100.0).abs() < 1e-3
        )));
        assert!(fire_events.iter().any(|e| matches!(
            e,
            ServerEvent::Broadcast(ServerMessage::KillFeed {
                killer,
                victim,
                weapon,
                headshot: true,
            }) if killer == "Sniper" && victim == "Runner" && weapon == "sr8"
        )));
        assert!(fire_events.iter().any(|e| matches!(
            e,
            ServerEvent::Broadcast(ServerMessage::RoundState {
                blue_score: 1,
                red_score: 0,
                ..
            })
        )));
    }

    #[test]
    fn world_geometry_occludes_hitscan_rays() {
        let mut arena = flat_open_arena();
        // Solid concrete wall between shooter (Y=-200) and victim (Y=+200)
        arena.brushes.push(ConvexBrush::from_box(
            2,
            Vec3::new(-128.0, -16.0, 0.0),
            Vec3::new(128.0, 16.0, 192.0),
            "concrete/urban_wall",
            surface_flags::NONE,
            Some("Cover Wall"),
        ));

        let mut server = AuthoritativeServer::new(
            arena,
            PhysicsConfig::urt_authentic(),
            GameModeKind::FreeForAll,
        );
        server.handle_client_message(
            1,
            ClientMessage::Join {
                name: "A".to_string(),
                team: Team::Blue,
            },
        );
        server.handle_client_message(
            2,
            ClientMessage::Join {
                name: "B".to_string(),
                team: Team::Red,
            },
        );
        server.set_player_pos_for_test(1, Vec3::new(0.0, -200.0, 24.0));
        server.set_player_pos_for_test(2, Vec3::new(0.0, 200.0, 24.0));
        server.step_tick();

        let events = server.handle_client_message(
            1,
            ClientMessage::Fire {
                tick: server.tick(),
                weapon_id: "sr8".to_string(),
                origin: Vec3::new(0.0, -200.0, 50.0),
                dir: Vec3::new(0.0, 1.0, 0.0),
            },
        );
        assert!(
            events.is_empty(),
            "solid wall must block hitscan ray, got {events:?}"
        );
    }

    #[test]
    fn switch_mode_and_ping_behave_accurately() {
        let mut server = AuthoritativeServer::with_default_arena(PhysicsConfig::urt_authentic());
        server.register_connection(1);
        server.step_tick();

        let ping_events =
            server.handle_client_message(1, ClientMessage::Ping { client_time_ms: 999_123 });
        assert_eq!(
            ping_events,
            vec![ServerEvent::Direct {
                player_id: 1,
                message: ServerMessage::Pong {
                    client_time_ms: 999_123,
                    server_tick: 1,
                },
            }]
        );

        let mode_events =
            server.handle_client_message(1, ClientMessage::SwitchMode(GameModeKind::JumpMode));
        assert!(server.config().infinite_stamina);
        assert_eq!(server.mode(), GameModeKind::JumpMode);
        assert!(matches!(
            mode_events.as_slice(),
            [ServerEvent::Broadcast(ServerMessage::RoundState {
                mode: GameModeKind::JumpMode,
                ..
            })]
        ));
    }
}
