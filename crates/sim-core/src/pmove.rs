use crate::collision::CollisionWorld;
use crate::config::{PhysicsConfig, TICK_DT};
use crate::events::SimEvent;
use crate::input::{buttons, PlayerInput};
use crate::math::{angle_vectors, clip_velocity, flat_angle_vectors, Vec3};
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
    state.command_time_ms = state.command_time_ms.wrapping_add(8);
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
    if state.crouch_cooldown_ticks > 0 {
        state.crouch_cooldown_ticks -= 1;
    }
    if state.pm_time_ms > 0 {
        state.pm_time_ms = (state.pm_time_ms - 8).max(0);
    }
    if state.waterjump_time_ms > 0 {
        state.waterjump_time_ms = (state.waterjump_time_ms - 8).max(0);
    }

    // Exact Q3 `PMF_JUMP_HELD`: cleared whenever Jump is released; set ONLY when a jump
    // or wall-jump actually fires (NOT blindly on mid-air press!).
    let jump_pressed = input.has_button(buttons::JUMP);
    if !jump_pressed {
        state.jump_held = false;
    }
    let fresh_jump = jump_pressed && !state.jump_held;
    if fresh_jump {
        state.jump_queue_remaining = cfg.jump_queue_ticks.max(1);
    } else if state.jump_queue_remaining > 0 {
        state.jump_queue_remaining -= 1;
    }

    // 0. Authentic Q3 / UrT 4.3.4 `PM_SetWaterLevel` (zero-cost fast exit on dry worlds)
    set_water_level(state, world, cfg);
    if state.water_level >= 2 {
        state.wall_jumps_used = 0;
        state.last_wall_normal = Vec3::ZERO;
        state.wall_contact = false;
        state.wall_contact_normal = Vec3::ZERO;
        state.tracking_jump = false;
        if state.mode == MovementMode::Powersliding || state.mode == MovementMode::LedgeGrab {
            state.mode = MovementMode::Airborne;
        }
    }

    // 1. Handle active Ledge-Grab / Mantle climb state (authentic UrT 4.3.4)
    if state.mode == MovementMode::LedgeGrab {
        // Release cleanly at ledge top (feet within 10 QU of top -> pos.z >= ledge_top + 14.0)
        // or if player releases forward input.
        if state.pos.z >= state.ledge_target_z + 14.0 {
            state.mode = MovementMode::Airborne;
            // Delay = 2 so release tick stays standing (vh=38) and next tick forces crouch (vh=20, 200ms lock)
            state.force_crouch_delay = 2;
        } else if input.forward <= 0.01 {
            state.mode = MovementMode::Airborne;
        } else {
            step_ledge_grab(state, world, cfg, dt);
            if cfg.snap_velocity_q3 {
                state.vel = state.vel.snap_q3();
            }
            update_view_height(state, cfg, dt);
            update_telemetry(state, input, cfg, dt);
            return;
        }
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
    let was_ground_entity = state.has_ground_entity;
    let pre_land_vz = state.vel.z;
    ground_trace(state, world, cfg);

    let mut landed_this_tick = false;
    if state.on_ground {
        state.wall_jumps_used = 0;
        state.last_wall_normal = Vec3::ZERO;
        state.wall_contact = false;
        state.wall_contact_normal = Vec3::ZERO;
        if !was_on_ground {
            handle_landing(state, (-pre_land_vz).max(0.0), !was_ground_entity, cfg, events);
            landed_this_tick = true;
        }
    }

    // Apply post-mantle forced crouch (1 tick after releasing ledge climb, 0 stamina cost, 200ms lock)
    if state.force_crouch_delay > 0 {
        state.force_crouch_delay -= 1;
        if state.force_crouch_delay == 0 {
            state.is_crouched = true;
            state.crouch_cooldown_ticks = 25;
        }
    }

    // 3. Stance, crouch clearance, and Urban Terror Powerslide transitions
    update_duck_and_powerslide(state, input, world, cfg, landed_this_tick, events);

    // 4. Urban Terror Sprint intent (computed from pre-tick stamina before movement)
    update_sprint_intent(state, input, cfg);

    // 5. Check jump, wall-jump, or ledge-grab (only when not swimming or water-jumping)
    let mut jumped_this_tick = false;
    if state.water_level < 2 && state.waterjump_time_ms == 0 {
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
            } else if cfg.ledge_grab_enabled && try_start_ledge_grab(state, input, world, cfg, events)
            {
                step_ledge_grab(state, world, cfg, dt);
                if cfg.snap_velocity_q3 {
                    state.vel = state.vel.snap_q3();
                }
                update_view_height(state, cfg, dt);
                update_telemetry(state, input, cfg, dt);
                return;
            }
        }
    }

    // 6. Execute movement regime (WaterJump / Water / Powerslide / Walk / Air)
    let on_ground_before_move = state.on_ground;
    let vz_before_move = state.vel.z;
    let in_water_move = state.waterjump_time_ms > 0 || state.water_level >= 2;
    if state.waterjump_time_ms > 0 {
        water_jump_move(state, world, cfg, dt);
    } else if state.water_level >= 2 {
        if try_water_jump(state, input, world, cfg, events) {
            water_jump_move(state, world, cfg, dt);
        } else {
            water_move(state, input, world, cfg, dt);
        }
    } else if state.mode == MovementMode::Powersliding && state.on_ground && !jumped_this_tick {
        powerslide_move(state, input, world, cfg, dt);
    } else if state.on_ground && !jumped_this_tick {
        walk_move(state, input, world, cfg, dt);
    } else {
        air_move(state, input, world, cfg, dt);
    }

    // 7. Refresh water level & re-validate ground contact after displacement
    set_water_level(state, world, cfg);
    if state.water_level >= 2 {
        state.wall_jumps_used = 0;
        state.last_wall_normal = Vec3::ZERO;
        state.wall_contact = false;
        state.wall_contact_normal = Vec3::ZERO;
        state.tracking_jump = false;
    }
    if state.waterjump_time_ms > 0 && (state.vel.z < 0.0 || state.water_level == 0) {
        state.waterjump_time_ms = 0;
    }

    if !jumped_this_tick {
        let had_ground_entity_before = state.has_ground_entity;
        ground_trace(state, world, cfg);
        if state.on_ground {
            state.wall_jumps_used = 0;
            state.last_wall_normal = Vec3::ZERO;
            state.wall_contact = false;
            state.wall_contact_normal = Vec3::ZERO;
            if state.waterjump_time_ms > 0 {
                state.waterjump_time_ms = 0;
            }
            if !on_ground_before_move && !in_water_move && state.water_level < 2 {
                let impact_speed = (-(vz_before_move - cfg.gravity * dt * 0.5)).max(0.0);
                handle_landing(state, impact_speed, !had_ground_entity_before, cfg, events);
                // Allow landing straight into a powerslide when holding crouch at high speed
                update_duck_and_powerslide(state, input, world, cfg, true, events);
            }
        }
    }

    // Capture unsnapped 2D speed before Q3 `SnapVector` for exact UrT 4.3.4 sprint stamina drain
    let pre_snap_speed_2d = state.vel.length_2d();

    // Exact Quake III / UrT 4.3.4 integer velocity quantization (`SnapVector` at end of pmove)
    if cfg.snap_velocity_q3 {
        state.vel = state.vel.snap_q3();
    }

    // Update stamina drain/regen on grounded ticks using post-move velocity
    if on_ground_before_move && !jumped_this_tick && !in_water_move {
        update_stamina_post_move(state, input, cfg, dt, pre_snap_speed_2d);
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
        state.mode = if state.on_ground && state.water_level < 2 {
            MovementMode::Grounded
        } else {
            MovementMode::Airborne
        };
    }

    update_telemetry(state, input, cfg, dt);

    // Footstep cadence events (silent when walking, crouched, or swimming, matching authentic UrT)
    if state.on_ground
        && state.water_level < 2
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
    from_freefall: bool,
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

    // Splashing into deep water cleanly cancels fall damage & leg wounds.
    if state.water_level >= 2 {
        state.tracking_jump = false;
        return;
    }

    // Authentic Q3/UrT 4.3.4 `PM_CrashLand`: only executes when `groundEntityNum` was `ENTITYNUM_NONE`
    // (jumped or dropped > 64 QU). Sets `pm_time_ms = 250` (`PMF_TIME_LAND`) when `pm_delta > 7`,
    // and deals fall damage + `-3 * dmg` stamina + leg wound when `delta > 30`.
    let delta = impact_speed * impact_speed * 0.0001;
    if from_freefall {
        let pm_delta = if state.is_crouched { delta * 2.0 } else { delta };
        if pm_delta > 7.0 {
            state.pm_time_ms = 250;
        }

        if delta > 30.0
            && (state.ground_surface_flags & surface_flags::NO_DAMAGE) == 0
            && !cfg.infinite_stamina
        {
            let dmg = if delta > 45.0 {
                (delta * 1.70).floor()
            } else {
                (delta * 0.75).round()
            }
            .clamp(1.0, 100.0);
            state.health = (state.health - dmg).max(0.0);
            let max_stam = state.effective_max_stamina(cfg);
            state.stamina = (state.stamina - 3.0 * dmg).clamp(0.0, max_stam);
            if state.stamina <= cfg.stamina_exhausted_threshold {
                state.is_exhausted = true;
            }
            state.leg_wound = true;
            state.limp_ticks = state.limp_ticks.max(375);

            if delta > 45.0 {
                state.bleed_stacks = (state.bleed_stacks + 1).min(5);
            }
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

    if tr.fraction == 1.0 {
        // Exact UrT 4.3.4 `PM_GroundTraceMissed`: probe 64 QU down; only clear `has_ground_entity`
        // (`groundEntityNum = ENTITYNUM_NONE`) when drop > 64 QU so stepping off small ledges/ramps
        // skips `PM_CrashLand`.
        if state.has_ground_entity {
            let fall_end = Vec3::new(state.pos.x, state.pos.y, state.pos.z - 64.0);
            let fall_tr = world.box_trace(state.pos, fall_end, cfg.hull_mins, maxs);
            if fall_tr.fraction == 1.0 {
                state.has_ground_entity = false;
            }
        }
        state.has_ground_plane = false;
        state.on_ground = false;
        state.ground_normal = Vec3::ZERO;
        state.ground_surface_flags = surface_flags::NONE;
        return;
    }

    // Exact Q3 `PM_GroundTrace`: moving upward away from the touched plane leaves ground
    if state.vel.z > 0.0 && state.vel.dot(tr.plane_normal) > 10.0 {
        state.has_ground_entity = false;
        state.has_ground_plane = false;
        state.on_ground = false;
        state.ground_normal = Vec3::ZERO;
        state.ground_surface_flags = surface_flags::NONE;
        return;
    }

    if !tr.all_solid {
        state.has_ground_plane = true;
        state.ground_normal = tr.plane_normal;
        state.ground_surface_flags = tr.surface_flags;
        if tr.plane_normal.z >= cfg.min_walk_normal {
            state.on_ground = true;
            state.has_ground_entity = true;
            state.ground_material_id = tr.material_id;
        } else {
            // Steep non-walkable surface: `pml.groundPlane = true`, `pml.walking = false`
            state.on_ground = false;
            state.has_ground_entity = false;
        }
    } else {
        state.has_ground_plane = false;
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

    // While swimming (water_level >= 2), CROUCH dives downward without charging ground crouch stamina.
    if state.water_level >= 2 {
        if state.mode == MovementMode::Powersliding {
            state.mode = MovementMode::Airborne;
        }
        if !crouch_held && state.is_crouched {
            let tr = world.box_trace(state.pos, state.pos, cfg.hull_mins, cfg.stand_hull_maxs);
            if !tr.start_solid && !tr.all_solid {
                state.is_crouched = false;
            }
        }
        return;
    }

    if crouch_held {
        if !state.is_crouched {
            if !state.has_ground_entity {
                // Authentic UrT 4.3.4 `PM_CheckDuck`: checks `groundEntityNum == ENTITYNUM_NONE`.
                // True freefall/mid-air crouch is instant, FREE (0 stamina), and ignores ground cooldown.
                // Walking off a <= 64 QU ledge keeps `has_ground_entity = true` and still respects cooldown/cost!
                state.is_crouched = true;
            } else if state.crouch_cooldown_ticks == 0 {
                // Grounded (or sticky ground_entity) standing -> crouched: deduct 30.0 stamina & engage 200ms lock
                state.is_crouched = true;
                state.crouch_cooldown_ticks = 25;
                if !cfg.infinite_stamina && cfg.stamina_crouch_init_cost > 0.0 {
                    state.stamina = (state.stamina - cfg.stamina_crouch_init_cost).max(0.0);
                    if state.stamina <= cfg.stamina_exhausted_threshold {
                        state.is_exhausted = true;
                    }
                }
            }
        }

        // Authentic UrT 4.3.4 Powerslide: ONLY initiates on landing while crouched at >= 300 QU/s
        // (flat grounded crouch while sprinting decelerates normally and NEVER powerslides).
        // Works even at 0 stamina!
        if just_landed
            && state.on_ground
            && state.is_crouched
            && state.mode != MovementMode::Powersliding
            && horiz_speed >= cfg.powerslide_min_speed
        {
            state.mode = MovementMode::Powersliding;
            if (cfg.powerslide_entry_boost - 1.0).abs() > 1e-5 {
                state.vel.x *= cfg.powerslide_entry_boost;
                state.vel.y *= cfg.powerslide_entry_boost;
            }
            events.push(SimEvent::PowerslideStart);
        }
    } else {
        // Authentic UrT 4.3.4 `PM_CheckDuck`: uncrouching checks `groundEntityNum != ENTITYNUM_NONE`
        // (`state.has_ground_entity`) after touchdown tick, 200ms cooldown clear, and headroom clearance.
        if state.is_crouched
            && state.has_ground_entity
            && !just_landed
            && state.crouch_cooldown_ticks == 0
        {
            let tr = world.box_trace(state.pos, state.pos, cfg.hull_mins, cfg.stand_hull_maxs);
            if !tr.start_solid && !tr.all_solid {
                state.is_crouched = false;
                state.crouch_cooldown_ticks = 25;
                if state.mode == MovementMode::Powersliding {
                    state.mode = MovementMode::Grounded;
                }
            }
        }
    }

    // Exit powerslide if we slowed down below stop threshold, uncrouched, or left the ground
    if state.mode == MovementMode::Powersliding {
        if !state.on_ground {
            state.mode = MovementMode::Airborne;
        } else if horiz_speed < cfg.powerslide_stop_speed || !state.is_crouched {
            state.mode = MovementMode::Grounded;
        }
    }
}

fn update_sprint_intent(state: &mut PlayerState, input: &PlayerInput, cfg: &PhysicsConfig) {
    if state.water_level >= 2 {
        state.is_sprinting = false;
        return;
    }
    // Authentic UrT 4.3.4 sprint activates on pure forward input; on ground crouch blocks sprint,
    // while in mid-air sprint (340 QU/s air wishspeed) remains active even while crouched!
    let pure_forward = input.forward > 0.01 && input.right.abs() < 0.01;
    let can_sprint = cfg.infinite_stamina || !state.is_exhausted;
    let stance_ok = !state.is_crouched || !state.on_ground;
    state.is_sprinting = input.has_button(buttons::SPRINT)
        && !input.has_button(buttons::WALK)
        && stance_ok
        && pure_forward
        && can_sprint;
}

/// Exact Urban Terror 4.3.4 stamina drain & signed speed-dependent regeneration model.
/// Matches `qagame.qvm` raw integer (0..30000 = 0.00..300.00) stamina ticks.
fn update_stamina_post_move(
    state: &mut PlayerState,
    input: &PlayerInput,
    cfg: &PhysicsConfig,
    dt: f32,
    pre_snap_speed_2d: f32,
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

    let pure_forward = input.forward > 0.01 && input.right.abs() < 0.01;
    let sprint_held =
        input.has_button(buttons::SPRINT) && !input.has_button(buttons::WALK) && pure_forward;
    // Authentic UrT 4.3.4: holding sprint + pure forward above ~106 QU/s drains stamina
    // (including crouched powerslide or exhausted), while diagonal/backpedal/walk or <= 106 QU/s
    // uses the signed speed-dependent regen branch!
    if sprint_held && spd > 106.0 {
        let drain_raw = if state.is_sprinting && pre_snap_speed_2d >= cfg.run_speed + 1.0 {
            // Exact UrT 4.3.4 unsnapped drain above base run speed (220 QU/s):
            // floor((v_unsnapped - 220) * 62 * dt) + 1 raw units / 8ms
            ((pre_snap_speed_2d - cfg.run_speed) * 62.0 * dt).floor() + 1.0
        } else {
            // Sprint ramp-up (106..221), crouched sprint-held powerslide, or exhausted sprint-held: -34 raw/8ms
            34.0
        };
        let next_raw = ((state.stamina * 100.0).round() - drain_raw).max(0.0);
        state.stamina = next_raw / 100.0;
        if state.stamina <= cfg.stamina_exhausted_threshold {
            state.is_exhausted = true;
            state.stamina = 0.0;
        }
    } else {
        // Signed speed-dependent stamina delta: +48 raw/tick idle (60/s), crossing 0 at 1.2 * run_speed (264 QU/s),
        // and draining negatively when > 264 QU/s (e.g. powersliding without holding sprint).
        let cap_speed = cfg.run_speed * 1.2;
        let idle_raw = cfg.stamina_regen_idle * dt * 100.0; // 48.0 at 60/s, 8ms
        let delta_raw = (idle_raw * (1.0 - spd / cap_speed)).floor();
        let next_raw = ((state.stamina * 100.0).round() + delta_raw).clamp(0.0, max_stam * 100.0);
        state.stamina = next_raw / 100.0;
        if state.stamina > cfg.stamina_exhausted_threshold {
            state.is_exhausted = false;
        } else {
            state.is_exhausted = true;
        }
    }
}

fn perform_ground_jump(state: &mut PlayerState, cfg: &PhysicsConfig, events: &mut Vec<SimEvent>) {
    // Authentic UrT 4.3.4: deduct jump stamina (36.0) FIRST; if pre-jump stamina < 36.0
    // (post-deduction == 0) or already exhausted, apply exhausted jump penalty (0.5x horiz, 0.75x up).
    let exhausted = if cfg.infinite_stamina {
        false
    } else {
        let pre_stam = state.stamina;
        state.stamina = (pre_stam - cfg.stamina_jump_cost).max(0.0);
        let is_ex = pre_stam < cfg.stamina_jump_cost || state.is_exhausted;
        if state.stamina <= cfg.stamina_exhausted_threshold {
            state.is_exhausted = true;
        }
        is_ex
    };

    let jump_scale = if exhausted {
        cfg.exhausted_jump_scale
    } else {
        1.0
    };

    let ramp_bonus = if state.ground_normal.z > 0.0
        && state.ground_normal.z < 0.99
        && state.vel.z > 0.0
    {
        state.vel.z * cfg.ramp_jump_boost
    } else {
        0.0
    };

    // Record exact horizontal takeoff speed before leaving ground
    state.takeoff_speed = state.vel.length_2d();
    if exhausted {
        state.vel.x *= 0.5;
        state.vel.y *= 0.5;
    }
    state.vel.z = cfg.jump_velocity * jump_scale + ramp_bonus;
    state.on_ground = false;
    state.has_ground_plane = false;
    state.has_ground_entity = false;
    state.ground_normal = Vec3::ZERO;
    state.wall_contact = false;
    state.wall_contact_normal = Vec3::ZERO;
    state.mode = MovementMode::Airborne;
    state.jump_held = true;
    state.jump_queue_remaining = 0;
    state.just_jumped = true;

    // Begin jump distance measurement
    state.takeoff_pos = state.pos;
    state.tracking_jump = true;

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
    state.has_ground_entity = false;
    state.ladder_cooldown = 18;
    state.just_jumped = true;
    state.jump_held = true;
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
/// Uses exact `PM_SlideMove` wall-contact tracking (`state.wall_contact`, `state.wall_contact_normal`)
/// and exact 3-tier stamina gating (full / weak / exhausted-weak; never blocked at 0 stamina).
fn try_wall_jump(
    state: &mut PlayerState,
    input: &PlayerInput,
    _world: &CollisionWorld,
    cfg: &PhysicsConfig,
    events: &mut Vec<SimEvent>,
) -> bool {
    if state.wall_jumps_used >= cfg.wall_jump_max_chain || state.wall_jump_cooldown > 0 {
        return false;
    }
    if cfg.wall_jump_requires_vz_le_zero && state.vel.z > 0.0 {
        return false;
    }
    if !state.wall_contact || state.wall_contact_normal.length_2d_sq() < 0.5 {
        return false;
    }

    let (fwd, _) = flat_angle_vectors(input.yaw);
    let best_normal = state.wall_contact_normal;

    // Authentic UrT 4.3.4 3-tier wall-jump stamina gating:
    // - Infinite stamina or post-deduction stamina >= 15.0: Full WJ (push=200, up=270, horiz=1.0x)
    // - Pre-deduction stamina >= 15.0 but post < 15.0:      Weak WJ (push=100, up=170, horiz=1.0x)
    // - Pre-deduction stamina < 15.0 (including 0):         Exhausted Weak WJ (push=100, up=102.5, horiz=0.5x)
    let (horiz_mult, normal_push, up_vel) = if cfg.infinite_stamina {
        (1.0_f32, cfg.wall_jump_normal_push, cfg.wall_jump_up_velocity)
    } else {
        let pre_stam = state.stamina;
        let post_stam = (pre_stam - cfg.stamina_walljump_cost).max(0.0);
        state.stamina = post_stam;
        if post_stam <= cfg.stamina_exhausted_threshold {
            state.is_exhausted = true;
        }
        if pre_stam < 15.0 {
            (0.5_f32, 100.0_f32, 102.5_f32)
        } else if post_stam < 15.0 {
            (1.0_f32, 100.0_f32, 170.0_f32)
        } else {
            (1.0_f32, cfg.wall_jump_normal_push, cfg.wall_jump_up_velocity)
        }
    };

    // Preserve tangential velocity along the wall plane (halved only on exhausted-weak WJ)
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

    let final_horiz = tangential.mul(horiz_mult).add(push_dir.mul(normal_push));

    state.vel.x = final_horiz.x;
    state.vel.y = final_horiz.y;
    state.vel.z = up_vel;

    state.wall_jumps_used += 1;
    state.wall_jump_cooldown = cfg.wall_jump_cooldown_ticks;
    state.last_wall_normal = best_normal;
    state.wall_contact = false;
    state.wall_contact_normal = Vec3::ZERO;
    state.has_ground_entity = false;
    state.just_wall_jumped = true;
    state.jump_held = true;
    state.jump_queue_remaining = 0;

    events.push(SimEvent::WallJump {
        chain: state.wall_jumps_used,
    });

    true
}

/// Authentic Urban Terror 4.3.4 Ledge-Grab / Mantle detection:
/// Triggers ONLY when airborne, not crouched, pressing forward (`input.forward > 0`, jump NOT required),
/// descending (`vel.z <= 0`), in wall contact facing the ledge wall, and hands near ledge top
/// (`ledge_top - pos.z in [35.0, 56.0]` with crouched clearance on top).
fn try_start_ledge_grab(
    state: &mut PlayerState,
    input: &PlayerInput,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
    events: &mut Vec<SimEvent>,
) -> bool {
    if state.is_crouched || input.forward <= 0.01 || state.vel.z > 0.0 {
        return false;
    }
    if !state.wall_contact || state.wall_contact_normal.length_2d_sq() < 0.5 {
        return false;
    }

    let (fwd, _) = flat_angle_vectors(input.yaw);
    let wall_n = state.wall_contact_normal;
    if fwd.dot(wall_n) > -0.5 {
        return false;
    }

    let into_wall = wall_n.mul(-1.0);
    let maxs = state.current_hull_maxs(cfg);

    // Confirm flush wall contact directly ahead within `ledge_grab_probe_dist` (<= 2 QU)
    let wall_tr = world.box_trace(
        state.pos,
        state.pos.add(into_wall.mul(cfg.ledge_grab_probe_dist.max(2.0))),
        cfg.hull_mins,
        maxs,
    );
    if wall_tr.fraction >= 1.0 || wall_tr.plane_normal.z.abs() > 0.25 {
        return false;
    }

    // Probe downward onto the ledge surface ahead of the wall using crouched hull so we both
    // locate exact `ledge_top` and verify crouched headroom on top of the ledge.
    let top_xy = state.pos.add(into_wall.mul(cfg.ledge_grab_probe_dist.max(2.0) + 6.0));
    let probe_start = Vec3::new(top_xy.x, top_xy.y, state.pos.z + 56.0 - cfg.hull_mins.z);
    let probe_end = Vec3::new(top_xy.x, top_xy.y, state.pos.z + 30.0 - cfg.hull_mins.z);
    let top_tr = world.box_trace(probe_start, probe_end, cfg.hull_mins, cfg.crouch_hull_maxs);

    if top_tr.start_solid
        || top_tr.all_solid
        || top_tr.fraction >= 1.0
        || top_tr.plane_normal.z < cfg.min_walk_normal
    {
        return false;
    }

    let ledge_top = top_tr.end_pos.z + cfg.hull_mins.z; // exact floor Z of ledge surface
    let delta_z = ledge_top - state.pos.z;
    if !(35.0..=56.0).contains(&delta_z) {
        return false;
    }

    state.mode = MovementMode::LedgeGrab;
    state.ledge_target_z = ledge_top;
    state.ledge_forward = into_wall;
    state.vel = Vec3::ZERO;
    state.has_ground_entity = false;
    state.wall_contact = false;
    state.wall_contact_normal = Vec3::ZERO;
    events.push(SimEvent::LedgeGrab);
    true
}

/// Authentic UrT 4.3.4 vertical mantle climb:
/// Zeroes horizontal velocity, accelerates vertically with `PM_Accelerate(UP, 70.0, 10.0)`
/// and zero gravity (`0 -> 6 -> 12 -> ... -> 70.0 QU/s`) with 0 stamina cost.
fn step_ledge_grab(
    state: &mut PlayerState,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
    dt: f32,
) {
    state.vel.x = 0.0;
    state.vel.y = 0.0;
    accelerate(&mut state.vel, Vec3::UP, cfg.ledge_grab_climb_speed, 10.0, dt);
    slide_move(state, world, cfg, dt, false);
}

/// Universal Urban Terror 4.3.4 ground fatigue multiplier below 25% (`0.25 * max_stamina`) stamina:
/// linearly tapers both standing run (`165..220`) and sprint (`255..340`) from `0.75x` to `1.0x`.
#[inline]
fn effective_fatigue_mult(state: &PlayerState, cfg: &PhysicsConfig) -> f32 {
    if cfg.infinite_stamina || cfg.stamina_fatigue_taper_threshold <= 0.0 {
        return 1.0;
    }
    let threshold = if cfg.stamina_max > 0.0 {
        let ratio = cfg.stamina_fatigue_taper_threshold / cfg.stamina_max;
        state.effective_max_stamina(cfg) * ratio
    } else {
        cfg.stamina_fatigue_taper_threshold
    };
    if threshold <= 0.0 || state.stamina >= threshold {
        1.0
    } else {
        let frac = (state.stamina / threshold).clamp(0.0, 1.0);
        0.75 + 0.25 * frac
    }
}

/// Computes effective sprint wishspeed with authentic UrT 4.3.4 linear fatigue taper below 25% stamina.
#[inline]
fn effective_sprint_speed(state: &PlayerState, cfg: &PhysicsConfig) -> f32 {
    cfg.sprint_speed * effective_fatigue_mult(state, cfg)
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
        cfg.run_speed * effective_fatigue_mult(state, cfg)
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

    // Authentic UrT 4.3.4 leg-wound periodic limp (250ms cycle on commandTime % 500):
    // - Slow phase (commandTime % 500 < 250): overrides ground wishspeed to 0.60 * run_speed (132 QU/s)
    // - Fast phase (commandTime % 500 >= 250): caps standing speed to 0.75x (165) when hp < 25 else 0.80x (176),
    //   while crouched returns to normal crouch_speed (99 QU/s).
    if (state.leg_wound || state.limp_ticks > 0) && !cfg.infinite_stamina {
        let slow_phase = state.command_time_ms.rem_euclid(500) < 250;
        if slow_phase {
            base = cfg.run_speed * 0.60;
        } else if !state.is_crouched {
            let fast_scale = if state.health < 25.0 { 0.75 } else { 0.80 };
            base = base.min(cfg.run_speed * fast_scale);
        }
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

/// Exact Quake III `PM_Friction`: computes 2D speed when walking (ignoring slope Z)
/// and scales ALL 3 velocity axes (`vx, vy, vz`) uniformly.
fn apply_friction(state: &mut PlayerState, friction_coeff: f32, cfg: &PhysicsConfig, dt: f32) {
    let speed = if state.on_ground {
        state.vel.length_2d()
    } else {
        state.vel.length()
    };
    if speed < 1.0 {
        state.vel.x = 0.0;
        state.vel.y = 0.0;
        return;
    }
    let control = speed.max(cfg.stop_speed);
    let drop = control * friction_coeff * dt;
    let new_speed = (speed - drop).max(0.0);
    let scale = new_speed / speed;
    state.vel = state.vel.mul(scale);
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

/// Exact Quake III `AngleVectors` projected flat (Z=0) with signed 16-bit Q3 yaw/pitch
/// quantization and UrT 4.3.4's +2000 short (+10.986328125 deg) viewangles[PITCH] baseline.
/// Shared by both `walk_move`/`powerslide_move` and `air_move`.
fn q3_angle_vectors_flat(input: &PlayerInput, cfg: &PhysicsConfig) -> (Vec3, Vec3) {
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

    (Vec3::new(cp * cy, cp * sy, 0.0), Vec3::new(sy, -cy, 0.0))
}

#[inline]
fn q3_vector_normalize(v: Vec3) -> (Vec3, f32) {
    let len = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
    if len > 0.0 {
        let ilen = 1.0 / len;
        (Vec3::new(v.x * ilen, v.y * ilen, v.z * ilen), len)
    } else {
        (Vec3::ZERO, 0.0)
    }
}

/// Exact Quake III `AngleVectors` + slope `PM_ClipVelocity` + `VectorNormalize` + `PM_CmdScale`
/// ground wish-velocity builder used by `walk_move` and `powerslide_move`.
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
    // Exact Q3 `PM_WalkMove` + `PM_CmdScale`: `upmove` is ALWAYS -127 when crouch is held
    // (even when `BUTTON_WALKING` halves fmove/smove to +/-64!), while positive `upmove` (Jump)
    // does not reduce ground wishspeed.
    let umove = if input.has_button(buttons::CROUCH) {
        -127.0_f32
    } else {
        0.0_f32
    };
    let max_horiz = fmove.abs().max(smove.abs());
    if max_horiz < 1e-4 {
        return (Vec3::ZERO, 0.0);
    }
    let max_cmd = max_horiz.max(umove.abs());

    let (mut fwd, mut right) = q3_angle_vectors_flat(input, cfg);

    // Exact Q3 `PM_WalkMove`: project `pml.forward` and `pml.right` onto `ground_normal`
    // before normalizing (on flat ground normal=(0,0,1), backoff=0 -> bit-identical!).
    if state.on_ground && state.ground_normal.length_sq() > 0.5 && state.ground_normal.z < 0.9999 {
        fwd = clip_velocity(fwd, state.ground_normal, cfg.overclip);
        right = clip_velocity(right, state.ground_normal, cfg.overclip);
    }

    let (fwd, _) = q3_vector_normalize(fwd);
    let (right, _) = q3_vector_normalize(right);

    let wish_vel = Vec3::new(
        fwd.x * fmove + right.x * smove,
        fwd.y * fmove + right.y * smove,
        fwd.z * fmove + right.z * smove,
    );
    let (wish_dir, wlen) = q3_vector_normalize(wish_vel);
    if wlen <= 1e-6 {
        return (Vec3::ZERO, 0.0);
    }

    // Exact Q3/UrT `PM_WalkMove`: compute `PM_CmdScale` against uncrouched `ps->speed` first
    // (with universal `<25%` fatigue taper on standing run/sprint, NOT on WALK or crouch),
    // then apply stance / leg-wound caps AFTER `PM_CmdScale`!
    let mut ps_speed = if !cfg.infinite_stamina && state.is_exhausted {
        cfg.exhausted_speed
    } else if state.is_sprinting && !state.is_crouched {
        effective_sprint_speed(state, cfg)
    } else if input.has_button(buttons::WALK) || state.is_crouched {
        cfg.run_speed
    } else {
        cfg.run_speed * effective_fatigue_mult(state, cfg)
    };

    if input.forward < -0.01 && (cfg.backpedal_scale - 1.0).abs() > 1e-5 {
        let f = (-input.forward).clamp(0.0, 1.0);
        let r = input.right.abs().clamp(0.0, 1.0);
        let back_ratio = f / (f + r).max(1e-6);
        ps_speed *= 1.0 - (1.0 - cfg.backpedal_scale) * back_ratio;
    }
    ps_speed *= state.weapon_speed_mult.clamp(0.5, 1.25);
    if state.landing_slow_ticks > 0 {
        ps_speed *= 0.80;
    }

    let total = (fmove * fmove + smove * smove + umove * umove).sqrt();
    let scale = (ps_speed * max_cmd) / (127.0 * total);
    let mut wish_speed = wlen * scale;

    if (state.leg_wound || state.limp_ticks > 0) && !cfg.infinite_stamina {
        let slow_phase = state.command_time_ms.rem_euclid(500) < 250;
        if slow_phase {
            // Leg-wound slow phase clamps post-CmdScale wishspeed to 0.60 * run_speed (132 QU/s)
            // even while crouched (matches D10 & D11!).
            wish_speed = wish_speed.min(cfg.run_speed * 0.60);
        } else if state.is_crouched {
            wish_speed = wish_speed.min(cfg.crouch_speed * state.weapon_speed_mult.clamp(0.5, 1.25));
        } else {
            let fast_scale = if state.health < 25.0 { 0.75 } else { 0.80 };
            wish_speed = wish_speed.min(cfg.run_speed * fast_scale);
        }
    } else if state.is_crouched {
        let crouch_cap = target_wish_speed(state, input, cfg);
        wish_speed = wish_speed.min(crouch_cap);
    }
    (wish_dir, wish_speed)
}

/// Authentic Quake III / Urban Terror 4.3.4 `PM_SetWaterLevel`.
/// Classifies player submersion against `CollisionWorld::liquid_volumes()`:
/// - `0`: dry
/// - `1`: feet submerged (`origin.z + mins.z + 1`)
/// - `2`: waist submerged (`origin.z + mins.z + (view_height - mins.z) * 0.5`) — swimming active
/// - `3`: eyes submerged (`origin.z + view_height`)
fn set_water_level(state: &mut PlayerState, world: &CollisionWorld, cfg: &PhysicsConfig) {
    if world.liquid_volumes().is_empty() {
        state.water_level = 0;
        state.water_type = 0;
        return;
    }

    let feet_pt = Vec3::new(state.pos.x, state.pos.y, state.pos.z + cfg.hull_mins.z + 1.0);
    let Some(feet_kind) = world.point_contents(feet_pt) else {
        state.water_level = 0;
        state.water_type = 0;
        return;
    };

    let mut level = 1u8;
    let mut wtype = feet_kind.to_water_type();

    let sample1 = state.view_height - cfg.hull_mins.z;
    let sample2 = sample1 * 0.5;

    let waist_pt = Vec3::new(
        state.pos.x,
        state.pos.y,
        state.pos.z + cfg.hull_mins.z + sample2,
    );
    if let Some(waist_kind) = world.point_contents(waist_pt) {
        level = 2;
        wtype = wtype.max(waist_kind.to_water_type());

        let eye_pt = Vec3::new(
            state.pos.x,
            state.pos.y,
            state.pos.z + cfg.hull_mins.z + sample1,
        );
        if let Some(eye_kind) = world.point_contents(eye_pt) {
            level = 3;
            wtype = wtype.max(eye_kind.to_water_type());
        }
    }

    state.water_level = level;
    state.water_type = wtype;
}

/// Exact Quake III / UrT 4.3.4 3D water friction: `drop = speed * water_friction * water_level * dt`.
fn apply_water_friction(state: &mut PlayerState, cfg: &PhysicsConfig, dt: f32) {
    if state.water_level == 0 {
        return;
    }
    let speed = state.vel.length();
    if speed < 1.0 {
        state.vel = Vec3::ZERO;
        return;
    }
    let drop = speed * cfg.water_friction * (state.water_level as f32) * dt;
    let new_speed = (speed - drop).max(0.0);
    state.vel = state.vel.mul(new_speed / speed);
}

/// Authentic Quake III / UrT 4.3.4 `PM_CheckWaterJump`:
/// When swimming at the surface (`water_level == 2`) and pressing horizontally into a solid ledge
/// that has clear open air above it, launches the player up and forward onto the deck lip.
fn try_water_jump(
    state: &mut PlayerState,
    input: &PlayerInput,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
    events: &mut Vec<SimEvent>,
) -> bool {
    if state.water_level != 2 || state.waterjump_time_ms > 0 {
        return false;
    }
    let (wish_dir, wish_scale) = compute_wish_dir(input);
    if wish_scale < 0.1 {
        return false;
    }
    let flat_dir = wish_dir.normalize_2d_or_zero();
    if flat_dir.length_2d_sq() < 0.5 {
        return false;
    }

    // Check for a solid vertical wall directly ahead just above origin
    let low_start = Vec3::new(state.pos.x, state.pos.y, state.pos.z + 4.0);
    let low_end = low_start.add(flat_dir.mul(30.0));
    let low_tr = world.ray_trace(low_start, low_end);
    if low_tr.fraction >= 1.0
        || low_tr.plane_normal.z.abs() > 0.15
        || flat_dir.dot(low_tr.plane_normal) > -0.35
    {
        return false;
    }

    // Verify open space above the ledge (waist-to-eye clearance above surface)
    let high_start = Vec3::new(state.pos.x, state.pos.y, state.pos.z + 40.0);
    let high_end = high_start.add(flat_dir.mul(30.0));
    let high_tr = world.ray_trace(high_start, high_end);
    if high_tr.fraction < 1.0 || high_tr.start_solid {
        return false;
    }

    // Vault up and over the lip cleanly (matches real UrT 4.3.4: 200 QU/s forward, 350 QU/s up, 2000ms cap)
    state.vel.x = flat_dir.x * cfg.water_jump_forward_vel;
    state.vel.y = flat_dir.y * cfg.water_jump_forward_vel;
    state.vel.z = cfg.water_jump_up_vel;
    state.waterjump_time_ms = 2000;
    state.on_ground = false;
    state.has_ground_plane = false;
    state.has_ground_entity = false;
    state.ground_normal = Vec3::ZERO;
    state.mode = MovementMode::Airborne;
    state.jump_held = true;
    state.jump_queue_remaining = 0;
    state.just_jumped = true;
    events.push(SimEvent::Jump);
    true
}

/// Authentic Quake III / UrT 4.3.4 `PM_WaterJumpMove`:
/// Ballistic ledge-exit step that preserves horizontal launch velocity against the pool rim
/// (`waterjump_time_ms > 0`) until feet clear the lip and step cleanly onto dry ground.
fn water_jump_move(
    state: &mut PlayerState,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
    dt: f32,
) {
    step_slide_move(state, world, cfg, dt, true);
}

/// Authentic Quake III / Urban Terror 4.3.4 `PM_WaterMove`:
/// Full 3D pitch-directed swimming (`angle_vectors(yaw, pitch)`), vertical Space (+Z) / Crouch (-Z)
/// propulsion, gentle `-60 QU/s` idle sink, exact `water_friction = 1.0 * water_level`,
/// `water_accelerate = 4.0`, and `swim_scale = 0.50` (`110.0 QU/s` max swim speed).
fn water_move(
    state: &mut PlayerState,
    input: &PlayerInput,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
    dt: f32,
) {
    apply_water_friction(state, cfg, dt);

    let (fwd_3d, right_3d, _) = angle_vectors(input.yaw, state.pitch);
    let fmove = input.forward.clamp(-1.0, 1.0);
    let rmove = input.right.clamp(-1.0, 1.0);
    let umove = if input.has_button(buttons::JUMP) {
        1.0_f32
    } else if input.has_button(buttons::CROUCH) {
        -1.0_f32
    } else {
        0.0_f32
    };

    let max_swim_speed = cfg.run_speed * cfg.swim_scale;
    let has_input = fmove.abs() > 1e-4 || rmove.abs() > 1e-4 || umove.abs() > 1e-4;

    let (wish_dir, wish_speed) = if !has_input {
        // Authentic UrT 4.3.4 idle sink towards bottom (-60 QU/s)
        (Vec3::new(0.0, 0.0, -1.0), cfg.water_sink_speed)
    } else {
        let mut wish_vel = fwd_3d.mul(fmove).add(right_3d.mul(rmove));
        wish_vel.z += umove;
        let len = wish_vel.length();
        if len > 1e-6 {
            (wish_vel.mul(1.0 / len), max_swim_speed)
        } else {
            (Vec3::ZERO, 0.0)
        }
    };

    accelerate(&mut state.vel, wish_dir, wish_speed, cfg.water_accelerate, dt);

    // Slide smoothly along sloped pool bottoms without snagging
    if state.has_ground_plane && state.vel.dot(state.ground_normal) < 0.0 {
        let speed = state.vel.length();
        state.vel = clip_velocity(state.vel, state.ground_normal, cfg.overclip);
        let clipped_len = state.vel.length();
        if clipped_len > 1e-6 {
            state.vel = state.vel.mul(speed / clipped_len);
        }
    }

    step_slide_move(state, world, cfg, dt, false);
}

fn walk_move(
    state: &mut PlayerState,
    input: &PlayerInput,
    world: &CollisionWorld,
    cfg: &PhysicsConfig,
    dt: f32,
) {
    let is_slick = (state.ground_surface_flags & surface_flags::SLICK) != 0;
    let mut fric = if is_slick {
        cfg.slick_friction
    } else {
        cfg.friction
    };
    if state.water_level > 0 {
        fric += cfg.water_friction * (state.water_level as f32);
    }

    apply_friction(state, fric, cfg, dt);

    let (wish_dir, mut wish_speed) = compute_ground_wish_q3(state, input, cfg);
    if state.water_level > 0 {
        // Authentic Q3 / UrT 4.3.4 wading speed scale (`water_level == 1` -> 5/6 * 220 = 183.33 QU/s)
        let water_frac = (state.water_level as f32) / 3.0;
        let water_scale = 1.0 - (1.0 - cfg.swim_scale) * water_frac;
        wish_speed = wish_speed.min(cfg.run_speed * water_scale);
    }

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

    // If completely stationary horizontally after friction + accel, zero residual vertical
    // velocity instead of amplifying `overclip` (1.001) epsilon into a vertical pogo bounce.
    if state.vel.length_2d_sq() < 1e-6 {
        state.vel = Vec3::ZERO;
        return;
    }

    // Project velocity cleanly onto the ground plane while preserving speed
    let speed = state.vel.length();
    state.vel = clip_velocity(state.vel, state.ground_normal, cfg.overclip);
    let clipped_len = state.vel.length();
    if clipped_len > 1e-6 {
        state.vel = state.vel.mul(speed / clipped_len);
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

    // Authentic UrT 4.3.4 powerslide steering via standard Q3 `PM_Accelerate` (wish_speed=99, accel=5.0)
    if cfg.powerslide_steer_accel > 0.0 {
        let (wish_dir, wish_speed) = compute_ground_wish_q3(state, input, cfg);
        if wish_speed > 1e-4 {
            accelerate(&mut state.vel, wish_dir, wish_speed, cfg.powerslide_steer_accel, dt);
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
    if state.water_level > 0 {
        apply_water_friction(state, cfg, dt);
    }
    // Exact Quake III / UrT 4.3.4 `PM_AirMove` using quantized Q3 `AngleVectors` + `PM_CmdScale`
    let (fwd_raw, right_raw) = q3_angle_vectors_flat(input, cfg);
    let (fwd, _) = q3_vector_normalize(fwd_raw);
    let (right, _) = q3_vector_normalize(right_raw);

    let cmd_unit = if input.has_button(buttons::WALK) {
        64.0_f32
    } else {
        127.0_f32
    };
    let fmove = (input.forward.clamp(-1.0, 1.0) * cmd_unit).round();
    let smove = (input.right.clamp(-1.0, 1.0) * cmd_unit).round();
    let umove = if input.has_button(buttons::JUMP) {
        127.0_f32
    } else if input.has_button(buttons::CROUCH) {
        -127.0_f32
    } else {
        0.0_f32
    };

    let wish_vel = Vec3::new(
        fwd.x * fmove + right.x * smove,
        fwd.y * fmove + right.y * smove,
        0.0,
    );
    let (wish_dir, wlen) = q3_vector_normalize(wish_vel);

    let max_c = fmove.abs().max(smove.abs()).max(umove.abs());
    let total = (fmove * fmove + smove * smove + umove * umove).sqrt();

    // Authentic UrT 4.3.4 `PM_AirMove` speed rules:
    // - Pure-forward sprint uses full `sprint_speed` (340.0) with NO ground `<75` fatigue taper,
    //   and applies even on a crouch-jump takeoff tick (checked AFTER `perform_ground_jump`!)
    // - Mid-air crouch & exhaustion do NOT cap `air_move` below `run_speed` (220.0);
    //   crouched air scaling comes purely from `umove = -127` in `PM_CmdScale`!
    let pure_forward = input.forward > 0.01 && input.right.abs() < 0.01;
    let air_sprinting = input.has_button(buttons::SPRINT)
        && !input.has_button(buttons::WALK)
        && pure_forward
        && (cfg.infinite_stamina || !state.is_exhausted);
    let ps_speed = if air_sprinting {
        cfg.sprint_speed
    } else {
        cfg.run_speed
    };
    let scale = if max_c > 1e-4 && total > 1e-4 {
        (ps_speed * max_c) / (127.0 * total)
    } else {
        0.0
    };
    let wish_speed = wlen * scale;

    accelerate(&mut state.vel, wish_dir, wish_speed, cfg.air_accelerate, dt);

    // Exact Q3 `PM_AirMove`: if touching a steep non-walkable ground plane (`pml.groundPlane && !pml.walking`),
    // clip velocity onto the steep slope plane before `PM_StepSlideMove`.
    if state.has_ground_plane && !state.on_ground {
        state.vel = clip_velocity(state.vel, state.ground_normal, cfg.overclip);
    }

    // Clear airborne wall contact before this tick's `step_slide_move` records any fresh wall hit
    state.wall_contact = false;
    state.wall_contact_normal = Vec3::ZERO;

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
    let mut primal_vel = state.vel;
    let mut end_vel = state.vel;
    if gravity {
        end_vel.z -= cfg.gravity * dt;
        state.vel.z = (state.vel.z + end_vel.z) * 0.5;
        primal_vel.z = end_vel.z;
        if state.has_ground_plane {
            state.vel = clip_velocity(state.vel, state.ground_normal, cfg.overclip);
        }
    }
    let mut planes = [Vec3::ZERO; MAX_CLIP_PLANES];
    let mut num_planes = 0usize;

    if state.has_ground_plane {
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

        // Authentic UrT 4.3.4 wall-contact tracking (`PMF_WALLJUMP` / bit 2048):
        // Record the LAST vertical wall plane contacted during airborne `PM_SlideMove`.
        if gravity
            && tr.plane_normal.z.abs() < 0.25
            && (tr.surface_flags & surface_flags::NO_WALLJUMP) == 0
        {
            let wn = Vec3::new(tr.plane_normal.x, tr.plane_normal.y, 0.0).normalize_2d_or_zero();
            if wn.length_2d_sq() > 0.5 {
                state.wall_contact = true;
                state.wall_contact_normal = wn;
            }
        }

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

    // Exact Q3 `bg_slidemove.c` line 236: restore `primal_vel` (with `end_vel.z` when gravity)
    // during `pm_time` (`PMF_TIME_LAND` 250ms window after landing or `PMF_TIME_WATERJUMP`).
    if state.pm_time_ms > 0 || state.waterjump_time_ms > 0 {
        state.vel = primal_vel;
    } else if !gravity && state.vel.dot(primal_vel) <= 0.0 {
        // Prevent tiny backward bounce in acute corners
        state.vel = Vec3::ZERO;
    }

    bumped
}

/// Exact Urban Terror 4.3.4 `PM_StepSlideMove`: smoothly steps up stairs, curbs, and ledge tops
/// up to `cfg.step_size` (18 QU), including while rising in mid-air onto mantle/jump ledges.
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
    let slide_pos = state.pos;
    let slide_vel = state.vel;
    let slide_wc = state.wall_contact;
    let slide_wn = state.wall_contact_normal;

    // Step up from start_pos
    let up_target = Vec3::new(start_pos.x, start_pos.y, start_pos.z + cfg.step_size);
    let up_tr = world.box_trace(start_pos, up_target, cfg.hull_mins, maxs);
    if up_tr.all_solid {
        return;
    }
    let step_height = up_tr.end_pos.z - start_pos.z;

    state.pos = up_tr.end_pos;
    state.vel = start_vel;
    state.wall_contact = false;
    state.wall_contact_normal = Vec3::ZERO;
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
        state.wall_contact = slide_wc;
        state.wall_contact_normal = slide_wn;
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
            // Release jump & press into the +Y wall (`y=20`, flush at `y=4.875`) until descending
            // so authentic `PM_SlideMove` wall contact is established
            for _ in 0..60 {
                state.pos.y = 4.5;
                state.pos.z = state.pos.z.max(120.0);
                state.vel.y = 120.0;
                state.on_ground = false;
                pmove_step(
                    &mut state,
                    &PlayerInput {
                        right: -1.0,
                        ..Default::default()
                    },
                    &world,
                    &cfg,
                );
                if state.wall_jump_cooldown == 0 && state.vel.z <= 0.0 && state.wall_contact {
                    break;
                }
            }
            // Fresh jump press against wall while descending with active wall contact
            state.pos.z = state.pos.z.max(120.0);
            pmove_step(
                &mut state,
                &PlayerInput {
                    right: -1.0,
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

        // 1. Flat grounded crouch while sprinting at 340 QU/s must NEVER powerslide (authentic UrT 4.3.4!)
        state.vel = Vec3::new(340.0, 0.0, 0.0);
        let slide_in = PlayerInput {
            forward: 1.0,
            buttons: buttons::CROUCH,
            ..Default::default()
        };
        pmove_step(&mut state, &slide_in, &world, &cfg);
        assert_eq!(
            state.mode,
            MovementMode::Grounded,
            "flat grounded crouch must decelerate via normal friction and NEVER powerslide"
        );

        // 2. Crouch-landing from mid-air at 340 QU/s with 0 stamina MUST trigger Powersliding!
        // Start at z = 25.0 with vz = -200 so slide_move touches down cleanly on tick 1 at 340 QU/s.
        let mut air_slide = PlayerState::spawn(Vec3::new(0.0, 0.0, 25.0), 0.0, &cfg);
        air_slide.on_ground = false;
        air_slide.has_ground_entity = false;
        air_slide.is_crouched = true;
        air_slide.vel = Vec3::new(340.0, 0.0, -200.0);
        air_slide.stamina = 0.0;
        air_slide.is_exhausted = true;

        for _ in 0..10 {
            pmove_step(&mut air_slide, &slide_in, &world, &cfg);
            if air_slide.on_ground {
                break;
            }
        }
        assert_eq!(air_slide.mode, MovementMode::Powersliding);
        assert!(air_slide.is_crouched);
        assert_eq!(air_slide.view_height, 20.0);

        // Real UrT 4.3.4 powerslide decays linearly at -150 QU/s^2 (-1 QU/s snapped per 8ms tick)
        // for ~40 ticks from 340 down to 300 QU/s!
        for _ in 0..31 {
            pmove_step(&mut air_slide, &slide_in, &world, &cfg);
        }
        assert_eq!(air_slide.mode, MovementMode::Powersliding);
        assert!(
            (air_slide.horizontal_speed - 308.0).abs() <= 2.0,
            "UrT 4.3.4 powerslide from 340 should glide linearly to ~308 QU/s after 32 ticks, got {:.1} QU/s",
            air_slide.horizontal_speed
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
            let mut prev_pressed_jump = true;
            for _tick in 0..260 {
                // Steer gently toward the target wall (`wj_count` even -> +Y wall via right=-1,
                // odd -> -Y wall via right=+1) so `PM_SlideMove` establishes authentic wall contact
                let push_right = if wj_count % 2 == 0 { -1.0 } else { 1.0 };
                let ready = !state.on_ground
                    && state.wall_contact
                    && state.wall_jump_cooldown == 0
                    && state.vel.z <= 0.0;
                let press_jump = ready && !prev_pressed_jump;
                prev_pressed_jump = press_jump;
                let inp = PlayerInput {
                    right: push_right,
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
        // Authentic UrT 4.3.4 default (`PMF_JUMP_HELD`) disables auto-hop on hold
        assert!(!PhysicsConfig::urt_authentic().auto_hop_on_hold);
        assert_eq!(PhysicsConfig::urt_authentic().jump_queue_ticks, 0);

        // When explicitly enabled, auto-hop cleanly chains landings with zero friction loss
        let mut cfg = PhysicsConfig::urt_jump_mode();
        cfg.auto_hop_on_hold = true;
        cfg.jump_queue_ticks = 6;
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
            MovementMode::Grounded,
            "authentic UrT 4.3.4: flat grounded crouch while sprinting must NOT trigger Powersliding"
        );
        assert!(state.is_crouched);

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

    #[test]
    fn water_physics_thresholds_swim_3d_pitch_splash_and_water_jump_out() {
        use crate::collision::{LiquidKind, LiquidVolume};

        let cfg = PhysicsConfig::urt_authentic();
        // Pool: X=[-256..256], Y=[-256..256], Z=[-256..0] water.
        // Pool floor at Z=-256.
        // +X deck at X=[256..512], top Z=+16 (lip +16 QU above water surface Z=0).
        // -X deck at X=[-512..-256], top Z=0 (flush lip).
        let world = CollisionWorld::with_liquids(
            vec![
                ConvexBrush::from_box(
                    1,
                    Vec3::new(-512.0, -512.0, -320.0),
                    Vec3::new(512.0, 512.0, -256.0),
                    "concrete/floor_grid",
                    surface_flags::NONE,
                    None,
                ),
                ConvexBrush::from_box(
                    2,
                    Vec3::new(256.0, -256.0, -256.0),
                    Vec3::new(512.0, 256.0, 16.0),
                    "concrete/platform_clean",
                    surface_flags::NONE,
                    None,
                ),
                ConvexBrush::from_box(
                    3,
                    Vec3::new(-512.0, -256.0, -256.0),
                    Vec3::new(-256.0, 256.0, 0.0),
                    "concrete/platform_clean",
                    surface_flags::NONE,
                    None,
                ),
            ],
            vec![LiquidVolume::from_box(
                LiquidKind::Water,
                Vec3::new(-256.0, -256.0, -256.0),
                Vec3::new(256.0, 256.0, 0.0),
            )],
        );

        // 1. Waterlevel thresholds (dry=0, feet=1, waist=2, eyes=3)
        let mut st = PlayerState::spawn(Vec3::new(0.0, 0.0, 40.0), 0.0, &cfg);
        set_water_level(&mut st, &world, &cfg);
        assert_eq!((st.water_level, st.water_type), (0, 0));

        st.pos.z = 10.0; // feet=-13 (<0), waist=+17 (>0)
        set_water_level(&mut st, &world, &cfg);
        assert_eq!((st.water_level, st.water_type), (1, 1));

        st.pos.z = -12.0; // waist=-5 (<0), eyes=+26 (>0)
        set_water_level(&mut st, &world, &cfg);
        assert_eq!((st.water_level, st.water_type), (2, 1));

        st.pos.z = -60.0; // eyes=-22 (<0)
        set_water_level(&mut st, &world, &cfg);
        assert_eq!((st.water_level, st.water_type), (3, 1));

        // 2. Idle sink converges cleanly to exact UrT 4.3.4 -60.0 QU/s
        let mut sink_st = PlayerState::spawn(Vec3::new(0.0, 0.0, -100.0), 0.0, &cfg);
        for _ in 0..150 {
            pmove_step(&mut sink_st, &PlayerInput::default(), &world, &cfg);
        }
        assert_eq!(sink_st.water_level, 3);
        assert!(
            (sink_st.vel.z - (-60.0)).abs() <= 1.0,
            "idle water sink speed must be -60.0 QU/s, got {}",
            sink_st.vel.z
        );

        // 3. Swim straight UP (+Space -> +110.0 QU/s) and straight DOWN (+Crouch -> -110.0 QU/s, 0 stamina cost)
        let mut swim_st = PlayerState::spawn(Vec3::new(0.0, 0.0, -200.0), 0.0, &cfg);
        let up_in = PlayerInput {
            buttons: buttons::JUMP,
            ..Default::default()
        };
        for _ in 0..120 {
            pmove_step(&mut swim_st, &up_in, &world, &cfg);
        }
        assert!(
            (swim_st.vel.z - 110.0).abs() <= 1.0,
            "swim-up terminal speed must be 110.0 QU/s, got {}",
            swim_st.vel.z
        );
        assert_eq!(swim_st.stamina, cfg.stamina_max);

        let dn_in = PlayerInput {
            buttons: buttons::CROUCH,
            ..Default::default()
        };
        for _ in 0..140 {
            pmove_step(&mut swim_st, &dn_in, &world, &cfg);
        }
        assert!(
            (swim_st.vel.z - (-110.0)).abs() <= 1.0,
            "swim-down terminal speed must be -110.0 QU/s, got {}",
            swim_st.vel.z
        );
        assert_eq!(swim_st.stamina, cfg.stamina_max, "swimming down must not charge crouch stamina");

        // 4. 3D pitch-directed swimming (looking up +45° climbs, looking down -45° dives)
        let mut pitch_st = PlayerState::spawn(Vec3::new(-100.0, 0.0, -140.0), 0.0, &cfg);
        let z_before_up = pitch_st.pos.z;
        for _ in 0..80 {
            pmove_step(
                &mut pitch_st,
                &PlayerInput {
                    forward: 1.0,
                    yaw: 0.0,
                    pitch: std::f32::consts::FRAC_PI_4,
                    ..Default::default()
                },
                &world,
                &cfg,
            );
        }
        assert!(
            pitch_st.pos.z > z_before_up + 30.0 && pitch_st.vel.z > 65.0 && pitch_st.vel.x > 65.0,
            "looking up +45° while holding W must swim up-forward, pos={:?} vel={:?}",
            pitch_st.pos,
            pitch_st.vel
        );

        let z_before_dn = pitch_st.pos.z;
        for _ in 0..110 {
            pmove_step(
                &mut pitch_st,
                &PlayerInput {
                    forward: 1.0,
                    yaw: 0.0,
                    pitch: -std::f32::consts::FRAC_PI_4,
                    ..Default::default()
                },
                &world,
                &cfg,
            );
        }
        assert!(
            pitch_st.pos.z < z_before_dn - 30.0 && pitch_st.vel.z < -65.0,
            "looking down -45° while holding W must swim down-forward, pos={:?} vel={:?}",
            pitch_st.pos,
            pitch_st.vel
        );

        // 5. High-speed splash into water cancels fall damage and resets wall_jumps_used
        let mut splash_st = PlayerState::spawn(Vec3::new(0.0, 0.0, 120.0), 0.0, &cfg);
        splash_st.vel = Vec3::new(0.0, 0.0, -900.0);
        splash_st.wall_jumps_used = 3;
        for _ in 0..160 {
            pmove_step(&mut splash_st, &PlayerInput::default(), &world, &cfg);
        }
        assert_eq!(splash_st.health, 100.0, "splashing into water must deal 0 fall damage");
        assert_eq!(splash_st.bleed_stacks, 0);
        assert_eq!(splash_st.wall_jumps_used, 0, "entering water must reset wall_jumps_used");
        assert!(splash_st.vel.z > -150.0, "water friction must damp high fall velocity");

        // 6. PM_CheckWaterJump vaults player cleanly onto +16 QU ledge at X=256
        let mut wj_st = PlayerState::spawn(Vec3::new(220.0, 0.0, -35.0), 0.0, &cfg);
        let swim_out_in = PlayerInput {
            forward: 1.0,
            yaw: 0.0,
            buttons: buttons::JUMP,
            ..Default::default()
        };
        let mut climbed_onto_deck = false;
        for _ in 0..220 {
            pmove_step(&mut wj_st, &swim_out_in, &world, &cfg);
            if wj_st.pos.x > 265.0 && wj_st.pos.z >= 39.0 && wj_st.water_level == 0 {
                climbed_onto_deck = true;
                break;
            }
        }
        assert!(
            climbed_onto_deck,
            "PM_CheckWaterJump must vault player onto +16 QU ledge at X=256, pos={:?} vel={:?} wl={}",
            wj_st.pos,
            wj_st.vel,
            wj_st.water_level
        );
    }
}
