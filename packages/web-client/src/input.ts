/** Bitmask flags mirroring `crates/sim-core/src/input.rs`. */
export const BUTTONS = {
  NONE: 0,
  JUMP: 1 << 0,
  CROUCH: 1 << 1,
  SPRINT: 1 << 2,
  WALK: 1 << 3,
  USE: 1 << 4,
  FIRE: 1 << 5,
  ALT_FIRE: 1 << 6,
  RELOAD: 1 << 7,
  BANDAGE: 1 << 8,
  THROW_GRENADE: 1 << 9,
  FIRE_MODE: 1 << 10,
} as const;

export type ControlScheme = "urt_classic" | "modern_fps";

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
  onToggleArmory?: () => void;
  onEscapeModal?: () => void;
  onRespawn?: () => void;
  onCyclePack?: () => void;
  onSelectSlot?: (slot: number) => void;
  onReload?: () => void;
  onBandage?: () => void;
  onToggleFireMode?: () => void;
  onThrowGrenade?: () => void;
  onToggleTacGoggles?: () => void;
  onToggleNoclip?: () => void;
  onToggleGodMode?: () => void;
  onSaveCheckpoint?: () => void;
  onLoadCheckpoint?: () => void;
  onUserGesture?: () => void;
}

/**
 * Low-latency competitive FPS input manager with authentic Urban Terror Classic defaults:
 *  - UrT Classic (default): E = Sprint, Shift = Quiet Walk, C/Ctrl = Crouch/Powerslide,
 *    Space/Wheel = Jump & 3× Wall-Jump, LMB = Fire, RMB = Scope/ADS/Throw Knife,
 *    R = Reload, Q = Bandage, N = Fire Mode, G = Grenade, T = Tac Goggles,
 *    1–4 = Weapon Slots, B = Loadout Armory, F5/F6 = Jump Checkpoints,
 *    Backspace = Respawn, P = Cycle PBR Pack, Tab/F1 = Tuner Drawer.
 *  - Modern FPS option: swaps Shift = Sprint and Alt = Quiet Walk.
 *  - Mobile / Touch: virtual thumbstick axes, touch drag-to-look, and discrete combat/movement controls.
 */
export class InputController {
  private canvas: HTMLCanvasElement;
  private callbacks: InputCallbacks;
  private keys = new Set<string>();
  private wheelJumpTicks = 0;

  // Mouse combat state (with short click latches so crisp taps never drop between 125Hz ticks)
  private mouseFireDown = false;
  private mouseAltDown = false;
  private fireLatchTicks = 0;
  private altLatchTicks = 0;

  // Frame-level look deltas consumed by WeaponViewmodelRig for tactile inertia sway
  private accumYawDelta = 0;
  private accumPitchDelta = 0;
  private zoomSensScale = 1.0;

  // Touch input state (composited cleanly with keyboard state)
  private touchForward = 0;
  private touchRight = 0;
  private touchButtons = 0;
  private touchJumpPulseTicks = 0;

  private controlScheme: ControlScheme = "urt_classic";
  private uiModalOpen = false;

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
    window.addEventListener("mousedown", this.onMouseDown);
    window.addEventListener("mouseup", this.onMouseUp);
    window.addEventListener("wheel", this.onWheel, { passive: true });
    window.addEventListener("blur", this.onBlur);
    window.addEventListener("contextmenu", this.onWindowContextMenu);
    this.canvas.addEventListener("contextmenu", this.onCanvasContextMenu);
    document.addEventListener("pointerlockchange", this.onPointerLockChange);
  }

  setControlScheme(scheme: ControlScheme): void {
    this.controlScheme = scheme;
  }

  getControlScheme(): ControlScheme {
    return this.controlScheme;
  }

  setUiModalOpen(open: boolean): void {
    this.uiModalOpen = open;
    if (open) {
      this.keys.clear();
      this.mouseFireDown = false;
      this.mouseAltDown = false;
      this.fireLatchTicks = 0;
      this.altLatchTicks = 0;
    }
  }

  /** Scales aim sensitivity smoothly while optically scoped (2×–6×). */
  setZoomFactor(zoomFactor: number): void {
    const z = Math.max(1.0, zoomFactor);
    this.zoomSensScale = 1.0 / Math.pow(z, 0.72);
  }

  requestPointerLock(): void {
    this.callbacks.onUserGesture?.();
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

  /** Returns accumulated look deltas since the last render frame for viewmodel sway. */
  consumeLookDeltas(): { yawDelta: number; pitchDelta: number } {
    const yawDelta = this.accumYawDelta;
    const pitchDelta = this.accumPitchDelta;
    this.accumYawDelta = 0;
    this.accumPitchDelta = 0;
    return { yawDelta, pitchDelta };
  }

  /** Applies relative look delta from a mobile touch-look surface. */
  applyTouchLookDelta(dx: number, dy: number): void {
    this.callbacks.onUserGesture?.();
    const cdx = Math.max(-180, Math.min(180, dx));
    const cdy = Math.max(-180, Math.min(180, dy));
    const sens = this.touchSensitivity * this.zoomSensScale;
    const dYaw = -cdx * sens;
    const dPitch = -cdy * sens;
    this.yaw += dYaw;
    this.pitch = Math.max(-1.54, Math.min(1.54, this.pitch + dPitch));
    this.accumYawDelta += dYaw;
    this.accumPitchDelta += dPitch;
  }

  /** Sets virtual joystick movement vector (`forward`, `right` in `[-1, 1]`). */
  setTouchMove(forward: number, right: number): void {
    this.touchForward = Math.max(-1, Math.min(1, forward));
    this.touchRight = Math.max(-1, Math.min(1, right));
  }

  /** Sets or clears a held button bit from mobile touch controls. */
  setTouchButton(flag: number, pressed: boolean): void {
    this.callbacks.onUserGesture?.();
    if (pressed) {
      this.touchButtons |= flag;
    } else {
      this.touchButtons &= ~flag;
    }
  }

  /** Fires a crisp fresh jump pulse (ideal for tapping Jump / 3× Wall-Jump on mobile). */
  triggerTouchJumpPulse(): void {
    this.callbacks.onUserGesture?.();
    this.touchJumpPulseTicks = 2;
  }

  /** Fires a short single-shot alt-fire pulse (useful for mobile throw-knife/scope). */
  triggerAltFirePulse(): void {
    this.callbacks.onUserGesture?.();
    this.altLatchTicks = 2;
  }

  /** Samples current movement & combat intent for one fixed 125Hz simulation tick. */
  sampleTick(): SampledInput {
    let forward = 0;
    let right = 0;
    if (!this.uiModalOpen) {
      if (this.keys.has("KeyW") || this.keys.has("ArrowUp")) forward += 1;
      if (this.keys.has("KeyS") || this.keys.has("ArrowDown")) forward -= 1;
      if (this.keys.has("KeyD") || this.keys.has("ArrowRight")) right += 1;
      if (this.keys.has("KeyA") || this.keys.has("ArrowLeft")) right -= 1;
    }

    forward = Math.max(-1, Math.min(1, forward + this.touchForward));
    right = Math.max(-1, Math.min(1, right + this.touchRight));

    let buttons: number = this.touchButtons;

    if (!this.uiModalOpen) {
      if (
        this.keys.has("Space") ||
        this.wheelJumpTicks > 0 ||
        this.touchJumpPulseTicks > 0
      ) {
        buttons |= BUTTONS.JUMP;
      }
      if (
        this.keys.has("ControlLeft") ||
        this.keys.has("ControlRight") ||
        this.keys.has("KeyC")
      ) {
        buttons |= BUTTONS.CROUCH;
      }

      if (this.controlScheme === "urt_classic") {
        // Authentic UrT 4.3 default bindings: E = Sprint, Shift = Quiet Walk
        if (this.keys.has("KeyE")) {
          buttons |= BUTTONS.SPRINT;
        }
        if (this.keys.has("ShiftLeft") || this.keys.has("ShiftRight")) {
          buttons |= BUTTONS.WALK;
        }
        if (this.keys.has("KeyF")) {
          buttons |= BUTTONS.USE;
        }
      } else {
        // Modern FPS option: Shift = Sprint, Alt = Quiet Walk
        if (this.keys.has("ShiftLeft") || this.keys.has("ShiftRight")) {
          buttons |= BUTTONS.SPRINT;
        }
        if (this.keys.has("AltLeft") || this.keys.has("AltRight")) {
          buttons |= BUTTONS.WALK;
        }
        if (this.keys.has("KeyE") || this.keys.has("KeyF")) {
          buttons |= BUTTONS.USE;
        }
      }

      if (this.mouseFireDown || this.fireLatchTicks > 0) {
        buttons |= BUTTONS.FIRE;
      }
      if (this.mouseAltDown || this.altLatchTicks > 0) {
        buttons |= BUTTONS.ALT_FIRE;
      }
    }

    if (this.wheelJumpTicks > 0) this.wheelJumpTicks -= 1;
    if (this.touchJumpPulseTicks > 0) this.touchJumpPulseTicks -= 1;
    if (this.fireLatchTicks > 0) this.fireLatchTicks -= 1;
    if (this.altLatchTicks > 0) this.altLatchTicks -= 1;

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
    window.removeEventListener("mousedown", this.onMouseDown);
    window.removeEventListener("mouseup", this.onMouseUp);
    window.removeEventListener("wheel", this.onWheel);
    window.removeEventListener("blur", this.onBlur);
    window.removeEventListener("contextmenu", this.onWindowContextMenu);
    this.canvas.removeEventListener("contextmenu", this.onCanvasContextMenu);
    document.removeEventListener("pointerlockchange", this.onPointerLockChange);
  }

  private isTypingInFormField(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    const tag = target.tagName;
    return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || target.isContentEditable;
  }

  private onKeyDown = (e: KeyboardEvent): void => {
    this.callbacks.onUserGesture?.();

    const typing = this.isTypingInFormField(e.target);

    if (e.code === "Tab" || e.code === "F1") {
      e.preventDefault();
      if (!e.repeat) this.callbacks.onToggleDrawer?.();
      return;
    }

    if (e.code === "Escape" && this.uiModalOpen) {
      e.preventDefault();
      this.callbacks.onEscapeModal?.();
      return;
    }

    // Allow Cmd+R / Ctrl+R browser refresh when unlocked, while permitting Ctrl (crouch) + keys when locked
    const browserModifier = e.metaKey || (!this.locked && e.ctrlKey);

    if (!typing && !browserModifier && e.code === "KeyB") {
      e.preventDefault();
      if (!e.repeat) this.callbacks.onToggleArmory?.();
      return;
    }

    if (this.uiModalOpen || typing) {
      return;
    }

    if (!browserModifier && !e.repeat) {
      switch (e.code) {
        case "Digit1":
          this.callbacks.onSelectSlot?.(0);
          return;
        case "Digit2":
          this.callbacks.onSelectSlot?.(1);
          return;
        case "Digit3":
          this.callbacks.onSelectSlot?.(2);
          return;
        case "Digit4":
          this.callbacks.onSelectSlot?.(3);
          return;
        case "KeyR":
          this.callbacks.onReload?.();
          return;
        case "KeyQ":
          this.callbacks.onBandage?.();
          return;
        case "KeyN":
          this.callbacks.onToggleFireMode?.();
          return;
        case "KeyG":
          this.callbacks.onThrowGrenade?.();
          return;
        case "KeyT":
          this.callbacks.onToggleTacGoggles?.();
          return;
        case "KeyV":
          this.callbacks.onToggleNoclip?.();
          return;
        case "KeyP":
          this.callbacks.onCyclePack?.();
          return;
        case "F5":
          e.preventDefault();
          this.callbacks.onSaveCheckpoint?.();
          return;
        case "F6":
          e.preventDefault();
          this.callbacks.onLoadCheckpoint?.();
          return;
        case "Backspace":
          e.preventDefault();
          this.callbacks.onRespawn?.();
          return;
      }
    }

    if (
      this.locked &&
      [
        "Space",
        "ArrowUp",
        "ArrowDown",
        "ArrowLeft",
        "ArrowRight",
        "AltLeft",
        "AltRight",
      ].includes(e.code)
    ) {
      e.preventDefault();
    }

    this.keys.add(e.code);
  };

  private onKeyUp = (e: KeyboardEvent): void => {
    this.keys.delete(e.code);
  };

  private onMouseMove = (e: MouseEvent): void => {
    if (!this.locked || this.uiModalOpen) return;
    const dx = Math.max(-250, Math.min(250, e.movementX));
    const dy = Math.max(-250, Math.min(250, e.movementY));
    const sens = this.sensitivity * this.zoomSensScale;

    const dYaw = -dx * sens;
    const dPitch = -dy * sens;
    this.yaw += dYaw;
    this.pitch = Math.max(-1.54, Math.min(1.54, this.pitch + dPitch));
    this.accumYawDelta += dYaw;
    this.accumPitchDelta += dPitch;
  };

  private onMouseDown = (e: MouseEvent): void => {
    this.callbacks.onUserGesture?.();
    if (!this.locked || this.uiModalOpen) return;

    if (e.button === 0) {
      this.mouseFireDown = true;
      this.fireLatchTicks = 2;
    } else if (e.button === 2) {
      e.preventDefault();
      this.mouseAltDown = true;
      this.altLatchTicks = 2;
    }
  };

  private onMouseUp = (e: MouseEvent): void => {
    if (e.button === 0) {
      this.mouseFireDown = false;
    } else if (e.button === 2) {
      this.mouseAltDown = false;
    }
  };

  private onCanvasContextMenu = (e: MouseEvent): void => {
    e.preventDefault();
  };

  private onWindowContextMenu = (e: MouseEvent): void => {
    if (this.locked) {
      e.preventDefault();
    }
  };

  private onWheel = (): void => {
    if (!this.locked || this.uiModalOpen) return;
    this.wheelJumpTicks = 2;
  };

  private onBlur = (): void => {
    this.keys.clear();
    this.wheelJumpTicks = 0;
    this.mouseFireDown = false;
    this.mouseAltDown = false;
    this.fireLatchTicks = 0;
    this.altLatchTicks = 0;
    this.touchForward = 0;
    this.touchRight = 0;
    this.touchButtons = 0;
    this.touchJumpPulseTicks = 0;
  };

  private onPointerLockChange = (): void => {
    this.locked = document.pointerLockElement === this.canvas;
    if (!this.locked) {
      this.keys.clear();
      this.mouseFireDown = false;
      this.mouseAltDown = false;
    }
    this.callbacks.onPointerLockChange?.(this.locked);
  };
}
