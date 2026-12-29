use crate::collision::CollisionWorld;
use crate::config::{PhysicsConfig, TICK_DT};
use crate::events::SimEvent;
use crate::input::{buttons, PlayerInput};
use crate::math::{clip_velocity, flat_angle_vectors, Vec3};
use crate::state::{surface_flags, MovementMode, PlayerState};

const MAX_CLIP_PLANES: usize = 5;
const GROUND_PROBE_DIST: f32 = 0.25;

/// Executes one deterministic 125Hz (`8ms`) Urban Terror player-movement step.
/// Identical on both browser WASM client (prediction) and authoritative server.
pub fn pmove_step(
    state: &mut PlayerState,
    input: &PlayerInput,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
) {
    let mut discard_events = Vec::new();
    pmove_step_with_events(state, input, world, cfg, &mut discard_events);
}

/// Executes one deterministic 125Hz (`8ms`) Urban Terror player-movement step and
/// appends discrete movement & audio events into `events`.
pub fn pmove_step_with_events(
    state: &mut PlayerState,
    input: &PlayerInput,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
    events: &mut Vec<SimEvent>,
) {
    let dt = TICK_DT;
    state.tick = state.tick.wrapping_add(1);
    state.yaw = input.yaw;
    state.pitch = input.pitch.clamp(-1.55, 1.55);
    state.just_jumped = false;
    state.just_wall_jumped = false;
    state.just_landed_speed = 0.0;

    if state.wall_jump_cooldown > 0 {
        state.wall_jump_cooldown -= 1;
    }
    if state.ladder_cooldown > 0 {
        state.ladder_cooldown -= 1;
    }
    if state.limp_ticks > 0 {
        state.limp_ticks -= 1;
    }
    if state.landing_slow_ticks > 0 {
        state.landing_slow_ticks -= 1;
    }

    // Track fresh jump edge & optional micro-queue for crisp 125Hz timing
    let jump_pressed = input.has_button(buttons::JUMP);
    let fresh_jump = jump_pressed && !state.jump_held;
    state.jump_held = jump_pressed;
    if fresh_jump {
        state.jump_queue_remaining = cfg.jump_queue_ticks.max(1);
    } else if state.jump_queue_remaining > 0 {
        state.jump_queue_remaining -= 1;
    }

    // 1. Handle active Ledge-Grab / Mantle climb state
    if state.mode == MovementMode::LedgeGrab {
        step_ledge_grab(state, world, cfg, dt);
        update_telemetry(state, input, cfg, dt);
        return;
    }

    // 1b. Handle active Ladder climbing & ladder detection (`surface_flags::LADDER`)
    if state.mode == MovementMode::Ladder {
        if fresh_jump {
            perform_ladder_jump(state, cfg, events);
            air_move(state, input, world, cfg, dt);
            update_view_height(state, cfg, dt);
            update_telemetry(state, input, cfg, dt);
            return;
        }
        if step_ladder_move(state, input, world, cfg, dt, events) {
            update_view_height(state, cfg, dt);
            update_telemetry(state, input, cfg, dt);
            return;
        }
    } else if state.ladder_cooldown == 0
        && try_attach_ladder(state, input, world, cfg)
        && step_ladder_move(state, input, world, cfg, dt, events)
    {
        update_view_height(state, cfg, dt);
        update_telemetry(state, input, cfg, dt);
        return;
    }

    // 2. Ground trace & landing detection
    let was_on_ground = state.on_ground;
    let pre_land_vz = state.vel.z;
    ground_trace(state, world, cfg);

    let mut landed_this_tick = false;
    if state.on_ground {
        state.wall_jumps_used = 0;
        state.last_wall_normal = Vec3::ZERO;
        if !was_on_ground {
            handle_landing(state, (-pre_land_vz).max(0.0), cfg, events);
            landed_this_tick = true;
        }
    }

    // 3. Stance, crouch clearance, and Urban Terror Powerslide transitions
    update_duck_and_powerslide(state, input, world, cfg, landed_this_tick, events);

    // 4. Urban Terror Sprint intent (computed from pre-tick stamina before movement)
    update_sprint_intent(state, input, cfg);

    // 5. Check jump, wall-jump, or ledge-grab
    let mut jumped_this_tick = false;
    if state.on_ground {
        if state.jump_queue_remaining > 0 || (cfg.auto_hop_on_hold && jump_pressed) {
            perform_ground_jump(state, cfg, events);
            jumped_this_tick = true;
        }
    } else {
        // Airborne: keep UrT 3-chain wall-jump on fresh jump press so holding Space
        // while strafing past a wall never accidentally wastes a wall-jump.
        if fresh_jump && try_wall_jump(state, input, world, cfg, events) {
            jumped_this_tick = true;
        } else if cfg.ledge_grab_enabled && try_start_ledge_grab(state, input, world, cfg, events) {
            update_telemetry(state, input, cfg, dt);
            return;
        }
    }

    // 6. Execute movement regime (Powerslide / Walk / Air)
    let on_ground_before_move = state.on_ground;
    let vz_before_move = state.vel.z;
    if state.mode == MovementMode::Powersliding && state.on_ground && !jumped_this_tick {
        powerslide_move(state, input, world, cfg, dt);
    } else if state.on_ground && !jumped_this_tick {
        walk_move(state, input, world, cfg, dt);
    } else {
        air_move(state, input, world, cfg, dt);
    }

    // 7. Re-validate ground contact after displacement & detect air-to-ground touchdown on this tick
    if !jumped_this_tick {
        ground_trace(state, world, cfg);
        if state.on_ground {
            state.wall_jumps_used = 0;
            state.last_wall_normal = Vec3::ZERO;
            if !on_ground_before_move {
                let impact_speed = (-(vz_before_move - cfg.gravity * dt * 0.5)).max(0.0);
                handle_landing(state, impact_speed, cfg, events);
                // Allow landing straight into a powerslide when holding crouch at high speed
                update_duck_and_powerslide(state, input, world, cfg, true, events);
            }
        }
    }

    // Exact Quake III / UrT 4.3.4 integer velocity quantization (`SnapVector` at end of pmove)
    if cfg.snap_velocity_q3 {
        state.vel = state.vel.snap_q3();
    }

    // Update stamina drain/regen on grounded ticks using post-move velocity
    if on_ground_before_move && !jumped_this_tick {
        update_stamina_post_move(state, input, cfg, dt);
    } else if cfg.infinite_stamina {
        state.stamina = state.effective_max_stamina(cfg);
        state.is_exhausted = false;
    }

    update_view_height(state, cfg, dt);

    // Update mode label & live telemetry
    if state.mode != MovementMode::Powersliding
        && state.mode != MovementMode::LedgeGrab
        && state.mode != MovementMode::Ladder
    {
        state.mode = if state.on_ground {
            MovementMode::Grounded
        } else {
            MovementMode::Airborne
        };
    }

    update_telemetry(state, input, cfg, dt);

    // Footstep cadence events (silent when walking or crouched, matching authentic UrT)
    if state.on_ground
        && state.mode == MovementMode::Grounded
        && !state.is_crouched
        && !input.has_button(buttons::WALK)
        && state.horizontal_speed > 45.0
    {
        state.footstep_dist += state.horizontal_speed * dt;
        let stride = if state.is_sprinting { 86.0 } else { 72.0 };
        if state.footstep_dist >= stride {
            state.footstep_dist -= stride;
            events.push(SimEvent::Footstep {
                material: state.ground_material_id.clone(),
                sprint: state.is_sprinting,
            });
        }
    } else if !state.on_ground {
        state.footstep_dist = 0.0;
    }
}

fn handle_landing(
    state: &mut PlayerState,
    impact_speed: f32,
    cfg: &PhysicsConfig,
    events: &mut Vec<SimEvent>,
) {
    state.wall_jumps_used = 0;
    state.last_wall_normal = Vec3::ZERO;
    state.just_landed_speed = impact_speed;

    if impact_speed > 80.0 {
        events.push(SimEvent::Land {
            speed: impact_speed,
            material: state.ground_material_id.clone(),
        });
    }

    // Authentic UrT fall damage & leg-impact fatigue
    if impact_speed > cfg.fall_damage_min_speed
        && (state.ground_surface_flags & surface_flags::NO_DAMAGE) == 0
        && !cfg.infinite_stamina
    {
        let dmg = ((impact_speed - cfg.fall_damage_min_speed) * cfg.fall_damage_scale)
            .clamp(1.0, 100.0);
        state.health = (state.health - dmg).max(0.0);
        state.vel.x *= 0.75;
        state.vel.y *= 0.75;
        state.landing_slow_ticks = state.landing_slow_ticks.max(35);

        if impact_speed > cfg.fall_damage_severe_speed {
            state.landing_slow_ticks = state.landing_slow_ticks.max(75);
            state.limp_ticks = state.limp_ticks.max(375);
            state.bleed_stacks = (state.bleed_stacks + 1).min(5);
        }
    }

    if state.tracking_jump {
        let delta = state.pos.sub(state.takeoff_pos);
        let horiz_dist = delta.length_2d();
        if horiz_dist > 16.0 {
            state.last_jump_distance = horiz_dist;
        }
        state.tracking_jump = false;
    }
}

fn update_view_height(state: &mut PlayerState, cfg: &PhysicsConfig, dt: f32) {
    let target_vh = if state.is_crouched || state.mode == MovementMode::Powersliding {
        cfg.crouch_view_height
    } else {
        cfg.stand_view_height
    };
    if cfg.view_height_instant_snap {
        state.view_height = target_vh;
    } else {
        state.view_height += (target_vh - state.view_height) * (18.0 * dt).min(1.0);
    }
}

fn ground_trace(state: &mut PlayerState, world: &CollisionWorld, cfg: &PhysicsConfig) {
    let maxs = state.current_hull_maxs(cfg);
    let probe_end = Vec3::new(state.pos.x, state.pos.y, state.pos.z - GROUND_PROBE_DIST);
    let tr = world.box_trace(state.pos, probe_end, cfg.hull_mins, maxs);

    // Moving rapidly upward -> leaving ground (e.g., jumping off a ramp)
    if state.vel.z > 180.0 && tr.plane_normal.z < 1.0 {
        state.on_ground = false;
        state.ground_normal = Vec3::ZERO;
        state.ground_surface_flags = surface_flags::NONE;
        return;
    }

    if tr.fraction < 1.0 && !tr.all_solid && tr.plane_normal.z >= cfg.min_walk_normal {
        state.on_ground = true;
        state.ground_normal = tr.plane_normal;
        state.ground_surface_flags = tr.surface_flags;
        state.ground_material_id = tr.material_id;
    } else {
        state.on_ground = false;
        state.ground_normal = Vec3::ZERO;
        state.ground_surface_flags = surface_flags::NONE;
    }
}

fn update_duck_and_powerslide(
    state: &mut PlayerState,
    input: &PlayerInput,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
    just_landed: bool,
    events: &mut Vec<SimEvent>,
) {
    let crouch_held = input.has_button(buttons::CROUCH);
    let horiz_speed = state.vel.length_2d();

    if crouch_held {
        let was_crouched = state.is_crouched;
        state.is_crouched = true;

        // Real UrT 4.3.4 deducts 30.0 stamina on standing -> crouched transition
        if !was_crouched && !cfg.infinite_stamina && cfg.stamina_crouch_init_cost > 0.0 {
            state.stamina = (state.stamina - cfg.stamina_crouch_init_cost).max(0.0);
            if state.stamina <= cfg.stamina_exhausted_threshold {
                state.is_exhausted = true;
            }
        }

        // Trigger UrT Powerslide when:
        // (a) Pressing crouch while grounded at >= powerslide_min_speed, OR
        // (b) Landing on the floor while already holding crouch at >= powerslide_min_speed!
        // Note: Authentic UrT lets you initiate/sustain powerslides even at 0 stamina!
        if state.on_ground
            && state.mode != MovementMode::Powersliding
            && horiz_speed >= cfg.powerslide_min_speed
            && (!was_crouched || just_landed)
        {
            state.mode = MovementMode::Powersliding;
            if (cfg.powerslide_entry_boost - 1.0).abs() > 1e-5 {
                state.vel.x *= cfg.powerslide_entry_boost;
                state.vel.y *= cfg.powerslide_entry_boost;
            }
            events.push(SimEvent::PowerslideStart);
        }
    } else {
        // Attempt to stand up — verify ceiling clearance with full standing hull
        if state.is_crouched {
            let tr = world.box_trace(state.pos, state.pos, cfg.hull_mins, cfg.stand_hull_maxs);
            if !tr.start_solid && !tr.all_solid {
                state.is_crouched = false;
                if state.mode == MovementMode::Powersliding {
                    state.mode = if state.on_ground {
                        MovementMode::Grounded
                    } else {
                        MovementMode::Airborne
                    };
                }
            }
        }
    }

    // Exit powerslide if we slowed down below stop threshold or left the ground
    if state.mode == MovementMode::Powersliding {
        if !state.on_ground {
            state.mode = MovementMode::Airborne;
        } else if horiz_speed < cfg.powerslide_stop_speed || !crouch_held {
            state.mode = MovementMode::Grounded;
        }
    }
}

fn update_sprint_intent(state: &mut PlayerState, input: &PlayerInput, cfg: &PhysicsConfig) {
    // Authentic UrT 4.3.4 sprint only activates when moving purely forward (no lateral strafe)
    let pure_forward = input.forward > 0.01 && input.right.abs() < 0.01;
    let can_sprint = cfg.infinite_stamina || !state.is_exhausted;
    state.is_sprinting = input.has_button(buttons::SPRINT)
        && !input.has_button(buttons::WALK)
        && !state.is_crouched
        && pure_forward
        && can_sprint;
}

/// Exact Urban Terror 4.3.4 stamina drain & speed-dependent regeneration model.
/// Matches `qagame.qvm` raw integer (0..30000 = 0.00..300.00) stamina ticks.
fn update_stamina_post_move(
    state: &mut PlayerState,
    input: &PlayerInput,
    cfg: &PhysicsConfig,
    dt: f32,
) {
    let max_stam = state.effective_max_stamina(cfg);
    if cfg.infinite_stamina {
        state.stamina = max_stam;
        state.is_exhausted = false;
        return;
    }

    let spd = state.vel.length_2d();

    if state.mode == MovementMode::Powersliding && cfg.stamina_slide_drain > 0.0 {
        state.stamina = (state.stamina - cfg.stamina_slide_drain * dt).max(0.0);
        return;
    }

    if state.is_sprinting {
        let drain = if spd > cfg.run_speed {
            // Above base run speed (220 QU/s): exact -(v - 220) * 0.5 raw units / 8ms
            ((spd - cfg.run_speed) * 0.5).round() / 100.0
        } else if spd > cfg.stop_speed {
            // Ramp-up sprint window (100 < v <= 220 QU/s): exact -0.34 / 8ms
            0.34
        } else {
            0.0
        };
        if drain > 0.0 {
            let next_raw = ((state.stamina * 100.0).round() - (drain * 100.0).round()).max(0.0);
            state.stamina = next_raw / 100.0;
        }
        if state.stamina <= cfg.stamina_exhausted_threshold {
            state.is_exhausted = true;
            state.stamina = 0.0;
        }
    } else if state.is_exhausted && input.has_button(buttons::SPRINT) && input.forward > 0.01 {
        // Holding sprint while exhausted stays pinned at 0 stamina until sprint/forward is released
        state.stamina = 0.0;
    } else {
        // Grounded speed-dependent regeneration: +48 raw/tick idle (60/s) tapering linearly to 0 at 1.2 * run_speed (264 QU/s)
        let cap_speed = cfg.run_speed * 1.2;
        let idle_raw = cfg.stamina_regen_idle * dt * 100.0; // 48.0 at 60/s, 8ms
        let regen_raw = (idle_raw * (1.0 - spd / cap_speed)).floor().max(0.0);
        if regen_raw > 0.0 {
            let next_raw = ((state.stamina * 100.0).round() + regen_raw).min(max_stam * 100.0);
            state.stamina = next_raw / 100.0;
        }
        if state.stamina > cfg.stamina_exhausted_threshold {
            state.is_exhausted = false;
        }
    }
}

fn perform_ground_jump(state: &mut PlayerState, cfg: &PhysicsConfig, events: &mut Vec<SimEvent>) {
    let exhausted = !cfg.infinite_stamina && state.is_exhausted;
    let jump_scale = if exhausted {
        cfg.exhausted_jump_scale
    } else {
        1.0
    };

    // Authentic Q3/UrT ramp-jumping: preserve a tuned fraction of upward ramp velocity
    let ramp_bonus = if state.ground_normal.z > 0.0
        && state.ground_normal.z < 0.99
        && state.vel.z > 0.0
    {
        state.vel.z * cfg.ramp_jump_boost
    } else {
        0.0
    };

    // Record exact horizontal circle-jump takeoff speed before leaving ground
    state.takeoff_speed = state.vel.length_2d();
    if exhausted {
        state.vel.x *= 0.5;
        state.vel.y *= 0.5;
    }
    state.vel.z = cfg.jump_velocity * jump_scale + ramp_bonus;
    state.on_ground = false;
    state.ground_normal = Vec3::ZERO;
    state.mode = MovementMode::Airborne;
    state.jump_queue_remaining = 0;
    state.just_jumped = true;

    // Begin jump distance measurement
    state.takeoff_pos = state.pos;
    state.tracking_jump = true;

    if !cfg.infinite_stamina {
        state.stamina = (state.stamina - cfg.stamina_jump_cost).max(0.0);
        if state.stamina <= cfg.stamina_exhausted_threshold {
            state.is_exhausted = true;
        }
    }

    events.push(SimEvent::Jump);
}

/// Probes around the player hull for an adjacent `surface_flags::LADDER` brush face.
fn probe_ladder_face(
    state: &PlayerState,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
    dirs: &[Vec3],
    probe_dist: f32,
) -> Option<Vec3> {
    let maxs = state.current_hull_maxs(cfg);
    let mut best_frac = 1.0_f32;
    let mut best_normal = Vec3::ZERO;

    for &dir in dirs {
        if dir.length_2d_sq() < 1e-4 {
            continue;
        }
        let end = state.pos.add(dir.mul(probe_dist));
        let tr = world.box_trace(state.pos, end, cfg.hull_mins, maxs);
        if tr.fraction < best_frac
            && !tr.all_solid
            && tr.plane_normal.z.abs() < 0.35
            && (tr.surface_flags & surface_flags::LADDER) != 0
        {
            best_frac = tr.fraction;
            best_normal = Vec3::new(tr.plane_normal.x, tr.plane_normal.y, 0.0).normalize_2d_or_zero();
        }
    }

    if best_frac < 1.0 && best_normal.length_2d_sq() > 0.5 {
        Some(best_normal)
    } else {
        None
    }
}

fn try_attach_ladder(
    state: &mut PlayerState,
    input: &PlayerInput,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
) -> bool {
    let (fwd, right) = flat_angle_vectors(input.yaw);
    let (wish_dir, wish_scale) = compute_wish_dir(input);
    let dirs = [fwd, wish_dir, right, right.mul(-1.0)];

    let Some(normal) = probe_ladder_face(state, world, cfg, &dirs, 6.0) else {
        return false;
    };

    // Only grab the ladder if moving toward it (or airborne pressing against it)
    let pressing_into = wish_scale > 0.05 && wish_dir.dot(normal) < -0.15;
    if !pressing_into && state.on_ground {
        return false;
    }

    state.mode = MovementMode::Ladder;
    state.ladder_normal = normal;
    state.on_ground = false;
    state.ground_normal = Vec3::ZERO;
    state.wall_jumps_used = 0;
    true
}

fn perform_ladder_jump(state: &mut PlayerState, cfg: &PhysicsConfig, events: &mut Vec<SimEvent>) {
    let out = state.ladder_normal.normalize_2d_or_zero();
    state.vel = Vec3::new(
        out.x * cfg.ladder_jump_push,
        out.y * cfg.ladder_jump_push,
        cfg.jump_velocity * 0.85,
    );
    state.takeoff_speed = state.vel.length_2d();
    state.takeoff_pos = state.pos;
    state.tracking_jump = true;
    state.mode = MovementMode::Airborne;
    state.on_ground = false;
    state.ladder_cooldown = 18;
    state.just_jumped = true;
    state.jump_queue_remaining = 0;
    events.push(SimEvent::Jump);
}

/// Steps vertical & lateral movement while latched to a `LADDER` face.
/// Returns `true` if the player remains on the ladder after this tick.
fn step_ladder_move(
    state: &mut PlayerState,
    input: &PlayerInput,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
    dt: f32,
    events: &mut Vec<SimEvent>,
) -> bool {
    let (fwd, right) = flat_angle_vectors(input.yaw);
    let into_ladder = state.ladder_normal.mul(-1.0);
    let dirs = [into_ladder, fwd, right, right.mul(-1.0)];

    let Some(normal) = probe_ladder_face(state, world, cfg, &dirs, 10.0) else {
        // Reached top of ladder -> crisp forward/up mantle onto deck lip
        if state.vel.z > 20.0 {
            let onto_deck = state.ladder_normal.mul(-115.0);
            state.vel = Vec3::new(onto_deck.x, onto_deck.y, 115.0);
        }
        state.mode = MovementMode::Airborne;
        return false;
    };
    state.ladder_normal = normal;

    let fmove = input.forward.clamp(-1.0, 1.0);
    let rmove = input.right.clamp(-1.0, 1.0);
    let (wish_dir, wish_scale) = compute_wish_dir(input);

    // Explicitly backing away from the ladder while grounded detaches cleanly
    if wish_scale > 0.25 && wish_dir.dot(normal) > 0.65 && fmove <= 0.0 {
        let down_tr = world.box_trace(
            state.pos,
            Vec3::new(state.pos.x, state.pos.y, state.pos.z - 2.0),
            cfg.hull_mins,
            state.current_hull_maxs(cfg),
        );
        if down_tr.fraction < 1.0 && down_tr.plane_normal.z >= cfg.min_walk_normal {
            state.mode = MovementMode::Grounded;
            state.on_ground = true;
            return false;
        }
    }

    // Vertical climb along look pitch & forward input (looking level + W climbs up; looking down + W climbs down)
    let vertical_dir = if state.pitch < -0.35 {
        state.pitch.sin()
    } else {
        state.pitch.sin().max(0.85)
    };
    let climb_z = fmove * vertical_dir * cfg.ladder_speed;

    // Lateral shimmy along the ladder surface tangent
    let tangent = Vec3::new(-normal.y, normal.x, 0.0).normalize_2d_or_zero();
    let strafe_proj = right.mul(rmove).dot(tangent);
    let lateral = tangent.mul(strafe_proj * cfg.ladder_speed * 0.65);

    // Light inward hold keeps hull aligned with ladder rungs while climbing
    let hold_in = if fmove.abs() > 0.01 {
        normal.mul(-16.0)
    } else {
        Vec3::ZERO
    };

    state.vel = Vec3::new(lateral.x + hold_in.x, lateral.y + hold_in.y, climb_z);
    slide_move(state, world, cfg, dt, false);

    // Ladder rung audio cadence
    if climb_z.abs() > 20.0 {
        state.footstep_dist += climb_z.abs() * dt;
        if state.footstep_dist >= 36.0 {
            state.footstep_dist -= 36.0;
            events.push(SimEvent::Footstep {
                material: "ladder/steel_rung".to_string(),
                sprint: false,
            });
        }
    }

    // Detach gently when descending onto solid floor
    if climb_z < -10.0 {
        let down_tr = world.box_trace(
            state.pos,
            Vec3::new(state.pos.x, state.pos.y, state.pos.z - GROUND_PROBE_DIST),
            cfg.hull_mins,
            state.current_hull_maxs(cfg),
        );
        if down_tr.fraction < 1.0 && down_tr.plane_normal.z >= cfg.min_walk_normal {
            state.mode = MovementMode::Grounded;
            state.on_ground = true;
            state.ground_normal = down_tr.plane_normal;
            state.ground_surface_flags = down_tr.surface_flags;
            state.ground_material_id = down_tr.material_id;
            return false;
        }
    }

    true
}

/// Authentic Urban Terror 4.3.4 3-chain Wall-Jump solver.
fn try_wall_jump(
    state: &mut PlayerState,
    input: &PlayerInput,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
    events: &mut Vec<SimEvent>,
) -> bool {
    if state.wall_jumps_used >= cfg.wall_jump_max_chain || state.wall_jump_cooldown > 0 {
        return false;
    }
    if cfg.wall_jump_requires_vz_le_zero && state.vel.z > 0.0 {
        return false;
    }
    if !cfg.infinite_stamina && state.is_exhausted {
        return false;
    }

    let (fwd, right) = flat_angle_vectors(input.yaw);
    let maxs = state.current_hull_maxs(cfg);
    let probe = cfg.wall_jump_probe_dist;

    // Probe 8 horizontal directions around the player hull (prioritizing facing & lateral walls)
    let dirs = [
        fwd,
        right,
        right.mul(-1.0),
        fwd.mul(-1.0),
        fwd.add(right).normalize_2d_or_zero(),
        fwd.sub(right).normalize_2d_or_zero(),
        fwd.mul(-1.0).add(right).normalize_2d_or_zero(),
        fwd.mul(-1.0).sub(right).normalize_2d_or_zero(),
    ];

    let mut best_frac = 1.0_f32;
    let mut best_normal = Vec3::ZERO;

    for dir in dirs {
        let end = state.pos.add(dir.mul(probe));
        let tr = world.box_trace(state.pos, end, cfg.hull_mins, maxs);
        if tr.fraction < best_frac
            && !tr.all_solid
            && tr.plane_normal.z.abs() < 0.25
            && (tr.surface_flags & surface_flags::NO_WALLJUMP) == 0
        {
            best_frac = tr.fraction;
            best_normal = Vec3::new(tr.plane_normal.x, tr.plane_normal.y, 0.0).normalize_2d_or_zero();
        }
    }

    if best_frac >= 1.0 || best_normal.length_2d_sq() < 0.5 {
        return false;
    }

    // Authentic UrT 4.3.4 Wall-Jump exit vector:
    // 1. Preserve 100% of tangential velocity along the wall plane
    // 2. Apply equal-strength [1.0, 1.0, 1.0] outward push along wall normal (200 QU/s)
    // 3. Reset vertical velocity cleanly to `wall_jump_up_velocity` (270 QU/s)
    let horiz_vel = Vec3::new(state.vel.x, state.vel.y, 0.0);
    let into_wall = horiz_vel.dot(best_normal);
    let tangential = if into_wall < 0.0 {
        horiz_vel.sub(best_normal.mul(into_wall))
    } else {
        horiz_vel
    };

    let push_dir = if cfg.wall_jump_look_influence > 1e-5 {
        let mut look_away = fwd;
        let look_dot = look_away.dot(best_normal);
        if look_dot < 0.0 {
            look_away = look_away.sub(best_normal.mul(2.0 * look_dot));
        }
        look_away = look_away.normalize_2d_or_zero();
        best_normal
            .mul(1.0 - cfg.wall_jump_look_influence)
            .add(look_away.mul(cfg.wall_jump_look_influence))
            .normalize_2d_or_zero()
    } else {
        best_normal
    };

    let final_horiz = tangential.add(push_dir.mul(cfg.wall_jump_normal_push));

    state.vel.x = final_horiz.x;
    state.vel.y = final_horiz.y;
    state.vel.z = cfg.wall_jump_up_velocity;

    state.wall_jumps_used += 1;
    state.wall_jump_cooldown = cfg.wall_jump_cooldown_ticks;
    state.last_wall_normal = best_normal;
    state.just_wall_jumped = true;
    state.jump_queue_remaining = 0;

    if !cfg.infinite_stamina {
        state.stamina = (state.stamina - cfg.stamina_walljump_cost).max(0.0);
        if state.stamina <= cfg.stamina_exhausted_threshold {
            state.is_exhausted = true;
        }
    }

    events.push(SimEvent::WallJump {
        chain: state.wall_jumps_used,
    });

    true
}

/// Urban Terror Ledge-Grab / Mantle detection:
/// Triggered when airborne, pressing forward into a waist-level ledge whose top has clear room.
fn try_start_ledge_grab(
    state: &mut PlayerState,
    input: &PlayerInput,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
    events: &mut Vec<SimEvent>,
) -> bool {
    if input.forward <= 0.25 || state.vel.z < -260.0 || state.vel.z > 240.0 {
        return false;
    }

    let (fwd, _) = flat_angle_vectors(input.yaw);
    let maxs = state.current_hull_maxs(cfg);

    // 1. Check there is a vertical wall directly ahead
    let wall_tr = world.box_trace(
        state.pos,
        state.pos.add(fwd.mul(cfg.ledge_grab_probe_dist)),
        cfg.hull_mins,
        maxs,
    );
    if wall_tr.fraction >= 1.0 || wall_tr.plane_normal.z.abs() > 0.25 {
        return false;
    }

    // 2. Check upward clearance above current head up to +38 QU
    let max_climb = 38.0_f32;
    let probe_start = Vec3::new(
        state.pos.x + fwd.x * (cfg.ledge_grab_probe_dist + 8.0),
        state.pos.y + fwd.y * (cfg.ledge_grab_probe_dist + 8.0),
        state.pos.z + max_climb,
    );
    let probe_end = Vec3::new(probe_start.x, probe_start.y, state.pos.z - 8.0);
    let top_tr = world.box_trace(probe_start, probe_end, cfg.hull_mins, cfg.crouch_hull_maxs);

    // Ledge top must be walkable, not starting solid, and higher than current feet
    if top_tr.start_solid
        || top_tr.all_solid
        || top_tr.fraction >= 1.0
        || top_tr.plane_normal.z < cfg.min_walk_normal
    {
        return false;
    }

    let climb_delta = top_tr.end_pos.z - state.pos.z;
    if !(12.0..=max_climb).contains(&climb_delta) {
        return false;
    }

    // Confirm space directly above our current position to rise cleanly
    let up_tr = world.box_trace(
        state.pos,
        Vec3::new(state.pos.x, state.pos.y, top_tr.end_pos.z + 2.0),
        cfg.hull_mins,
        cfg.crouch_hull_maxs,
    );
    if up_tr.fraction < 0.95 {
        return false;
    }

    state.mode = MovementMode::LedgeGrab;
    state.ledge_target_z = top_tr.end_pos.z + 1.0;
    state.ledge_forward = fwd;
    state.vel = Vec3::new(0.0, 0.0, cfg.ledge_grab_climb_speed);
    state.wall_jumps_used = 0;
    events.push(SimEvent::LedgeGrab);
    true
}

fn step_ledge_grab(
    state: &mut PlayerState,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
    dt: f32,
) {
    let climb_step = cfg.ledge_grab_climb_speed * dt;
    let next_z = (state.pos.z + climb_step).min(state.ledge_target_z);
    let maxs = cfg.crouch_hull_maxs;

    let up_tr = world.box_trace(
        state.pos,
        Vec3::new(state.pos.x, state.pos.y, next_z),
        cfg.hull_mins,
        maxs,
    );
    state.pos = up_tr.end_pos;

    if state.pos.z >= state.ledge_target_z - 0.5 || up_tr.fraction < 1.0 {
        // Pull forward onto the ledge top
        let pull_end = state.pos.add(state.ledge_forward.mul(18.0));
        let fwd_tr = world.box_trace(state.pos, pull_end, cfg.hull_mins, maxs);
        state.pos = fwd_tr.end_pos;
        state.vel = state.ledge_forward.mul(cfg.run_speed * 0.55);
        state.mode = MovementMode::Grounded;
        state.on_ground = true;
    }
}

/// Computes effective sprint wishspeed with authentic UrT 4.3.4 linear fatigue taper below 25% (75.0) stamina.
#[inline]
fn effective_sprint_speed(state: &PlayerState, cfg: &PhysicsConfig) -> f32 {
    if cfg.infinite_stamina
        || cfg.stamina_fatigue_taper_threshold <= 0.0
        || state.stamina >= cfg.stamina_fatigue_taper_threshold
    {
        cfg.sprint_speed
    } else {
        let floor_speed = cfg.sprint_speed * 0.75; // 255.0 QU/s at 0 stamina right before exhaustion
        let frac = (state.stamina / cfg.stamina_fatigue_taper_threshold).clamp(0.0, 1.0);
        floor_speed + (cfg.sprint_speed - floor_speed) * frac
    }
}

fn target_wish_speed(state: &PlayerState, input: &PlayerInput, cfg: &PhysicsConfig) -> f32 {
    let mut base = if !cfg.infinite_stamina && state.is_exhausted {
        if state.is_crouched {
            cfg.crouch_speed
        } else {
            cfg.exhausted_speed
        }
    } else if state.is_crouched {
        cfg.crouch_speed
    } else if input.has_button(buttons::WALK) {
        cfg.walk_speed
    } else if state.is_sprinting {
        effective_sprint_speed(state, cfg)
    } else {
        cfg.run_speed
    };

    // Configurable backpedal ratio (real UrT 4.3.4 measured = 1.0)
    if input.forward < -0.01 && (cfg.backpedal_scale - 1.0).abs() > 1e-5 {
        let f = (-input.forward).clamp(0.0, 1.0);
        let r = input.right.abs().clamp(0.0, 1.0);
        let back_ratio = f / (f + r).max(1e-6);
        base *= 1.0 - (1.0 - cfg.backpedal_scale) * back_ratio;
    }

    // Weapon weight multiplier (1.0 for standalone pmove tests; weapon-driven in GameWorld)
    base *= state.weapon_speed_mult.clamp(0.5, 1.25);

    // Leg injury limp & severe landing fatigue speed penalties
    if state.limp_ticks > 0 {
        base *= cfg.leg_limp_speed_scale;
    }
    if state.landing_slow_ticks > 0 {
        base *= 0.80;
    }

    base
}

fn compute_wish_dir(input: &PlayerInput) -> (Vec3, f32) {
    let (fwd, right) = flat_angle_vectors(input.yaw);
    let fmove = input.forward.clamp(-1.0, 1.0);
    let rmove = input.right.clamp(-1.0, 1.0);
    let wish_vel = fwd.mul(fmove).add(right.mul(rmove));
    let mag = wish_vel.length_2d();
    if mag > 1e-6 {
        (wish_vel.mul(1.0 / mag), mag.min(1.0))
    } else {
        (Vec3::ZERO, 0.0)
    }
}

/// Exact Quake III `PM_Friction`.
fn apply_friction(state: &mut PlayerState, friction_coeff: f32, cfg: &PhysicsConfig, dt: f32) {
    let speed = state.vel.length_2d();
    if speed < 1.0 {
        state.vel.x = 0.0;
        state.vel.y = 0.0;
        return;
    }
    let control = speed.max(cfg.stop_speed);
    let drop = control * friction_coeff * dt;
    let new_speed = (speed - drop).max(0.0);
    let scale = new_speed / speed;
    state.vel.x *= scale;
    state.vel.y *= scale;
}

/// Exact Quake III / Urban Terror `PM_Accelerate` (dot-product projection clamp).
/// This exact formula produces authentic circle-jumping and strafe-jumping acceleration.
#[inline]
fn accelerate(vel: &mut Vec3, wish_dir: Vec3, wish_speed: f32, accel: f32, dt: f32) {
    let current_speed = vel.dot(wish_dir);
    let add_speed = wish_speed - current_speed;
    if add_speed <= 0.0 {
        return;
    }
    let mut accel_speed = accel * dt * wish_speed;
    if accel_speed > add_speed {
        accel_speed = add_speed;
    }
    vel.x += accel_speed * wish_dir.x;
    vel.y += accel_speed * wish_dir.y;
    vel.z += accel_speed * wish_dir.z;
}

/// Exact Quake III `AngleVectors` + `VectorNormalize` + `PM_CmdScale` ground wish-velocity
/// builder used by `walk_move` (reproduces Q3/UrT 4.3.4 `wishspeed > run_speed` accel parity).
fn compute_ground_wish_q3(
    state: &PlayerState,
    input: &PlayerInput,
    cfg: &PhysicsConfig,
) -> (Vec3, f32) {
    let cmd_unit = if input.has_button(buttons::WALK) {
        64.0_f32
    } else {
        127.0_f32
    };
    let fmove = (input.forward.clamp(-1.0, 1.0) * cmd_unit).round();
    let smove = (input.right.clamp(-1.0, 1.0) * cmd_unit).round();
    let max_cmd = fmove.abs().max(smove.abs());
    if max_cmd < 1e-4 {
        return (Vec3::ZERO, 0.0);
    }

    // Q3 `PM_UpdateViewAngles` quantizes yaw & pitch to signed 16-bit shorts.
    // Real UrT 4.3.4 applies a +2000 short (+10.986328125 deg) viewangles[PITCH] baseline
    // on cmd->angles[0] before `AngleVectors`, affecting `cp = cos(pitch)` prior to
    // `VectorNormalize(pml.forward)` in `PM_WalkMove`.
    let (yaw_deg, pitch_deg) = if cfg.snap_velocity_q3 {
        let sh_yaw = ((input.yaw.to_degrees() * (65536.0 / 360.0)).round() as i32) as i16;
        let sh_pitch =
            (((input.pitch.to_degrees() * (65536.0 / 360.0)).round() as i32).wrapping_add(2000))
                as i16;
        (
            (sh_yaw as f32) * (360.0 / 65536.0),
            (sh_pitch as f32) * (360.0 / 65536.0),
        )
    } else {
        (input.yaw.to_degrees(), input.pitch.to_degrees())
    };
    let deg2rad = std::f32::consts::TAU / 360.0;
    let angle_y = yaw_deg * deg2rad;
    let sy = (angle_y as f64).sin() as f32;
    let cy = (angle_y as f64).cos() as f32;
    let angle_p = pitch_deg * deg2rad;
    let cp = (angle_p as f64).cos() as f32;

    // Exact Q3 `AngleVectors` -> project flat -> `VectorNormalize(pml.forward)` & `VectorNormalize(pml.right)`
    let mut fx = cp * cy;
    let mut fy = cp * sy;
    let lf = (fx * fx + fy * fy).sqrt();
    if lf > 0.0 {
        let ilf = 1.0 / lf;
        fx *= ilf;
        fy *= ilf;
    }

    let mut rx = sy;
    let mut ry = -cy;
    let lr = (rx * rx + ry * ry).sqrt();
    if lr > 0.0 {
        let ilr = 1.0 / lr;
        rx *= ilr;
        ry *= ilr;
    }

    let wx = fx * fmove + rx * smove;
    let wy = fy * fmove + ry * smove;
    let wlen = (wx * wx + wy * wy).sqrt();
    if wlen <= 1e-6 {
        return (Vec3::ZERO, 0.0);
    }
    let iwlen = 1.0 / wlen;
    let wish_dir = Vec3::new(wx * iwlen, wy * iwlen, 0.0);

    // Base `ps->speed` (for WALK, Q3 scales run_speed by 64/127 via cmd_unit = 64)
    let ps_speed = if input.has_button(buttons::WALK) && !state.is_crouched && (!state.is_exhausted || cfg.infinite_stamina) {
        let mut s = cfg.run_speed;
        if input.forward < -0.01 && (cfg.backpedal_scale - 1.0).abs() > 1e-5 {
            let f = (-input.forward).clamp(0.0, 1.0);
            let r = input.right.abs().clamp(0.0, 1.0);
            let back_ratio = f / (f + r).max(1e-6);
            s *= 1.0 - (1.0 - cfg.backpedal_scale) * back_ratio;
        }
        s *= state.weapon_speed_mult.clamp(0.5, 1.25);
        if state.limp_ticks > 0 {
            s *= cfg.leg_limp_speed_scale;
        }
        if state.landing_slow_ticks > 0 {
            s *= 0.80;
        }
        s
    } else {
        target_wish_speed(state, input, cfg)
    };

    let total = (fmove * fmove + smove * smove).sqrt();
    let scale = (ps_speed * max_cmd) / (127.0 * total);
    let wish_speed = wlen * scale;
    (wish_dir, wish_speed)
}

fn walk_move(
    state: &mut PlayerState,
    input: &PlayerInput,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
    dt: f32,
) {
    let is_slick = (state.ground_surface_flags & surface_flags::SLICK) != 0;
    let fric = if is_slick {
        cfg.slick_friction
    } else {
        cfg.friction
    };

    apply_friction(state, fric, cfg, dt);

    let (wish_dir, wish_speed) = compute_ground_wish_q3(state, input, cfg);

    // Authentic UrT 4.3.4 ground acceleration: scales to `sprint_ground_accelerate` (4.05 = 0.81 * 5.0)
    // whenever `wish_speed > cfg.run_speed` (both full/tapered sprint AND Q3 f32 wishspeed > 220.0).
    let accel = if is_slick {
        cfg.slick_accelerate
    } else if state.is_sprinting || (cfg.snap_velocity_q3 && wish_speed > cfg.run_speed) {
        cfg.sprint_ground_accelerate
    } else {
        cfg.ground_accelerate
    };

    accelerate(&mut state.vel, wish_dir, wish_speed, accel, dt);

    // Project velocity cleanly onto the ground plane while preserving speed
    let speed = state.vel.length();
    state.vel = clip_velocity(state.vel, state.ground_normal, cfg.overclip);
    let clipped_len = state.vel.length();
    if clipped_len > 1e-6 {
        state.vel = state.vel.mul(speed / clipped_len);
    }

    if state.vel.length_2d_sq() < 1e-6 {
        return;
    }

    step_slide_move(state, world, cfg, dt, false);
}

fn powerslide_move(
    state: &mut PlayerState,
    input: &PlayerInput,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
    dt: f32,
) {
    let is_slick = (state.ground_surface_flags & surface_flags::SLICK) != 0;

    if cfg.powerslide_linear_decel > 0.0 && !is_slick {
        // Exact UrT 4.3.4 powerslide friction: linear -150 QU/s^2 (-1.2/tick pre-snap -> -1/tick)
        // scaled uniformly across (vx, vy, vz) before 3D-speed-preserving slope projection.
        let speed_2d = state.vel.length_2d();
        if speed_2d > 1e-4 {
            let drop = cfg.powerslide_linear_decel * dt;
            let scale = (speed_2d - drop).max(0.0) / speed_2d;
            state.vel = state.vel.mul(scale);
        }
    } else {
        let fric = if is_slick {
            cfg.slick_friction * 0.5
        } else {
            cfg.powerslide_friction
        };
        apply_friction(state, fric, cfg, dt);
    }

    // Optional extra downhill slope gravity (0.0 in authentic UrT 4.3.4, where downhill boost comes purely from PM_ClipVelocity)
    if cfg.powerslide_slope_accel > 0.0 {
        let n = state.ground_normal;
        if n.z > 0.0 && n.z < 0.995 {
            let g = Vec3::new(0.0, 0.0, -cfg.gravity);
            let g_tan = g.sub(n.mul(g.dot(n)));
            let sliding_downhill = g_tan.length_2d() > 1.0 && state.vel.dot(g_tan) >= -15.0;
            let slope_mult = if sliding_downhill {
                cfg.powerslide_slope_accel
            } else {
                1.0
            };
            state.vel = state.vel.add(g_tan.mul(slope_mult * dt));
        }
    }

    // Optional gentle lateral steering while powersliding
    if cfg.powerslide_steer_accel > 0.0 {
        let (wish_dir, wish_scale) = compute_wish_dir(input);
        if wish_scale > 0.01 {
            let steer_wish_speed = cfg.crouch_speed * wish_scale;
            accelerate(&mut state.vel, wish_dir, steer_wish_speed, cfg.powerslide_steer_accel, dt);
        }
    }

    // Exact Q3/UrT 3D-speed-preserving projection onto ground_normal (converts falling energy into downhill slide speed!)
    let speed = state.vel.length();
    let n_dot = state.vel.dot(state.ground_normal);
    state.vel = state.vel.sub(state.ground_normal.mul(n_dot));
    let clipped_len = state.vel.length();
    if clipped_len > 1e-6 {
        state.vel = state.vel.mul(speed / clipped_len);
    }

    step_slide_move(state, world, cfg, dt, false);
}

fn air_move(
    state: &mut PlayerState,
    input: &PlayerInput,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
    dt: f32,
) {
    let (wish_dir, _) = compute_wish_dir(input);

    // Exact Quake III / UrT 4.3.4 `PM_CmdScale` in `PM_AirMove` (includes `upmove` from JUMP/CROUCH!)
    let f = input.forward.clamp(-1.0, 1.0);
    let r = input.right.clamp(-1.0, 1.0);
    let u = if input.has_button(buttons::JUMP) {
        1.0_f32
    } else if input.has_button(buttons::CROUCH) {
        -1.0_f32
    } else {
        0.0_f32
    };
    let max_c = f.abs().max(r.abs()).max(u.abs());
    let total = (f * f + r * r + u * u).sqrt();
    let horiz = (f * f + r * r).sqrt();
    let air_scale = if max_c > 1e-6 && total > 1e-6 {
        (max_c / total) * horiz
    } else {
        0.0
    };

    // Pure-forward sprint works in midair (340 QU/s); strafing uses run speed (220 QU/s)
    let base_air_speed = if state.is_sprinting {
        effective_sprint_speed(state, cfg)
    } else if !cfg.infinite_stamina && state.is_exhausted {
        cfg.exhausted_speed
    } else if state.is_crouched {
        cfg.crouch_speed
    } else if input.has_button(buttons::WALK) {
        cfg.walk_speed
    } else {
        cfg.run_speed
    };
    let wish_speed = base_air_speed * air_scale;

    accelerate(&mut state.vel, wish_dir, wish_speed, cfg.air_accelerate, dt);

    step_slide_move(state, world, cfg, dt, true);
}

/// Exact Quake III `PM_SlideMove`: sweeps player hull across up to 5 colliding planes per tick.
fn slide_move(
    state: &mut PlayerState,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
    dt: f32,
    gravity: bool,
) -> bool {
    let mut end_vel = state.vel;
    if gravity {
        end_vel.z -= cfg.gravity * dt;
        state.vel.z = (state.vel.z + end_vel.z) * 0.5;
        if state.on_ground {
            state.vel = clip_velocity(state.vel, state.ground_normal, cfg.overclip);
        }
    }

    let primal_vel = state.vel;
    let mut planes = [Vec3::ZERO; MAX_CLIP_PLANES];
    let mut num_planes = 0usize;

    if state.on_ground {
        planes[0] = state.ground_normal;
        num_planes = 1;
    }

    let vel_norm = state.vel.normalize_or_zero();
    if vel_norm.length_sq() > 0.0 && num_planes < MAX_CLIP_PLANES {
        planes[num_planes] = vel_norm;
        num_planes += 1;
    }

    let maxs = state.current_hull_maxs(cfg);
    let mut time_left = dt;
    let mut bumped = false;

    for _bump in 0..4 {
        let end = state.pos.add(state.vel.mul(time_left));
        let tr = world.box_trace(state.pos, end, cfg.hull_mins, maxs);

        if tr.all_solid {
            state.vel.z = 0.0;
            return true;
        }

        if tr.fraction > 0.0 {
            state.pos = tr.end_pos;
        }

        if tr.fraction == 1.0 {
            break;
        }

        bumped = true;
        time_left -= time_left * tr.fraction;

        if num_planes >= MAX_CLIP_PLANES {
            state.vel = Vec3::ZERO;
            return true;
        }

        // Deduplicate near-identical plane normals
        let mut duplicate = false;
        for plane in &planes[..num_planes] {
            if tr.plane_normal.dot(*plane) > 0.99 {
                state.vel = state.vel.add(tr.plane_normal);
                duplicate = true;
                break;
            }
        }
        if duplicate {
            continue;
        }

        planes[num_planes] = tr.plane_normal;
        num_planes += 1;

        // Clip velocity against all touched planes
        let mut found_valid = false;
        for i in 0..num_planes {
            let into = state.vel.dot(planes[i]);
            if into >= 0.1 {
                continue;
            }

            let mut clip_v = clip_velocity(state.vel, planes[i], cfg.overclip);
            let mut end_clip_v = clip_velocity(end_vel, planes[i], cfg.overclip);

            for j in 0..num_planes {
                if j == i || clip_v.dot(planes[j]) >= 0.1 {
                    continue;
                }
                clip_v = clip_velocity(clip_v, planes[j], cfg.overclip);
                end_clip_v = clip_velocity(end_clip_v, planes[j], cfg.overclip);

                if clip_v.dot(planes[i]) >= 0.0 {
                    continue;
                }

                // Slide along crease of two planes
                let dir = planes[i].cross(planes[j]).normalize_or_zero();
                let d = dir.dot(state.vel);
                clip_v = dir.mul(d);

                let d2 = dir.dot(end_vel);
                end_clip_v = dir.mul(d2);

                // Check third plane -> corner dead stop
                for k in 0..num_planes {
                    if k == i || k == j || clip_v.dot(planes[k]) >= 0.1 {
                        continue;
                    }
                    state.vel = Vec3::ZERO;
                    return true;
                }
            }

            state.vel = clip_v;
            end_vel = end_clip_v;
            found_valid = true;
            break;
        }

        if !found_valid {
            break;
        }
    }

    if gravity {
        state.vel = end_vel;
    }

    // Prevent tiny backward bounce in acute corners
    if !gravity && state.vel.dot(primal_vel) <= 0.0 {
        state.vel = Vec3::ZERO;
    }

    bumped
}

/// Exact Quake III `PM_StepSlideMove`: smoothly steps up stairs/curbs up to `cfg.step_size` (18 QU).
fn step_slide_move(
    state: &mut PlayerState,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
    dt: f32,
    gravity: bool,
) {
    let start_pos = state.pos;
    let start_vel = state.vel;

    if !slide_move(state, world, cfg, dt, gravity) {
        return; // Clean unblocked move
    }

    let maxs = state.current_hull_maxs(cfg);

    // Only attempt stair step-up if near walkable ground or moving upward slowly
    let down_check = world.box_trace(
        start_pos,
        Vec3::new(start_pos.x, start_pos.y, start_pos.z - cfg.step_size),
        cfg.hull_mins,
        maxs,
    );
    if state.vel.z > 0.0 && (down_check.fraction == 1.0 || down_check.plane_normal.z < cfg.min_walk_normal) {
        return;
    }

    let slide_pos = state.pos;
    let slide_vel = state.vel;

    // Step up from start_pos
    let up_target = Vec3::new(start_pos.x, start_pos.y, start_pos.z + cfg.step_size);
    let up_tr = world.box_trace(start_pos, up_target, cfg.hull_mins, maxs);
    if up_tr.all_solid {
        return;
    }
    let step_height = up_tr.end_pos.z - start_pos.z;

    state.pos = up_tr.end_pos;
    state.vel = start_vel;
    slide_move(state, world, cfg, dt, gravity);

    // Step back down onto the stair surface
    let down_target = Vec3::new(state.pos.x, state.pos.y, state.pos.z - step_height);
    let down_tr = world.box_trace(state.pos, down_target, cfg.hull_mins, maxs);
    if !down_tr.all_solid {
        state.pos = down_tr.end_pos;
    }
    if down_tr.fraction < 1.0 {
        state.vel = clip_velocity(state.vel, down_tr.plane_normal, cfg.overclip);
    }

    // Choose whichever move covered more horizontal distance
    let slide_dist = slide_pos.sub(start_pos).length_2d_sq();
    let step_dist = state.pos.sub(start_pos).length_2d_sq();
    if slide_dist >= step_dist {
        state.pos = slide_pos;
        state.vel = slide_vel;
    }
}

/// Computes live HUD telemetry: UPS speedometer, peak speed, and exact CGaz strafe-angle coach.
fn update_telemetry(state: &mut PlayerState, input: &PlayerInput, cfg: &PhysicsConfig, dt: f32) {
    let horiz = state.vel.length_2d();
    state.horizontal_speed = horiz;
    if horiz > state.peak_speed {
        state.peak_speed = horiz;
    }

    let (wish_dir, wish_scale) = compute_wish_dir(input);
    if !state.on_ground && wish_scale > 0.01 && horiz > 10.0 {
        let base_air_speed = if input.has_button(buttons::SPRINT) && (!state.is_exhausted || cfg.infinite_stamina) {
            cfg.sprint_speed
        } else {
            cfg.run_speed
        };
        let accel_delta = cfg.air_accelerate * dt * base_air_speed;
        let cos_opt = ((base_air_speed - accel_delta) / horiz).clamp(-1.0, 1.0);
        let opt_deg = cos_opt.acos().to_degrees();

        let vel_dir = state.vel.normalize_2d_or_zero();
        let cos_act = vel_dir.dot(wish_dir).clamp(-1.0, 1.0);
        let act_deg = cos_act.acos().to_degrees();

        // Efficiency = 1.0 when strafing at the exact optimal angle, dropping smoothly away from it
        let err = (act_deg - opt_deg).abs();
        let eff = if act_deg < opt_deg - 4.0 {
            // Inside dead-zone (zero speed gain when vel·wish >= wish_speed)
            (1.0 - (opt_deg - act_deg) / 25.0).clamp(0.0, 1.0)
        } else {
            (1.0 - err / 45.0).clamp(0.0, 1.0)
        };

        state.optimal_strafe_angle_deg = opt_deg;
        state.actual_strafe_angle_deg = act_deg;
        state.strafe_efficiency = eff;
    } else {
        state.optimal_strafe_angle_deg = 0.0;
        state.actual_strafe_angle_deg = 0.0;
        state.strafe_efficiency = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::build_calibration_arena;
    use crate::collision::ConvexBrush;

    fn flat_world() -> CollisionWorld {
        CollisionWorld::new(vec![ConvexBrush::from_box(
            1,
            Vec3::new(-4000.0, -4000.0, -64.0),
            Vec3::new(4000.0, 4000.0, 0.0),
            "concrete/floor_grid",
            surface_flags::NONE,
            Some("ground"),
        )])
    }

    #[test]
    fn exact_standing_sprint_speed_and_jump_height() {
        let cfg = PhysicsConfig::urt_jump_mode();
        let world = flat_world();
        let mut state = PlayerState::spawn(Vec3::new(0.0, 0.0, 24.125), 0.0, &cfg);

        // Sprint straight forward for 1.5s (188 ticks) -> exact UrT 4.3.4 125Hz ground fixed point = 329 QU/s
        let sprint_in = PlayerInput {
            forward: 1.0,
            buttons: buttons::SPRINT,
            ..Default::default()
        };
        for _ in 0..188 {
            pmove_step(&mut state, &sprint_in, &world, &cfg);
        }
        assert!(
            (state.horizontal_speed - 329.0).abs() < 0.5,
            "expected UrT 4.3.4 125Hz ground sprint speed 329.0 QU/s, got {}",
            state.horizontal_speed
        );

        // Standing jump and verify exact UrT 4.3.4 125Hz snapped apex rise = 48.528 QU
        let mut jump_state = PlayerState::spawn(Vec3::new(0.0, 0.0, 24.125), 0.0, &cfg);
        pmove_step(&mut jump_state, &PlayerInput::default(), &world, &cfg);
        let z0 = jump_state.pos.z;
        let mut max_z = z0;
        pmove_step(
            &mut jump_state,
            &PlayerInput {
                buttons: buttons::JUMP,
                ..Default::default()
            },
            &world,
            &cfg,
        );
        assert!(jump_state.just_jumped);

        for _ in 0..95 {
            pmove_step(&mut jump_state, &PlayerInput::default(), &world, &cfg);
            if jump_state.pos.z > max_z {
                max_z = jump_state.pos.z;
            }
        }
        let rise = max_z - z0;
        assert!(
            (rise - 48.528).abs() < 0.05,
            "expected UrT 4.3.4 125Hz jump apex rise 48.528 QU, got {rise:.4} QU"
        );
    }

    #[test]
    fn strafe_jumping_gains_authentic_quake_speed_past_sprint_cap() {
        let cfg = PhysicsConfig::urt_jump_mode();
        let world = flat_world();
        let mut state = PlayerState::spawn(Vec3::new(0.0, 0.0, 24.125), 0.0, &cfg);

        // Build sprint speed first (125Hz ground fixed point = 329.0 QU/s)
        for _ in 0..100 {
            let inp = PlayerInput {
                forward: 1.0,
                buttons: buttons::SPRINT,
                ..Default::default()
            };
            pmove_step(&mut state, &inp, &world, &cfg);
        }

        let start_speed = state.horizontal_speed;
        assert!((start_speed - 329.0).abs() < 0.5);
        let mut yaw = 0.0_f32;

        // Execute 3 chained optimal UrT 4.3.4 strafe-jumps (diagonal air wishspeed = run_speed 220 QU/s)
        for jump_idx in 0..3 {
            let strafe_sign = if jump_idx % 2 == 0 { 1.0_f32 } else { -1.0_f32 };
            let jump_in = PlayerInput {
                forward: 1.0,
                right: strafe_sign,
                yaw,
                buttons: buttons::SPRINT | buttons::JUMP,
                ..Default::default()
            };
            pmove_step(&mut state, &jump_in, &world, &cfg);

            // Air ticks: align yaw dynamically to optimal Q3/UrT strafe angle for wish_speed = 220
            for _ in 0..100 {
                let speed = state.vel.length_2d().max(1.0);
                let vel_angle = state.vel.y.atan2(state.vel.x);
                let wish_spd = cfg.run_speed;
                let accel_delta = cfg.air_accelerate * TICK_DT * wish_spd;
                let opt_offset = ((wish_spd - accel_delta) / speed).clamp(-1.0, 1.0).acos();
                let wish_target = vel_angle - strafe_sign * (opt_offset + 0.035);
                yaw = wish_target + strafe_sign * std::f32::consts::FRAC_PI_4;

                let air_in = PlayerInput {
                    forward: 1.0,
                    right: strafe_sign,
                    yaw,
                    buttons: buttons::SPRINT,
                    ..Default::default()
                };
                pmove_step(&mut state, &air_in, &world, &cfg);
                if state.on_ground {
                    break;
                }
            }
        }

        // Real UrT 4.3.4 3x strafe-jump achieves ~480-510 QU/s (measured ground truth: 510.55 QU/s)
        assert!(
            state.peak_speed > start_speed + 150.0,
            "3 chained UrT 4.3.4 strafe-jumps must exceed {} + 150 QU/s, got {:.1} QU/s",
            start_speed,
            state.peak_speed
        );
    }

    #[test]
    fn wall_jump_enforces_exact_three_jump_chain_limit() {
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

        let mut state = PlayerState::spawn(Vec3::new(0.0, 2.0, 24.125), 0.0, &cfg);
        pmove_step(&mut state, &PlayerInput::default(), &world, &cfg);
        pmove_step(
            &mut state,
            &PlayerInput {
                buttons: buttons::JUMP,
                ..Default::default()
            },
            &world,
            &cfg,
        );

        let mut wall_jumps = 0u8;
        for _attempt in 0..5 {
            // Release jump & wait until apex/descending (UrT 4.3.4 requires vel.z <= 0) and cooldown expires
            for _ in 0..60 {
                state.pos.y = 2.0;
                state.pos.z = state.pos.z.max(120.0);
                state.on_ground = false;
                pmove_step(&mut state, &PlayerInput::default(), &world, &cfg);
                if state.wall_jump_cooldown == 0 && state.vel.z <= 0.0 {
                    break;
                }
            }
            // Fresh jump press against wall while descending
            state.pos.y = 2.0;
            state.pos.z = state.pos.z.max(120.0);
            state.on_ground = false;
            pmove_step(
                &mut state,
                &PlayerInput {
                    buttons: buttons::JUMP,
                    ..Default::default()
                },
                &world,
                &cfg,
            );
            if state.just_wall_jumped {
                wall_jumps += 1;
            }
        }

        assert_eq!(wall_jumps, 3, "UrT wall-jump chain must cap strictly at 3");
        assert_eq!(state.wall_jumps_used, 3);
    }

    #[test]
    fn powerslide_triggers_at_speed_and_works_at_zero_stamina() {
        let cfg = PhysicsConfig::urt_authentic();
        let world = flat_world();
        let mut state = PlayerState::spawn(Vec3::new(0.0, 0.0, 24.125), 0.0, &cfg);
        pmove_step(&mut state, &PlayerInput::default(), &world, &cfg);

        // Give sprint-air velocity (340 QU/s) AND empty stamina (authentic UrT allows powersliding at 0 stamina!)
        state.vel = Vec3::new(340.0, 0.0, 0.0);
        state.stamina = 0.0;
        state.is_exhausted = true;

        let slide_in = PlayerInput {
            forward: 1.0,
            buttons: buttons::CROUCH,
            ..Default::default()
        };
        pmove_step(&mut state, &slide_in, &world, &cfg);
        assert_eq!(state.mode, MovementMode::Powersliding);
        assert!(state.is_crouched);
        assert_eq!(state.view_height, 20.0);

        // Real UrT 4.3.4 powerslide decays linearly at -150 QU/s^2 (-1 QU/s snapped per 8ms tick)
        // for ~40 ticks from 340 down to 300 QU/s!
        for _ in 0..31 {
            pmove_step(&mut state, &slide_in, &world, &cfg);
        }
        assert_eq!(state.mode, MovementMode::Powersliding);
        assert!(
            (state.horizontal_speed - 308.0).abs() <= 2.0,
            "UrT 4.3.4 powerslide from 340 should glide linearly to ~308 QU/s after 32 ticks, got {:.1} QU/s",
            state.horizontal_speed
        );
    }

    #[test]
    fn step_up_climbs_18_unit_stair_smoothly() {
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
                Vec3::new(64.0, -128.0, 0.0),
                Vec3::new(256.0, 128.0, 16.0),
                "concrete/stair",
                surface_flags::NONE,
                None,
            ),
        ]);

        let mut state = PlayerState::spawn(Vec3::new(0.0, 0.0, 24.03125), 0.0, &cfg);
        let run_in = PlayerInput {
            forward: 1.0,
            ..Default::default()
        };
        for _ in 0..100 {
            pmove_step(&mut state, &run_in, &world, &cfg);
        }
        assert!(
            state.pos.x > 100.0 && state.pos.z >= 39.5,
            "player should climb 16 QU stair cleanly, pos = {:?}",
            state.pos
        );
    }

    #[test]
    fn calibration_arena_builds_valid_bvh_and_spawn() {
        let arena = build_calibration_arena();
        let world = CollisionWorld::new(arena.brushes);
        let cfg = PhysicsConfig::urt_authentic();
        let mut state = PlayerState::spawn(arena.spawn_pos, arena.spawn_yaw, &cfg);
        for _ in 0..30 {
            pmove_step(&mut state, &PlayerInput::default(), &world, &cfg);
        }
        assert!(state.on_ground, "player must settle cleanly on calibration arena spawn");
    }

    #[test]
    fn wall_jumps_reset_cleanly_on_natural_landing_and_allow_fresh_three_chain() {
        let cfg = PhysicsConfig::urt_jump_mode();
        // Authentic 92 QU wide chimney (walls at y = -46 and y = +46; hull half-width = 15)
        let world = CollisionWorld::new(vec![
            ConvexBrush::from_box(
                1,
                Vec3::new(-2000.0, -500.0, -32.0),
                Vec3::new(2000.0, 500.0, 0.0),
                "concrete/floor_grid",
                surface_flags::NONE,
                None,
            ),
            ConvexBrush::from_box(
                2,
                Vec3::new(-2000.0, 46.0, 0.0),
                Vec3::new(2000.0, 78.0, 512.0),
                "metal/walljump_panel",
                surface_flags::NONE,
                None,
            ),
            ConvexBrush::from_box(
                3,
                Vec3::new(-2000.0, -78.0, 0.0),
                Vec3::new(2000.0, -46.0, 512.0),
                "metal/walljump_panel",
                surface_flags::NONE,
                None,
            ),
        ]);

        // Helper: jump from floor near +Y wall and execute a pure natural 3-wall-jump chain
        let run_three_chain = |state: &mut PlayerState| -> u8 {
            // Walk gently toward +Y wall so player starts right beside it, then jump
            let to_wall = PlayerInput {
                right: -1.0, // yaw=0 -> right=(0,-1,0), so right=-1 moves +Y
                ..Default::default()
            };
            for _ in 0..45 {
                pmove_step(state, &to_wall, &world, &cfg);
            }
            assert!(state.on_ground, "must start grounded before chain");

            // Ground jump off floor
            pmove_step(
                state,
                &PlayerInput {
                    right: -1.0,
                    buttons: buttons::JUMP,
                    ..Default::default()
                },
                &world,
                &cfg,
            );
            assert!(state.just_jumped);

            // Bounce naturally between +Y and -Y walls for up to 3 wall-jumps (zero state tampering!)
            let mut wj_count = 0u8;
            for tick in 0..220 {
                // Alternate tapping JUMP whenever airborne, cooldown == 0, and near either wall
                let near_wall = state.pos.y.abs() > 22.0;
                let press_jump =
                    !state.on_ground && state.wall_jump_cooldown == 0 && near_wall && (tick % 2 == 1);
                let inp = PlayerInput {
                    buttons: if press_jump { buttons::JUMP } else { buttons::NONE },
                    ..Default::default()
                };
                pmove_step(state, &inp, &world, &cfg);
                if state.just_wall_jumped {
                    wj_count += 1;
                    if wj_count == 3 {
                        break;
                    }
                }
            }
            wj_count
        };

        let mut state = PlayerState::spawn(Vec3::new(0.0, 20.0, 24.03125), 0.0, &cfg);
        let first_chain = run_three_chain(&mut state);
        assert_eq!(first_chain, 3, "first chimney climb must execute 3 wall-jumps");
        assert_eq!(state.wall_jumps_used, 3);
        assert!(!state.on_ground);

        // Fall naturally all the way to the floor via pmove_step (ZERO manual state tampering!)
        let mut saw_landing_speed = 0.0_f32;
        for _ in 0..300 {
            pmove_step(&mut state, &PlayerInput::default(), &world, &cfg);
            if state.just_landed_speed > 0.0 {
                saw_landing_speed = state.just_landed_speed;
            }
            if state.on_ground {
                break;
            }
        }
        assert!(state.on_ground, "player must land naturally on floor");
        assert!(
            saw_landing_speed > 100.0,
            "natural touchdown must populate just_landed_speed, got {saw_landing_speed:.1}"
        );
        assert!(!state.tracking_jump, "landing must finish jump distance tracking");

        // Stand on ground for 5 ticks and verify wall_jumps_used stays cleanly 0
        for _ in 0..5 {
            pmove_step(&mut state, &PlayerInput::default(), &world, &cfg);
            assert!(state.on_ground);
            assert_eq!(
                state.wall_jumps_used, 0,
                "wall_jumps_used must reset to 0 upon landing and while standing on ground"
            );
        }

        // Immediately execute 3 fresh wall-jumps again!
        let second_chain = run_three_chain(&mut state);
        assert_eq!(
            second_chain, 3,
            "after natural landing reset, player must immediately execute 3 fresh wall-jumps"
        );
        assert_eq!(state.wall_jumps_used, 3);
    }

    #[test]
    fn holding_space_auto_hops_cleanly_on_landing_without_friction_loss() {
        let cfg = PhysicsConfig::urt_jump_mode();
        assert!(cfg.auto_hop_on_hold);
        assert_eq!(cfg.jump_queue_ticks, 6);
        let world = flat_world();
        let mut state = PlayerState::spawn(Vec3::new(0.0, 0.0, 24.03125), 0.0, &cfg);

        // Build sprint speed cleanly first (UrT 4.3.4 125Hz ground fixed point = 329.0 QU/s)
        let sprint_in = PlayerInput {
            forward: 1.0,
            buttons: buttons::SPRINT,
            ..Default::default()
        };
        for _ in 0..140 {
            pmove_step(&mut state, &sprint_in, &world, &cfg);
        }
        let speed_before_hops = state.horizontal_speed;
        assert!(
            (speed_before_hops - 329.0).abs() < 0.5,
            "expected UrT 4.3.4 ground sprint speed 329.0, got {speed_before_hops}"
        );

        // Hold JUMP continuously across 2 full hops (zero release!)
        let hold_jump_in = PlayerInput {
            forward: 1.0,
            buttons: buttons::SPRINT | buttons::JUMP,
            ..Default::default()
        };
        let mut jump_count = 0u32;
        let mut takeoff_speeds = Vec::new();
        for _ in 0..220 {
            pmove_step(&mut state, &hold_jump_in, &world, &cfg);
            if state.just_jumped {
                jump_count += 1;
                takeoff_speeds.push(state.takeoff_speed);
                if jump_count == 3 {
                    break;
                }
            }
        }

        assert!(
            jump_count >= 3,
            "holding Space must continuously auto-hop across landings, got {jump_count} jumps"
        );
        for (i, &spd) in takeoff_speeds.iter().enumerate() {
            assert!(
                spd >= speed_before_hops - 1.0,
                "auto-hop #{i} must preserve horizontal speed with zero ground friction loss (expected >= {:.1}, got {:.1})",
                speed_before_hops - 1.0,
                spd
            );
        }
    }

    #[test]
    fn running_at_base_speed_and_holding_crouch_triggers_powerslide() {
        let cfg = PhysicsConfig::urt_jump_mode();
        // Real UrT 4.3.4 powerslide thresholds verified against `powerslide_flat.json`
        assert_eq!(cfg.powerslide_min_speed, 300.0);
        assert_eq!(cfg.powerslide_stop_speed, 300.0);
        assert_eq!(cfg.powerslide_linear_decel, 150.0);
        let world = flat_world();
        let mut state = PlayerState::spawn(Vec3::new(0.0, 0.0, 24.125), 0.0, &cfg);

        // 1. Sprint forward to UrT 4.3.4 125Hz ground speed (329 QU/s), then press & hold CROUCH -> Powersliding!
        let sprint_in = PlayerInput {
            forward: 1.0,
            buttons: buttons::SPRINT,
            ..Default::default()
        };
        for _ in 0..140 {
            pmove_step(&mut state, &sprint_in, &world, &cfg);
        }
        assert!(
            (state.horizontal_speed - 329.0).abs() < 0.5,
            "expected UrT 4.3.4 sprint speed 329.0 QU/s, got {:.1}",
            state.horizontal_speed
        );

        let slide_in = PlayerInput {
            forward: 1.0,
            buttons: buttons::SPRINT | buttons::CROUCH,
            ..Default::default()
        };
        pmove_step(&mut state, &slide_in, &world, &cfg);
        assert_eq!(
            state.mode,
            MovementMode::Powersliding,
            "holding crouch at >= 300 QU/s sprint speed must trigger Powersliding"
        );

        // Glide linearly at -1 QU/s per 8ms tick for 20 ticks (329 -> ~308 QU/s, still >= 300 QU/s)
        for _ in 0..20 {
            pmove_step(&mut state, &slide_in, &world, &cfg);
        }
        assert_eq!(state.mode, MovementMode::Powersliding);
        assert!(state.horizontal_speed >= cfg.powerslide_stop_speed);

        // 2. Authentic UrT 4.3.4 sprint-jump -> hold CROUCH in mid-air -> land at 340 QU/s into Powersliding!
        let mut air_state = PlayerState::spawn(Vec3::new(0.0, 0.0, 24.125), 0.0, &cfg);
        for _ in 0..140 {
            pmove_step(&mut air_state, &sprint_in, &world, &cfg);
        }
        pmove_step(
            &mut air_state,
            &PlayerInput {
                forward: 1.0,
                buttons: buttons::SPRINT | buttons::JUMP,
                ..Default::default()
            },
            &world,
            &cfg,
        );
        assert!(!air_state.on_ground);

        let mut triggered_slide_on_landing = false;
        let air_crouch_in = PlayerInput {
            forward: 1.0,
            buttons: buttons::SPRINT | buttons::CROUCH,
            ..Default::default()
        };
        for _ in 0..110 {
            pmove_step(&mut air_state, &air_crouch_in, &world, &cfg);
            if air_state.on_ground {
                assert!(air_state.is_crouched, "crouch should remain held on landing");
                if air_state.mode == MovementMode::Powersliding {
                    triggered_slide_on_landing = true;
                }
                break;
            }
        }
        assert!(
            triggered_slide_on_landing,
            "landing at >= 300 QU/s while holding CROUCH from mid-air must immediately trigger Powersliding (mode={:?}, speed={:.1})",
            air_state.mode,
            air_state.horizontal_speed
        );
    }

    #[test]
    fn urt_434_measured_ground_truth_constants_parity() {
        let cfg = PhysicsConfig::urt_authentic();
        let world = flat_world();

        // 1. Run straight -> 220.0 QU/s
        let mut st = PlayerState::spawn(Vec3::new(0.0, 0.0, 24.125), 0.0, &cfg);
        for _ in 0..150 {
            pmove_step(&mut st, &PlayerInput { forward: 1.0, ..Default::default() }, &world, &cfg);
        }
        assert_eq!(st.horizontal_speed, 220.0);
        assert_eq!(st.view_height, 38.0);

        // 2. Backpedal straight -> 220.0 QU/s (backpedal_scale = 1.0 in real UrT 4.3.4)
        let mut st = PlayerState::spawn(Vec3::new(0.0, 0.0, 24.125), 0.0, &cfg);
        for _ in 0..150 {
            pmove_step(&mut st, &PlayerInput { forward: -1.0, ..Default::default() }, &world, &cfg);
        }
        assert_eq!(st.horizontal_speed, 220.0);

        // 3. Quiet walk -> 111.0 QU/s
        let mut st = PlayerState::spawn(Vec3::new(0.0, 0.0, 24.125), 0.0, &cfg);
        for _ in 0..150 {
            pmove_step(
                &mut st,
                &PlayerInput { forward: 1.0, buttons: buttons::WALK, ..Default::default() },
                &world,
                &cfg,
            );
        }
        assert_eq!(st.horizontal_speed, 111.0);

        // 4. Crouch walk -> 99.0 QU/s, instant viewheight 20.0, initial -30.0 stamina deduction
        let mut st = PlayerState::spawn(Vec3::new(0.0, 0.0, 24.125), 0.0, &cfg);
        let stam0 = st.stamina;
        pmove_step(
            &mut st,
            &PlayerInput { forward: 1.0, buttons: buttons::CROUCH, ..Default::default() },
            &world,
            &cfg,
        );
        assert_eq!(st.view_height, 20.0);
        assert!(
            (stam0 - st.stamina - 30.0).abs() < 0.6,
            "crouch init should deduct ~30 stamina, lost {:.2}",
            stam0 - st.stamina
        );
        for _ in 0..149 {
            pmove_step(
                &mut st,
                &PlayerInput { forward: 1.0, buttons: buttons::CROUCH, ..Default::default() },
                &world,
                &cfg,
            );
        }
        assert_eq!(st.horizontal_speed, 99.0);

        // 5. Standing jump -> -36.0 stamina cost & exact 48.528 QU apex rise
        let mut st = PlayerState::spawn(Vec3::new(0.0, 0.0, 24.125), 0.0, &cfg);
        let z0 = st.pos.z;
        pmove_step(&mut st, &PlayerInput { buttons: buttons::JUMP, ..Default::default() }, &world, &cfg);
        assert!((300.0 - st.stamina - 36.0).abs() < 0.01);
        let mut max_z = st.pos.z;
        for _ in 0..95 {
            pmove_step(&mut st, &PlayerInput::default(), &world, &cfg);
            max_z = max_z.max(st.pos.z);
        }
        assert!((max_z - z0 - 48.528).abs() < 0.01);

        // 6. Exhausted movement -> 165.0 QU/s ground speed & exhausted jump halves horizontal speed + 0.75*270 rise (~27.15 QU)
        let mut st = PlayerState::spawn(Vec3::new(0.0, 0.0, 24.125), 0.0, &cfg);
        st.stamina = 0.0;
        st.is_exhausted = true;
        for _ in 0..150 {
            pmove_step(
                &mut st,
                &PlayerInput { forward: 1.0, buttons: buttons::SPRINT, ..Default::default() },
                &world,
                &cfg,
            );
        }
        assert_eq!(st.horizontal_speed, 165.0);
        let z_ex0 = st.pos.z;
        pmove_step(
            &mut st,
            &PlayerInput { forward: 1.0, buttons: buttons::SPRINT | buttons::JUMP, ..Default::default() },
            &world,
            &cfg,
        );
        assert!(st.just_jumped);
        assert!(
            st.horizontal_speed < 95.0,
            "exhausted jump must halve horizontal takeoff speed, got {:.1}",
            st.horizontal_speed
        );
        let mut max_z_ex = st.pos.z;
        for _ in 0..75 {
            pmove_step(&mut st, &PlayerInput::default(), &world, &cfg);
            max_z_ex = max_z_ex.max(st.pos.z);
        }
        assert!(
            (max_z_ex - z_ex0 - 27.1496).abs() < 0.05,
            "expected exhausted jump rise ~27.15 QU, got {:.4}",
            max_z_ex - z_ex0
        );
    }
}
