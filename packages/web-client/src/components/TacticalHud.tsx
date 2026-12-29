import { For, Show, type Component } from "solid-js";
import type { HudTelemetry } from "../gameLoop.js";

interface TacticalHudProps {
  hud: HudTelemetry;
  activePackName: string;
  presetName: string;
  drawerOpen: boolean;
  onToggleDrawer: () => void;
  onResetPeak: () => void;
}

function speedColor(ups: number): string {
  if (ups >= 520) return "#ff5b5b";
  if (ups >= 400) return "#f5a623";
  if (ups >= 285) return "#36e2ff";
  return "#f8fafc";
}

function modeMeta(mode: number, crouched: boolean, sprinting: boolean): {
  label: string;
  cls: string;
} {
  if (mode === 2) return { label: "POWERSLIDE", cls: "mode-badge powerslide" };
  if (mode === 3) return { label: "LEDGE-GRAB", cls: "mode-badge ledge" };
  if (mode === 1) return { label: "AIRBORNE", cls: "mode-badge" };
  if (crouched) return { label: "CROUCH", cls: "mode-badge" };
  if (sprinting) return { label: "SPRINT", cls: "mode-badge" };
  return { label: "GROUNDED", cls: "mode-badge" };
}

export const TacticalHud: Component<TacticalHudProps> = (props) => {
  const staminaPct = () =>
    props.hud.infiniteStamina
      ? 100
      : Math.max(0, Math.min(100, (props.hud.stamina / props.hud.maxStamina) * 100));

  const staminaColor = () => {
    if (props.hud.infiniteStamina) return "#36e2ff";
    if (props.hud.isExhausted) return "#f87171";
    if (staminaPct() < 30) return "#f5a623";
    return "#4ade80";
  };

  const crosshairGap = () => {
    const base = props.hud.onGround ? 4 : 7;
    const speedExtra = Math.min(8, Math.floor(props.hud.horizontalSpeed / 85));
    return base + speedExtra;
  };

  const wallJumpSlots = () => {
    const count = Math.max(1, props.hud.wallJumpMax);
    return Array.from({ length: count }, (_, i) => i < count - props.hud.wallJumpsUsed);
  };

  const currentMode = () =>
    modeMeta(props.hud.mode, props.hud.isCrouched, props.hud.isSprinting);

  return (
    <>
      {/* Top Bar */}
      <div class="hud-top-bar">
        <div class="hud-pill-row">
          <div class="hud-pill brand">UrT HD</div>
          <div class="hud-pill">
            <span class={props.hud.backendLabel === "WebGPU" ? "dot" : "dot fallback"} />
            <span>{props.hud.backendLabel}</span>
          </div>
          <div class="hud-pill">{props.hud.fps} FPS</div>
          <div class="hud-pill">{props.hud.tickRate}Hz PMOVE</div>
          <div class="hud-pill">{props.presetName}</div>
          <div class="hud-pill">PACK: {props.activePackName} [1/2/3]</div>
        </div>

        <div class="hud-pill-row">
          <button class="hud-btn" onClick={props.onResetPeak}>
            Reset Peak
          </button>
          <button
            class={props.drawerOpen ? "hud-btn active" : "hud-btn"}
            onClick={props.onToggleDrawer}
          >
            {props.drawerOpen ? "Close Tuner [Tab]" : "Packs & Physics [Tab]"}
          </button>
        </div>
      </div>

      {/* Dynamic Tactical Crosshair */}
      <div class="crosshair">
        <div class="crosshair-dot" />
        <div
          class="crosshair-line"
          style={{
            width: "2px",
            height: "7px",
            left: "-1px",
            top: `${-(crosshairGap() + 7)}px`,
          }}
        />
        <div
          class="crosshair-line"
          style={{
            width: "2px",
            height: "7px",
            left: "-1px",
            top: `${crosshairGap()}px`,
          }}
        />
        <div
          class="crosshair-line"
          style={{
            height: "2px",
            width: "7px",
            top: "-1px",
            left: `${-(crosshairGap() + 7)}px`,
          }}
        />
        <div
          class="crosshair-line"
          style={{
            height: "2px",
            width: "7px",
            top: "-1px",
            left: `${crosshairGap()}px`,
          }}
        />
      </div>

      {/* CGaz-Style Airborne Strafe Angle Coach */}
      <Show when={!props.hud.onGround && props.hud.optimalStrafeDeg > 0.5}>
        <div class="strafe-coach">
          <div class="strafe-bar-track">
            <div
              class="strafe-bar-fill"
              style={{
                width: `${Math.round(props.hud.strafeEfficiency * 100)}%`,
                background:
                  props.hud.strafeEfficiency > 0.78
                    ? "#4ade80"
                    : props.hud.strafeEfficiency > 0.45
                      ? "#f5a623"
                      : "#f87171",
              }}
            />
          </div>
          <div class="strafe-label">
            STRAFE {Math.round(props.hud.actualStrafeDeg)}° / OPT{" "}
            {Math.round(props.hud.optimalStrafeDeg)}°
          </div>
        </div>
      </Show>

      {/* Bottom Speedometer, Stamina & Wall-Jump Telemetry */}
      <div class="hud-bottom">
        <div class="speed-cluster">
          <div class="speed-main">
            <span
              class="speed-value"
              style={{ color: speedColor(props.hud.horizontalSpeed) }}
            >
              {Math.round(props.hud.horizontalSpeed)}
            </span>
            <span class="speed-unit">UPS</span>
          </div>

          <div class="speed-stat">
            <span class="speed-stat-label">Peak</span>
            <span class="speed-stat-val">{Math.round(props.hud.peakSpeed)}</span>
          </div>

          <div class="speed-stat">
            <span class="speed-stat-label">Last Jump</span>
            <span class="speed-stat-val">
              {props.hud.lastJumpDistance > 0
                ? `${Math.round(props.hud.lastJumpDistance)} QU`
                : "—"}
            </span>
          </div>
        </div>

        <div class="status-row">
          <div class="stamina-wrap">
            <span class="stamina-label">
              {props.hud.infiniteStamina ? "INF" : `${Math.round(staminaPct())}%`}
            </span>
            <div class="stamina-track">
              <div
                class="stamina-fill"
                style={{
                  width: `${staminaPct()}%`,
                  background: staminaColor(),
                }}
              />
            </div>
          </div>

          <div class="wj-pips" title="UrT 3-Chain Wall-Jumps Remaining">
            <span class="speed-stat-label">WJ</span>
            <For each={wallJumpSlots()}>
              {(available) => <span class={available ? "wj-pip" : "wj-pip used"} />}
            </For>
          </div>

          <span class={currentMode().cls}>{currentMode().label}</span>
          <span class="surface-badge">{props.hud.groundMaterial}</span>
        </div>
      </div>
    </>
  );
};
