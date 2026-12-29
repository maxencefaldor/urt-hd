import { createSignal, Show, type Component } from "solid-js";
import type { HudTelemetry } from "../gameLoop.js";
import { BUTTONS, type InputController } from "../input.js";

interface TouchControlsProps {
  input: InputController;
  hud: HudTelemetry;
  onOpenArmory: () => void;
  onToggleGodMode: () => void;
  onToggleNoclip: () => void;
  onCyclePack: () => void;
  onToggleAds: () => void;
  onReload: () => void;
  onThrowGrenade: () => void;
  onBandage: () => void;
  onSelectSlot: (slot: number) => void;
}

const STICK_RADIUS = 50;

/**
 * Responsive mobile combat, movement & sandbox exploration touch controls:
 *  - Right/center viewport: 1:1 drag-to-look touch surface
 *  - Bottom-left: quick Weapons Armory (`WEP`), Next Slot (`NEXT`), `GOD`, `FLY` + virtual thumbstick
 *  - Bottom-right: FIRE (hold), JUMP/UP (tap or hold), SLIDE/DOWN (hold), SCOPE, RELOAD, GREN & BANDAGE
 */
export const TouchControls: Component<TouchControlsProps> = (props) => {
  const [knobX, setKnobX] = createSignal(0);
  const [knobY, setKnobY] = createSignal(0);
  const [sprintLocked, setSprintLocked] = createSignal(false);
  const [crouchHeld, setCrouchHeld] = createSignal(false);
  const [jumpHeld, setJumpHeld] = createSignal(false);
  const [fireHeld, setFireHeld] = createSignal(false);

  let stickPointerId: number | null = null;
  let stickOriginX = 0;
  let stickOriginY = 0;

  let lookPointerId: number | null = null;
  let lastLookX = 0;
  let lastLookY = 0;

  const needsBandage = () =>
    !props.hud.godMode &&
    (props.hud.bleedStacks > 0 || props.hud.limpTicks > 0 || props.hud.health < 75);

  const cycleWeaponSlot = () => {
    const slots = props.hud.slots;
    if (!slots.length) return;
    const curIdx = slots.findIndex((s) => s.slot === props.hud.activeSlot);
    const next = slots[(curIdx + 1) % slots.length];
    if (next) props.onSelectSlot(next.slot);
  };

  const updateStick = (clientX: number, clientY: number) => {
    const dx = clientX - stickOriginX;
    const dy = clientY - stickOriginY;
    const dist = Math.hypot(dx, dy);
    const clamped = Math.min(dist, STICK_RADIUS);
    const angle = Math.atan2(dy, dx);
    const nx = dist > 1 ? Math.cos(angle) * clamped : 0;
    const ny = dist > 1 ? Math.sin(angle) * clamped : 0;

    setKnobX(nx);
    setKnobY(ny);

    const right = nx / STICK_RADIUS;
    const forward = -ny / STICK_RADIUS;
    props.input.setTouchMove(forward, right);

    // Pushing forward past 85% outer ring auto-sprints cleanly on mobile (2x speed in Free-Fly!)
    const autoSprint = forward > 0.82 && clamped / STICK_RADIUS > 0.85;
    props.input.setTouchButton(BUTTONS.SPRINT, sprintLocked() || autoSprint);
  };

  const resetStick = () => {
    stickPointerId = null;
    setKnobX(0);
    setKnobY(0);
    props.input.setTouchMove(0, 0);
    props.input.setTouchButton(BUTTONS.SPRINT, sprintLocked());
  };

  const releaseFire = () => {
    setFireHeld(false);
    props.input.setTouchButton(BUTTONS.FIRE, false);
  };

  const releaseCrouch = () => {
    setCrouchHeld(false);
    props.input.setTouchButton(BUTTONS.CROUCH, false);
  };

  const releaseJump = () => {
    setJumpHeld(false);
    props.input.setTouchButton(BUTTONS.JUMP, false);
  };

  return (
    <>
      {/* Fullscreen touch look layer behind controls */}
      <div
        class="touch-look-zone"
        onPointerDown={(e) => {
          if (lookPointerId !== null) return;
          lookPointerId = e.pointerId;
          lastLookX = e.clientX;
          lastLookY = e.clientY;
          e.currentTarget.setPointerCapture(e.pointerId);
        }}
        onPointerMove={(e) => {
          if (e.pointerId !== lookPointerId) return;
          const dx = e.clientX - lastLookX;
          const dy = e.clientY - lastLookY;
          lastLookX = e.clientX;
          lastLookY = e.clientY;
          props.input.applyTouchLookDelta(dx, dy);
        }}
        onPointerUp={(e) => {
          if (e.pointerId === lookPointerId) lookPointerId = null;
        }}
        onPointerCancel={(e) => {
          if (e.pointerId === lookPointerId) lookPointerId = null;
        }}
      />

      {/* Bottom-left movement cluster: quick Weapons / Next / God / Fly strip + thumbstick */}
      <div class="touch-left-cluster">
        <div class="touch-left-utils">
          <button
            class="touch-btn mini wep-open"
            onPointerDown={(e) => {
              e.stopPropagation();
              props.onOpenArmory();
            }}
          >
            WEP
          </button>
          <button
            class="touch-btn mini"
            onPointerDown={(e) => {
              e.stopPropagation();
              cycleWeaponSlot();
            }}
          >
            NEXT
          </button>
          <button
            class={props.hud.godMode ? "touch-btn mini god-active" : "touch-btn mini"}
            onPointerDown={(e) => {
              e.stopPropagation();
              props.onToggleGodMode();
            }}
          >
            GOD
          </button>
          <button
            class={props.hud.noclip ? "touch-btn mini fly-active" : "touch-btn mini"}
            onPointerDown={(e) => {
              e.stopPropagation();
              props.onToggleNoclip();
            }}
          >
            FLY
          </button>
        </div>

        <div class="touch-left-utils">
          <button
            class={sprintLocked() ? "touch-btn mini active" : "touch-btn mini"}
            onPointerDown={(e) => {
              e.stopPropagation();
              const next = !sprintLocked();
              setSprintLocked(next);
              props.input.setTouchButton(BUTTONS.SPRINT, next);
            }}
          >
            SPRINT
          </button>
          <button
            class="touch-btn mini"
            onPointerDown={(e) => {
              e.stopPropagation();
              props.onCyclePack();
            }}
          >
            PACK
          </button>
        </div>

        <div
          class="touch-stick-base"
          onPointerDown={(e) => {
            e.stopPropagation();
            if (stickPointerId !== null) return;
            const rect = e.currentTarget.getBoundingClientRect();
            stickPointerId = e.pointerId;
            stickOriginX = rect.left + rect.width / 2;
            stickOriginY = rect.top + rect.height / 2;
            e.currentTarget.setPointerCapture(e.pointerId);
            updateStick(e.clientX, e.clientY);
          }}
          onPointerMove={(e) => {
            if (e.pointerId !== stickPointerId) return;
            updateStick(e.clientX, e.clientY);
          }}
          onPointerUp={(e) => {
            if (e.pointerId === stickPointerId) resetStick();
          }}
          onPointerCancel={(e) => {
            if (e.pointerId === stickPointerId) resetStick();
          }}
        >
          <div
            class="touch-stick-knob"
            style={{
              transform: `translate(${knobX()}px, ${knobY()}px)`,
            }}
          />
          <span class="touch-stick-hint">
            {props.hud.noclip ? "FLY / 2× BOOST" : "MOVE / SPRINT"}
          </span>
        </div>
      </div>

      {/* Bottom-right tactical combat & movement thumb cluster */}
      <div class="touch-actions">
        <div class="touch-actions-row">
          <Show when={needsBandage()}>
            <button
              class={props.hud.isBandaging ? "touch-btn small bandage active" : "touch-btn small bandage"}
              onPointerDown={(e) => {
                e.stopPropagation();
                props.onBandage();
              }}
            >
              BANDAGE
            </button>
          </Show>
          <button
            class={props.hud.adsStage > 0 ? "touch-btn small active" : "touch-btn small"}
            onPointerDown={(e) => {
              e.stopPropagation();
              props.onToggleAds();
            }}
          >
            {props.hud.activeWeaponId === "knife" ? "THROW" : "SCOPE"}
          </button>
          <button
            class={props.hud.isReloading ? "touch-btn small active" : "touch-btn small"}
            onPointerDown={(e) => {
              e.stopPropagation();
              props.onReload();
            }}
          >
            RELOAD
          </button>
          <button
            class="touch-btn small"
            onPointerDown={(e) => {
              e.stopPropagation();
              props.onThrowGrenade();
            }}
          >
            GREN
          </button>
        </div>

        <div class="touch-actions-row primary-row">
          <button
            class={crouchHeld() ? "touch-btn slide active" : "touch-btn slide"}
            onPointerDown={(e) => {
              e.stopPropagation();
              setCrouchHeld(true);
              props.input.setTouchButton(BUTTONS.CROUCH, true);
              e.currentTarget.setPointerCapture(e.pointerId);
            }}
            onPointerUp={(e) => {
              e.stopPropagation();
              releaseCrouch();
            }}
            onPointerCancel={releaseCrouch}
          >
            {props.hud.noclip ? "DN ↓" : "SLIDE"}
          </button>

          <button
            class={jumpHeld() ? "touch-btn jump active" : "touch-btn jump"}
            onPointerDown={(e) => {
              e.stopPropagation();
              setJumpHeld(true);
              props.input.triggerTouchJumpPulse();
              props.input.setTouchButton(BUTTONS.JUMP, true);
              e.currentTarget.setPointerCapture(e.pointerId);
            }}
            onPointerUp={(e) => {
              e.stopPropagation();
              releaseJump();
            }}
            onPointerCancel={releaseJump}
          >
            {props.hud.noclip ? "UP ↑" : "JUMP"}
          </button>

          <button
            class={fireHeld() ? "touch-btn fire active" : "touch-btn fire"}
            onPointerDown={(e) => {
              e.stopPropagation();
              setFireHeld(true);
              props.input.setTouchButton(BUTTONS.FIRE, true);
              e.currentTarget.setPointerCapture(e.pointerId);
            }}
            onPointerUp={(e) => {
              e.stopPropagation();
              releaseFire();
            }}
            onPointerCancel={releaseFire}
          >
            FIRE
          </button>
        </div>
      </div>
    </>
  );
};
