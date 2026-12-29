//! Standalone differential replay driver for `urt-hd` `sim-core`.
//!
//! Reads a recorded Urban Terror 4.3.4 ground-truth trajectory JSON + shared
//! `oracle_arena.json` brush manifest, initializes `sim_core::PlayerState` at
//! frame 0, steps the exact same per-tick `PlayerInput` stream through
//! `sim_core::pmove_step`, and emits a comparable trajectory JSON.

use serde::{Deserialize, Serialize};
use sim_core::{
    buttons, pmove_step, surface_flags, CollisionWorld, ConvexBrush, MovementMode, PhysicsConfig,
    PlayerInput, PlayerState, Vec3,
};
use std::env;
use std::fs;
use std::path::PathBuf;

// UrT usercmd button bits
const URT_BUTTON_WALKING: u32 = 1 << 4;
const URT_BUTTON_SPRINT: u32 = 1 << 8;

#[derive(Deserialize)]
struct ArenaSpec {
    brushes: Vec<ArenaBrush>,
}

#[derive(Deserialize)]
struct ArenaBrush {
    id: u32,
    kind: String,
    min: [f32; 3],
    max: [f32; 3],
    climb_axis: Option<String>,
    material: String,
    slick: Option<bool>,
    label: Option<String>,
}

#[derive(Deserialize)]
struct RecordedTrajectory {
    scenario: String,
    cvars: RecordedCvars,
    frames: Vec<RecordedFrame>,
}

#[derive(Deserialize)]
struct RecordedCvars {
    g_gravity: f32,
    g_stamina: i32,
    g_walljumps: u8,
}

#[derive(Deserialize)]
struct RecordedFrame {
    tick: u32,
    command_time_ms: i32,
    input: RecordedInput,
    state: RecordedState,
}

#[derive(Deserialize)]
struct RecordedInput {
    forwardmove: i32,
    rightmove: i32,
    upmove: i32,
    buttons: u32,
    yaw_deg: f32,
    pitch_deg: f32,
}

#[derive(Deserialize, Serialize)]
struct RecordedState {
    pos: [f32; 3],
    vel: [f32; 3],
    stamina: f32,
    #[serde(default)]
    health: Option<f32>,
    viewheight: f32,
    on_ground: bool,
}

#[derive(Serialize)]
struct SimFrameOut {
    tick: u32,
    command_time_ms: i32,
    pos: [f32; 3],
    vel: [f32; 3],
    stamina: f32,
    viewheight: f32,
    on_ground: bool,
    mode: String,
    wall_jumps_used: u8,
}

#[derive(Serialize)]
struct SimTrajectoryOut {
    scenario: String,
    preset: String,
    frames: Vec<SimFrameOut>,
}

fn load_world(arena_path: &PathBuf) -> CollisionWorld {
    let raw = fs::read_to_string(arena_path).expect("failed to read arena JSON");
    let spec: ArenaSpec = serde_json::from_str(&raw).expect("failed to parse arena JSON");
    let mut brushes = Vec::with_capacity(spec.brushes.len());
    for b in spec.brushes {
        let flags = if b.slick.unwrap_or(false) {
            surface_flags::SLICK
        } else {
            surface_flags::NONE
        };
        let min = Vec3::new(b.min[0], b.min[1], b.min[2]);
        let max = Vec3::new(b.max[0], b.max[1], b.max[2]);
        let brush = if b.kind == "ramp" {
            ConvexBrush::from_ramp(
                b.id,
                min,
                max,
                b.climb_axis.as_deref().unwrap_or("+x"),
                b.material,
                flags,
                b.label.as_deref(),
            )
        } else {
            ConvexBrush::from_box(b.id, min, max, b.material, flags, b.label.as_deref())
        };
        brushes.push(brush);
    }
    CollisionWorld::new(brushes)
}

fn map_input(tick: u32, inp: &RecordedInput) -> PlayerInput {
    let mut btns = buttons::NONE;
    if inp.upmove > 0 {
        btns |= buttons::JUMP;
    }
    if inp.upmove < 0 {
        btns |= buttons::CROUCH;
    }
    if (inp.buttons & URT_BUTTON_SPRINT) != 0 {
        btns |= buttons::SPRINT;
    }
    if (inp.buttons & URT_BUTTON_WALKING) != 0 {
        btns |= buttons::WALK;
    }
    let scale = if (inp.buttons & URT_BUTTON_WALKING) != 0 {
        64.0
    } else {
        127.0
    };
    PlayerInput {
        tick,
        forward: (inp.forwardmove as f32 / scale).clamp(-1.0, 1.0),
        right: (inp.rightmove as f32 / scale).clamp(-1.0, 1.0),
        yaw: inp.yaw_deg.to_radians(),
        pitch: inp.pitch_deg.to_radians(),
        buttons: btns,
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage: urt-sim-runner <oracle_trajectory.json> <oracle_arena.json> [config_override.json]");
        std::process::exit(1);
    }
    let traj_path = PathBuf::from(&args[1]);
    let arena_path = PathBuf::from(&args[2]);

    let rec: RecordedTrajectory =
        serde_json::from_str(&fs::read_to_string(&traj_path).expect("read trajectory"))
            .expect("parse trajectory");
    let world = load_world(&arena_path);

    let mut cfg = if args.len() >= 4 {
        serde_json::from_str(&fs::read_to_string(&args[3]).expect("read config"))
            .expect("parse PhysicsConfig JSON")
    } else if rec.cvars.g_stamina == 2 {
        PhysicsConfig::urt_jump_mode()
    } else {
        PhysicsConfig::urt_authentic()
    };
    cfg.gravity = rec.cvars.g_gravity;
    cfg.wall_jump_max_chain = rec.cvars.g_walljumps;

    let mut frames_out = Vec::with_capacity(rec.frames.len());
    if let Some(f0) = rec.frames.first() {
        let mut st = PlayerState::spawn(
            Vec3::new(f0.state.pos[0], f0.state.pos[1], f0.state.pos[2]),
            f0.input.yaw_deg.to_radians(),
            &cfg,
        );
        st.command_time_ms = f0.command_time_ms;
        st.vel = Vec3::new(f0.state.vel[0], f0.state.vel[1], f0.state.vel[2]);
        st.stamina = f0.state.stamina;
        if let Some(hp) = f0.state.health {
            st.health = hp;
        }
        st.on_ground = f0.state.on_ground;
        st.has_ground_plane = f0.state.on_ground;
        st.has_ground_entity = f0.state.on_ground;
        st.mode = if st.on_ground {
            MovementMode::Grounded
        } else {
            MovementMode::Airborne
        };

        frames_out.push(SimFrameOut {
            tick: f0.tick,
            command_time_ms: f0.command_time_ms,
            pos: [st.pos.x, st.pos.y, st.pos.z],
            vel: [st.vel.x, st.vel.y, st.vel.z],
            stamina: st.stamina,
            viewheight: st.view_height,
            on_ground: st.has_ground_entity,
            mode: format!("{:?}", st.mode),
            wall_jumps_used: st.wall_jumps_used,
        });

        for f in &rec.frames[1..] {
            let pin = map_input(f.tick, &f.input);
            pmove_step(&mut st, &pin, &world, &cfg);
            frames_out.push(SimFrameOut {
                tick: f.tick,
                command_time_ms: f.command_time_ms,
                pos: [st.pos.x, st.pos.y, st.pos.z],
                vel: [st.vel.x, st.vel.y, st.vel.z],
                stamina: st.stamina,
                viewheight: st.view_height,
                on_ground: st.has_ground_entity,
                mode: format!("{:?}", st.mode),
                wall_jumps_used: st.wall_jumps_used,
            });
        }
    }

    let out = SimTrajectoryOut {
        scenario: rec.scenario,
        preset: cfg.preset_name,
        frames: frames_out,
    };
    println!("{}", serde_json::to_string(&out).expect("serialize output"));
}
