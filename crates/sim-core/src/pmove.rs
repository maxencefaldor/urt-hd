use crate::collision::CollisionWorld;
use crate::config::{PhysicsConfig, TICK_DT};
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

    // 2. Ground trace & landing detection
    let was_on_ground = state.on_ground;
    let pre_land_vz = state.vel.z;
    ground_trace(state, world, cfg);

    if state.on_ground && !was_on_ground {
        // Touched down on walkable floor
        state.wall_jumps_used = 0;
        state.last_wall_normal = Vec3::ZERO;
        state.just_landed_speed = -pre_land_vz;

        if state.tracking_jump {
            let delta = state.pos.sub(state.takeoff_pos);
            let horiz_dist = delta.length_2d();
            if horiz_dist > 16.0 {
                state.last_jump_distance = horiz_dist;
            }
            state.tracking_jump = false;
        }
    }

    // 3. Stance, crouch clearance, and Urban Terror Powerslide transitions
    update_duck_and_powerslide(state, input, world, cfg, !was_on_ground && state.on_ground);

    // 4. Urban Terror Stamina & Sprint rules
    update_stamina_and_sprint(state, input, cfg, dt);

    // 5. Check jump, wall-jump, or ledge-grab
    let mut jumped_this_tick = false;
    if state.on_ground {
        if state.jump_queue_remaining > 0 {
            perform_ground_jump(state, cfg);
            jumped_this_tick = true;
        }
    } else {
        // Airborne: check UrT 3-chain wall-jump on fresh jump press
        if fresh_jump && try_wall_jump(state, input, world, cfg) {
            jumped_this_tick = true;
        } else if cfg.ledge_grab_enabled && try_start_ledge_grab(state, input, world, cfg) {
            update_telemetry(state, input, cfg, dt);
            return;
        }
    }

    // 6. Execute movement regime (Powerslide / Walk / Air)
    if state.mode == MovementMode::Powersliding && state.on_ground && !jumped_this_tick {
        powerslide_move(state, input, world, cfg, dt);
    } else if state.on_ground && !jumped_this_tick {
        walk_move(state, input, world, cfg, dt);
    } else {
        air_move(state, input, world, cfg, dt);
    }

    // 7. Re-validate ground contact after displacement
    if !jumped_this_tick {
        ground_trace(state, world, cfg);
    }

    // Optional legacy Quake III integer velocity snap
    if cfg.snap_velocity_q3 {
        state.vel = state.vel.snap_q3();
    }

    // Smooth view height interpolation (authentic crisp crouch/slide camera transition)
    let target_vh = if state.is_crouched || state.mode == MovementMode::Powersliding {
        cfg.crouch_view_height
    } else {
        cfg.stand_view_height
    };
    state.view_height += (target_vh - state.view_height) * (18.0 * dt).min(1.0);

    // Update mode label & live telemetry
    if state.mode != MovementMode::Powersliding && state.mode != MovementMode::LedgeGrab {
        state.mode = if state.on_ground {
            MovementMode::Grounded
        } else {
            MovementMode::Airborne
        };
    }

    update_telemetry(state, input, cfg, dt);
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
) {
    let crouch_held = input.has_button(buttons::CROUCH);
    let horiz_speed = state.vel.length_2d();

    if crouch_held {
        let was_crouched = state.is_crouched;
        state.is_crouched = true;

        // Trigger UrT Powerslide when:
        // (a) Pressing crouch while grounded at sprint/strafe speed, OR
        // (b) Landing on the floor while already holding crouch at high speed!
        // Note: Authentic UrT lets you initiate/sustain powerslides even at 0 stamina!
        if state.on_ground
            && state.mode != MovementMode::Powersliding
            && horiz_speed >= cfg.powerslide_min_speed
            && (!was_crouched || just_landed)
        {
            state.mode = MovementMode::Powersliding;
            state.vel.x *= cfg.powerslide_entry_boost;
            state.vel.y *= cfg.powerslide_entry_boost;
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

fn update_stamina_and_sprint(
    state: &mut PlayerState,
    input: &PlayerInput,
    cfg: &PhysicsConfig,
    dt: f32,
) {
    let max_stam = state.effective_max_stamina(cfg);
    if cfg.infinite_stamina {
        state.stamina = max_stam;
        state.is_exhausted = false;
        let wants_sprint = input.has_button(buttons::SPRINT)
            && !input.has_button(buttons::WALK)
            && !state.is_crouched
            && (input.forward.abs() > 0.01 || input.right.abs() > 0.01);
        state.is_sprinting = wants_sprint;
        return;
    }

    let moving = input.forward.abs() > 0.01 || input.right.abs() > 0.01;
    let wants_sprint = input.has_button(buttons::SPRINT)
        && !input.has_button(buttons::WALK)
        && !state.is_crouched
        && moving
        && !state.is_exhausted;

    state.is_sprinting = wants_sprint;

    if state.mode == MovementMode::Powersliding {
        state.stamina = (state.stamina - cfg.stamina_slide_drain * dt).max(0.0);
    } else if state.is_sprinting && state.on_ground {
        state.stamina = (state.stamina - cfg.stamina_sprint_drain * dt).max(0.0);
    } else if state.on_ground {
        let regen = if !moving {
            cfg.stamina_regen_idle
        } else if input.has_button(buttons::WALK) || state.is_crouched {
            cfg.stamina_regen_walk
        } else {
            cfg.stamina_regen_run
        };
        state.stamina = (state.stamina + regen * dt).min(max_stam);
    }

    // Hysteresis on exhaustion so sprint doesn't flicker rapidly at threshold
    if state.stamina <= 1.0 {
        state.is_exhausted = true;
    } else if state.stamina >= cfg.stamina_exhausted_threshold {
        state.is_exhausted = false;
    }
}

fn perform_ground_jump(state: &mut PlayerState, cfg: &PhysicsConfig) {
    let jump_scale = if !cfg.infinite_stamina && state.is_exhausted {
        cfg.exhausted_jump_scale
    } else {
        1.0
    };

    state.vel.z = cfg.jump_velocity * jump_scale;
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
        if state.stamina <= 1.0 {
            state.is_exhausted = true;
        }
    }
}

/// Authentic Urban Terror 3-chain Wall-Jump solver.
fn try_wall_jump(
    state: &mut PlayerState,
    input: &PlayerInput,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
) -> bool {
    if state.wall_jumps_used >= cfg.wall_jump_max_chain || state.wall_jump_cooldown > 0 {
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

    // Compute UrT exit vector:
    // 1. Preserve tangential velocity along the wall plane (rewards strafe-jumping into walls!)
    // 2. Apply strong outward push along wall normal
    // 3. Blend subtle directional control from where the player is facing (key UrT trick-jump feel)
    let horiz_vel = Vec3::new(state.vel.x, state.vel.y, 0.0);
    let into_wall = horiz_vel.dot(best_normal);
    let tangential = if into_wall < 0.0 {
        horiz_vel.sub(best_normal.mul(into_wall))
    } else {
        horiz_vel
    };

    // Look component projected away from wall so looking into a wall bounces outward cleanly
    let mut look_away = fwd;
    let look_dot = look_away.dot(best_normal);
    if look_dot < 0.0 {
        look_away = look_away.sub(best_normal.mul(2.0 * look_dot));
    }
    look_away = look_away.normalize_2d_or_zero();

    let push_dir = best_normal
        .mul(1.0 - cfg.wall_jump_look_influence)
        .add(look_away.mul(cfg.wall_jump_look_influence))
        .normalize_2d_or_zero();

    let boosted_horiz = tangential.add(push_dir.mul(cfg.wall_jump_normal_push));
    // Ensure a crisp minimum kick speed away from the wall even from near-standstill
    let min_kick = cfg.wall_jump_normal_push;
    let final_horiz = if boosted_horiz.length_2d() < min_kick {
        push_dir.mul(min_kick)
    } else {
        boosted_horiz
    };

    state.vel.x = final_horiz.x;
    state.vel.y = final_horiz.y;
    state.vel.z = cfg.wall_jump_up_velocity.max(state.vel.z + cfg.wall_jump_up_velocity * 0.65);

    state.wall_jumps_used += 1;
    state.wall_jump_cooldown = cfg.wall_jump_cooldown_ticks;
    state.last_wall_normal = best_normal;
    state.just_wall_jumped = true;
    state.jump_queue_remaining = 0;

    if !cfg.infinite_stamina {
        state.stamina = (state.stamina - cfg.stamina_walljump_cost).max(0.0);
        if state.stamina <= 1.0 {
            state.is_exhausted = true;
        }
    }

    true
}

/// Urban Terror Ledge-Grab / Mantle detection:
/// Triggered when airborne, pressing forward into a waist-level ledge whose top has clear room.
fn try_start_ledge_grab(
    state: &mut PlayerState,
    input: &PlayerInput,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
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

fn target_wish_speed(state: &PlayerState, input: &PlayerInput, cfg: &PhysicsConfig) -> f32 {
    if !cfg.infinite_stamina && state.is_exhausted {
        return if state.is_crouched {
            cfg.crouch_speed * 0.85
        } else {
            cfg.exhausted_speed
        };
    }
    if state.is_crouched {
        cfg.crouch_speed
    } else if input.has_button(buttons::WALK) {
        cfg.walk_speed
    } else if state.is_sprinting {
        cfg.sprint_speed
    } else {
        cfg.run_speed
    }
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
    let accel = if is_slick {
        cfg.slick_accelerate
    } else {
        cfg.ground_accelerate
    };

    apply_friction(state, fric, cfg, dt);

    let (wish_dir, wish_scale) = compute_wish_dir(input);
    let wish_speed = target_wish_speed(state, input, cfg) * wish_scale;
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
    let fric = if is_slick {
        cfg.slick_friction * 0.5
    } else {
        cfg.powerslide_friction
    };
    apply_friction(state, fric, cfg, dt);

    // Subtle steering authority while powersliding (doesn't add free speed beyond current velocity)
    let (wish_dir, wish_scale) = compute_wish_dir(input);
    if wish_scale > 0.01 {
        let steer_wish_speed = cfg.crouch_speed * wish_scale;
        accelerate(&mut state.vel, wish_dir, steer_wish_speed, cfg.powerslide_steer_accel, dt);
    }

    // Keep pinned to slopes
    let speed = state.vel.length();
    state.vel = clip_velocity(state.vel, state.ground_normal, cfg.overclip);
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
    let (wish_dir, wish_scale) = compute_wish_dir(input);
    // In UrT, holding Sprint in midair gives sprint wishspeed for maximum strafe acceleration
    let base_air_speed = if input.has_button(buttons::SPRINT) && (!state.is_exhausted || cfg.infinite_stamina) {
        cfg.sprint_speed
    } else if !cfg.infinite_stamina && state.is_exhausted {
        cfg.exhausted_speed
    } else {
        cfg.run_speed
    };
    let wish_speed = base_air_speed * wish_scale;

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
        let mut state = PlayerState::spawn(Vec3::new(0.0, 0.0, 24.03125), 0.0, &cfg);

        // Sprint straight forward for 1.5s (188 ticks)
        let sprint_in = PlayerInput {
            forward: 1.0,
            buttons: buttons::SPRINT,
            ..Default::default()
        };
        for _ in 0..188 {
            pmove_step(&mut state, &sprint_in, &world, &cfg);
        }
        assert!(
            (state.horizontal_speed - cfg.sprint_speed).abs() < 2.0,
            "expected sprint speed ~{}, got {}",
            cfg.sprint_speed,
            state.horizontal_speed
        );

        // Jump and verify apex height: h = v0^2 / (2g) = 270^2 / 1600 = 45.5625 QU
        let mut max_z = state.pos.z;
        let jump_in = PlayerInput {
            forward: 1.0,
            buttons: buttons::SPRINT | buttons::JUMP,
            ..Default::default()
        };
        pmove_step(&mut state, &jump_in, &world, &cfg);
        assert!(state.just_jumped);

        let air_in = PlayerInput {
            forward: 1.0,
            buttons: buttons::SPRINT,
            ..Default::default()
        };
        for _ in 0..95 {
            pmove_step(&mut state, &air_in, &world, &cfg);
            if state.pos.z > max_z {
                max_z = state.pos.z;
            }
        }
        let rise = max_z - 24.03125;
        assert!(
            (rise - 45.56).abs() < 2.0,
            "expected Q3/UrT jump height ~45.56 QU, got {rise:.2} QU"
        );
    }

    #[test]
    fn strafe_jumping_gains_authentic_quake_speed_past_sprint_cap() {
        let cfg = PhysicsConfig::urt_jump_mode();
        let world = flat_world();
        let mut state = PlayerState::spawn(Vec3::new(0.0, 0.0, 24.03125), 0.0, &cfg);

        // Build sprint speed first
        for _ in 0..100 {
            let inp = PlayerInput {
                forward: 1.0,
                buttons: buttons::SPRINT,
                ..Default::default()
            };
            pmove_step(&mut state, &inp, &world, &cfg);
        }

        let start_speed = state.horizontal_speed;
        let mut yaw = 0.0_f32;

        // Execute 3 chained optimal strafe-jumps
        for jump_idx in 0..3 {
            let strafe_sign = if jump_idx % 2 == 0 { 1.0_f32 } else { -1.0_f32 };
            // Press jump on ground
            let jump_in = PlayerInput {
                forward: 1.0,
                right: strafe_sign,
                yaw,
                buttons: buttons::SPRINT | buttons::JUMP,
                ..Default::default()
            };
            pmove_step(&mut state, &jump_in, &world, &cfg);

            // Air ticks: align yaw dynamically to optimal strafe angle
            for _ in 0..100 {
                let speed = state.vel.length_2d().max(1.0);
                let vel_angle = state.vel.y.atan2(state.vel.x);
                let accel_delta = cfg.air_accelerate * TICK_DT * cfg.sprint_speed;
                let opt_offset = ((cfg.sprint_speed - accel_delta) / speed).clamp(-1.0, 1.0).acos();
                // Pressing forward + right produces wish_dir at yaw - 45 deg (for right=+1)
                // We want wish_angle = vel_angle - strafe_sign * opt_offset
                let wish_target = vel_angle - strafe_sign * (opt_offset + 0.01);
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

        assert!(
            state.peak_speed > start_speed + 200.0,
            "3 chained strafe-jumps must exceed {} + 200 QU/s, got {:.1} QU/s",
            start_speed,
            state.peak_speed
        );
    }

    #[test]
    fn wall_jump_enforces_exact_three_jump_chain_limit() {
        let cfg = PhysicsConfig::urt_jump_mode();
        // Chimney with two vertical walls at y = -40 and y = +40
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

        let mut state = PlayerState::spawn(Vec3::new(0.0, 2.0, 24.03125), 0.0, &cfg);
        // Settle on ground then jump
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
            // Release jump & wait out cooldown while keeping hull near wall
            for _ in 0..cfg.wall_jump_cooldown_ticks + 2 {
                state.pos.y = 2.0; // Within 3 QU of wall at y=20 (hull maxs.y = 15)
                state.pos.z = state.pos.z.max(80.0);
                state.on_ground = false;
                pmove_step(&mut state, &PlayerInput::default(), &world, &cfg);
            }
            // Fresh jump press against wall
            state.pos.y = 2.0;
            state.pos.z = state.pos.z.max(80.0);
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
        let mut state = PlayerState::spawn(Vec3::new(0.0, 0.0, 24.03125), 0.0, &cfg);
        pmove_step(&mut state, &PlayerInput::default(), &world, &cfg);

        // Give sprint velocity AND empty stamina (authentic UrT allows powersliding at 0 stamina!)
        state.vel = Vec3::new(300.0, 0.0, 0.0);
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

        // Verify low-friction glide sustains > 180 QU/s after 250ms (31 ticks)
        for _ in 0..31 {
            pmove_step(&mut state, &slide_in, &world, &cfg);
        }
        assert!(
            state.horizontal_speed > 180.0,
            "powerslide should retain momentum smoothly, got {:.1} QU/s",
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
}
