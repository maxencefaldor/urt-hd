/** Bitmask flags mirroring `crates/sim-core/src/input.rs`. */
export const BUTTONS = {
  NONE: 0,
  JUMP: 1 << 0,
  CROUCH: 1 << 1,
  SPRINT: 1 << 2,
  WALK: 1 << 3,
  USE: 1 << 4,
} as const;

export interface SampledInput {
  forward: number;
  right: number;
  yaw: number;
  pitch: number;
  buttons: number;
}

export interface InputCallbacks {
  onPointerLockChange?: (locked: boolean) => void;
  onToggleDrawer?: () => void;
  onRespawn?: () => void;
  onQuickPackIndex?: (index: number) => void;
}

/**
 * Low-latency competitive FPS input manager:
 *  - Desktop: raw unaccelerated Pointer Lock (`unadjustedMovement: true`) + Space & Scroll-Wheel `+jump`
 *  - Mobile / Touch: virtual thumbstick axes, touch drag-to-look, and discrete Jump/Slide/Sprint buttons
 *  - Tracks yaw/pitch directly in radians matching sim-core's Z-up coordinate conventions
 */
export class InputController {
  private canvas: HTMLCanvasElement;
  private callbacks: InputCallbacks;
  private keys = new Set<string>();
  private wheelJumpTicks = 0;

  // Touch input state (composited cleanly with keyboard state)
  private touchForward = 0;
  private touchRight = 0;
  private touchButtons = 0;
  private touchJumpPulseTicks = 0;

  yaw = 0;
  pitch = 0;
  sensitivity = 0.0022;
  touchSensitivity = 0.0052;
  locked = false;

  constructor(canvas: HTMLCanvasElement, callbacks: InputCallbacks = {}) {
    this.canvas = canvas;
    this.callbacks = callbacks;

    window.addEventListener("keydown", this.onKeyDown);
    window.addEventListener("keyup", this.onKeyUp);
    window.addEventListener("mousemove", this.onMouseMove);
    window.addEventListener("wheel", this.onWheel, { passive: true });
    window.addEventListener("blur", this.onBlur);
    document.addEventListener("pointerlockchange", this.onPointerLockChange);
  }

  requestPointerLock(): void {
    const el = this.canvas as HTMLCanvasElement & {
      requestPointerLock(options?: { unadjustedMovement?: boolean }): Promise<void> | void;
    };
    try {
      const maybePromise = el.requestPointerLock({ unadjustedMovement: true });
      if (maybePromise && typeof (maybePromise as Promise<void>).catch === "function") {
        (maybePromise as Promise<void>).catch(() => {
          try {
            this.canvas.requestPointerLock();
          } catch {
            // Ignored on touch browsers without pointer lock
          }
        });
      }
    } catch {
      try {
        this.canvas.requestPointerLock();
      } catch {
        // Ignored
      }
    }
  }

  exitPointerLock(): void {
    if (document.pointerLockElement === this.canvas) {
      document.exitPointerLock();
    }
  }

  setLookAngles(yaw: number, pitch: number): void {
    this.yaw = yaw;
    this.pitch = Math.max(-1.54, Math.min(1.54, pitch));
  }

  /** Applies relative look delta from a mobile touch-look surface. */
  applyTouchLookDelta(dx: number, dy: number): void {
    const cdx = Math.max(-180, Math.min(180, dx));
    const cdy = Math.max(-180, Math.min(180, dy));
    this.yaw -= cdx * this.touchSensitivity;
    this.pitch = Math.max(-1.54, Math.min(1.54, this.pitch - cdy * this.touchSensitivity));
  }

  /** Sets virtual joystick movement vector (`forward`, `right` in `[-1, 1]`). */
  setTouchMove(forward: number, right: number): void {
    this.touchForward = Math.max(-1, Math.min(1, forward));
    this.touchRight = Math.max(-1, Math.min(1, right));
  }

  /** Sets or clears a held button bit from mobile touch controls. */
  setTouchButton(flag: number, pressed: boolean): void {
    if (pressed) {
      this.touchButtons |= flag;
    } else {
      this.touchButtons &= ~flag;
    }
  }

  /** Fires a crisp fresh jump pulse (ideal for tapping Jump / 3× Wall-Jump on mobile). */
  triggerTouchJumpPulse(): void {
    this.touchJumpPulseTicks = 2;
  }

  /** Samples current movement intent for one fixed 125Hz simulation tick. */
  sampleTick(): SampledInput {
    let forward = 0;
    let right = 0;
    if (this.keys.has("KeyW") || this.keys.has("ArrowUp")) forward += 1;
    if (this.keys.has("KeyS") || this.keys.has("ArrowDown")) forward -= 1;
    if (this.keys.has("KeyD") || this.keys.has("ArrowRight")) right += 1;
    if (this.keys.has("KeyA") || this.keys.has("ArrowLeft")) right -= 1;

    forward = Math.max(-1, Math.min(1, forward + this.touchForward));
    right = Math.max(-1, Math.min(1, right + this.touchRight));

    let buttons: number = this.touchButtons;
    if (
      this.keys.has("Space") ||
      this.wheelJumpTicks > 0 ||
      this.touchJumpPulseTicks > 0
    ) {
      buttons |= BUTTONS.JUMP;
      if (this.wheelJumpTicks > 0) this.wheelJumpTicks -= 1;
      if (this.touchJumpPulseTicks > 0) this.touchJumpPulseTicks -= 1;
    }
    if (
      this.keys.has("ControlLeft") ||
      this.keys.has("ControlRight") ||
      this.keys.has("KeyC")
    ) {
      buttons |= BUTTONS.CROUCH;
    }
    if (this.keys.has("ShiftLeft") || this.keys.has("ShiftRight")) {
      buttons |= BUTTONS.SPRINT;
    }
    if (this.keys.has("AltLeft") || this.keys.has("AltRight")) {
      buttons |= BUTTONS.WALK;
    }
    if (this.keys.has("KeyE") || this.keys.has("KeyF")) {
      buttons |= BUTTONS.USE;
    }

    return {
      forward,
      right,
      yaw: this.yaw,
      pitch: this.pitch,
      buttons,
    };
  }

  dispose(): void {
    window.removeEventListener("keydown", this.onKeyDown);
    window.removeEventListener("keyup", this.onKeyUp);
    window.removeEventListener("mousemove", this.onMouseMove);
    window.removeEventListener("wheel", this.onWheel);
    window.removeEventListener("blur", this.onBlur);
    document.removeEventListener("pointerlockchange", this.onPointerLockChange);
  }

  private onKeyDown = (e: KeyboardEvent): void => {
    if (e.code === "Tab" || e.code === "F1") {
      e.preventDefault();
      this.callbacks.onToggleDrawer?.();
      return;
    }
    if (e.code === "KeyR" && !e.metaKey && !e.ctrlKey) {
      this.callbacks.onRespawn?.();
      return;
    }
    if (e.code === "Digit1") this.callbacks.onQuickPackIndex?.(0);
    if (e.code === "Digit2") this.callbacks.onQuickPackIndex?.(1);
    if (e.code === "Digit3") this.callbacks.onQuickPackIndex?.(2);

    if (
      this.locked &&
      ["Space", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"].includes(e.code)
    ) {
      e.preventDefault();
    }
    this.keys.add(e.code);
  };

  private onKeyUp = (e: KeyboardEvent): void => {
    this.keys.delete(e.code);
  };

  private onMouseMove = (e: MouseEvent): void => {
    if (!this.locked) return;
    const dx = Math.max(-250, Math.min(250, e.movementX));
    const dy = Math.max(-250, Math.min(250, e.movementY));

    this.yaw -= dx * this.sensitivity;
    this.pitch = Math.max(-1.54, Math.min(1.54, this.pitch - dy * this.sensitivity));
  };

  private onWheel = (): void => {
    if (!this.locked) return;
    this.wheelJumpTicks = 2;
  };

  private onBlur = (): void => {
    this.keys.clear();
    this.wheelJumpTicks = 0;
    this.touchForward = 0;
    this.touchRight = 0;
    this.touchButtons = 0;
    this.touchJumpPulseTicks = 0;
  };

  private onPointerLockChange = (): void => {
    this.locked = document.pointerLockElement === this.canvas;
    if (!this.locked) {
      this.keys.clear();
    }
    this.callbacks.onPointerLockChange?.(this.locked);
  };
}
