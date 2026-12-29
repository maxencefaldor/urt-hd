import { createSignal, type Component } from "solid-js";
import { BUTTONS, type InputController } from "../input.js";

interface TouchControlsProps {
  input: InputController;
  onCyclePack: () => void;
}

const STICK_RADIUS = 52;

/**
 * Responsive mobile touch FPS controls:
 *  - Right half of viewport: direct 1:1 swipe-to-look touch surface
 *  - Bottom-left: smooth virtual movement thumbstick (outer ring auto-engages Sprint!)
 *  - Bottom-right: Jump / 3× Wall-Jump, Powerslide / Crouch, Sprint toggle, and Pack Swap
 */
export const TouchControls: Component<TouchControlsProps> = (props) => {
  const [knobX, setKnobX] = createSignal(0);
  const [knobY, setKnobY] = createSignal(0);
  const [sprintLocked, setSprintLocked] = createSignal(false);
  const [crouchHeld, setCrouchHeld] = createSignal(false);

  let stickPointerId: number | null = null;
  let stickOriginX = 0;
  let stickOriginY = 0;

  let lookPointerId: number | null = null;
  let lastLookX = 0;
  let lastLookY = 0;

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

    // Pushing forward past 85% outer ring auto-sprints cleanly on mobile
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

  return (
    <>
      {/* Fullscreen touch look layer behind controls (captures right-side look drags) */}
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

      {/* Left virtual thumbstick */}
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
        <span class="touch-stick-hint">MOVE / SPRINT</span>
      </div>

      {/* Right thumb action cluster */}
      <div class="touch-actions">
        <div class="touch-actions-row">
          <button
            class={sprintLocked() ? "touch-btn small active" : "touch-btn small"}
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
            class="touch-btn small"
            onPointerDown={(e) => {
              e.stopPropagation();
              props.onCyclePack();
            }}
          >
            PACK
          </button>
        </div>

        <div class="touch-actions-row">
          <button
            class={crouchHeld() ? "touch-btn slide active" : "touch-btn slide"}
            onPointerDown={(e) => {
              e.stopPropagation();
              setCrouchHeld(true);
              props.input.setTouchButton(BUTTONS.CROUCH, true);
            }}
            onPointerUp={(e) => {
              e.stopPropagation();
              setCrouchHeld(false);
              props.input.setTouchButton(BUTTONS.CROUCH, false);
            }}
            onPointerCancel={() => {
              setCrouchHeld(false);
              props.input.setTouchButton(BUTTONS.CROUCH, false);
            }}
            onPointerLeave={() => {
              setCrouchHeld(false);
              props.input.setTouchButton(BUTTONS.CROUCH, false);
            }}
          >
            SLIDE
          </button>

          <button
            class="touch-btn jump"
            onPointerDown={(e) => {
              e.stopPropagation();
              props.input.triggerTouchJumpPulse();
            }}
          >
            JUMP
          </button>
        </div>
      </div>
    </>
  );
};
