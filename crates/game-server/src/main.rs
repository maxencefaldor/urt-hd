use net_protocol::{PlayerSnapshot, ServerSnapshotPacket, PROTOCOL_VERSION};
use sim_core::{
    build_calibration_arena, pmove_step, CollisionWorld, PhysicsConfig, PlayerInput, PlayerState,
    TICK_RATE,
};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Authoritative 125Hz dedicated server core scaffold.
/// Uses the exact same `sim-core` physics crate compiled to WASM on browser clients.
/// Milestone 2 attaches `wtransport` (HTTP/3 QUIC datagrams) to feed `pending_inputs`
/// and broadcast `ServerSnapshotPacket`s to connected browser clients.
struct AuthoritativeServer {
    world: CollisionWorld,
    cfg: PhysicsConfig,
    players: HashMap<u32, PlayerState>,
    tick: u32,
}

impl AuthoritativeServer {
    fn new(cfg: PhysicsConfig) -> Self {
        let arena = build_calibration_arena();
        let world = CollisionWorld::new(arena.brushes);
        let mut players = HashMap::new();
        players.insert(1, PlayerState::spawn(arena.spawn_pos, arena.spawn_yaw, &cfg));
        Self {
            world,
            cfg,
            players,
            tick: 0,
        }
    }

    fn step_tick(&mut self, inputs: &HashMap<u32, PlayerInput>) -> ServerSnapshotPacket {
        self.tick = self.tick.wrapping_add(1);
        let mut snapshots = Vec::with_capacity(self.players.len());

        for (&player_id, state) in &mut self.players {
            let input = inputs.get(&player_id).copied().unwrap_or(PlayerInput {
                tick: self.tick,
                ..Default::default()
            });
            pmove_step(state, &input, &self.world, &self.cfg);
            snapshots.push(PlayerSnapshot::from_state(player_id, state));
        }

        ServerSnapshotPacket {
            server_tick: self.tick,
            last_processed_input_tick: self.tick,
            players: snapshots,
        }
    }
}

fn main() {
    let cfg = PhysicsConfig::urt_authentic();
    let mut server = AuthoritativeServer::new(cfg.clone());
    let tick_duration = Duration::from_secs_f64(1.0 / (TICK_RATE as f64));

    println!(
        "[urt-hd game-server] protocol=v{} tickrate={}Hz preset=\"{}\" brushes={}",
        PROTOCOL_VERSION,
        TICK_RATE,
        cfg.preset_name,
        server.world.brushes().len()
    );

    // Run a short deterministic 1-second soak verification when launched in --soak mode
    let soak_ticks = 125u32;
    let empty_inputs = HashMap::new();
    let start = Instant::now();
    for _ in 0..soak_ticks {
        let _snap = server.step_tick(&empty_inputs);
    }
    let elapsed = start.elapsed();
    println!(
        "[urt-hd game-server] simulated {} ticks in {:.2}ms (budget: {:.2}ms/tick)",
        soak_ticks,
        elapsed.as_secs_f64() * 1000.0,
        tick_duration.as_secs_f64() * 1000.0
    );
}
