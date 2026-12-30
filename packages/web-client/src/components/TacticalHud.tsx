import { For, Show, type Component } from "solid-js";
import type { HudTelemetry } from "../gameLoop.js";

interface TacticalHudProps {
  hud: HudTelemetry;
  activePackName: string;
  presetName: string;
  drawerOpen: boolean;
  armoryOpen: boolean;
  onToggleDrawer: () => void;
  onToggleArmory: () => void;
  onToggleGodMode: () => void;
  onToggleNoclip: () => void;
  onToggleInfiniteStamina: () => void;
  onToggleTacGoggles: () => void;
  onToggleAudioMute: () => void;
  onSelectSlot: (slot: number) => void;
  onResetPeak: () => void;
}

function speedColor(ups: number): string {
  if (ups >= 520) return "#ff5b5b";
  if (ups >= 400) return "#f5a623";
  if (ups >= 285) return "#36e2ff";
  return "#f8fafc";
}

function healthColor(hp: number): string {
  if (hp <= 28) return "#f87171";
  if (hp <= 58) return "#f5a623";
  return "#4ade80";
}

function modeMeta(
  mode: number,
  crouched: boolean,
  sprinting: boolean,
  noclip: boolean,
  waterLevel: number,
): {
  label: string;
  cls: string;
} {
  if (noclip) return { label: "FREE-FLY", cls: "mode-badge noclip" };
  if (waterLevel >= 3) return { label: "UNDERWATER", cls: "mode-badge underwater" };
  if (waterLevel === 2) return { label: "SWIMMING", cls: "mode-badge swimming" };
  if (mode === 2) return { label: "POWERSLIDE", cls: "mode-badge powerslide" };
  if (mode === 3) return { label: "LEDGE-GRAB", cls: "mode-badge ledge" };
  if (mode === 4) return { label: "LADDER", cls: "mode-badge ledge" };
  if (mode === 1) return { label: "AIRBORNE", cls: "mode-badge" };
  if (crouched) return { label: "CROUCH", cls: "mode-badge" };
  if (sprinting) return { label: "SPRINT", cls: "mode-badge" };
  return { label: "GROUNDED", cls: "mode-badge" };
}

function formatJumpTimer(secs: number): string {
  const mins = Math.floor(secs / 60);
  const rem = secs % 60;
  return `${String(mins).padStart(2, "0")}:${rem.toFixed(1).padStart(4, "0")}`;
}

function shortWeaponLabel(id: string): string {
  switch (id) {
    case "lr300":
      return "LR300";
    case "m4a1":
      return "M4A1";
    case "g36":
      return "G36";
    case "ak103":
      return "AK103";
    case "hk69":
      return "HK69";
    case "mp5k":
      return "MP5K";
    case "ump45":
      return "UMP45";
    case "p90":
      return "P90";
    case "mac11":
      return "MAC11";
    case "sr8":
      return "SR-8";
    case "psg1":
      return "PSG-1";
    case "spas12":
      return "SPAS";
    case "negev":
      return "NEGEV";
    case "beretta":
      return "92G";
    case "deagle":
      return "DEAGLE";
    case "glock18":
      return "G18";
    case "knife":
      return "KNIFE";
    default:
      return id.toUpperCase();
  }
}

export const TacticalHud: Component<TacticalHudProps> = (props) => {
  const isScoped = () => props.hud.zoomFactor >= 2.0;

  const staminaPct = () =>
    props.hud.infiniteStamina
      ? 100
      : Math.max(0, Math.min(100, (props.hud.stamina / props.hud.maxStamina) * 100));

  const staminaColor = () => {
    if (props.hud.godMode) return "#fbbf24";
    if (props.hud.infiniteStamina) return "#36e2ff";
    if (props.hud.isExhausted) return "#f87171";
    if (staminaPct() < 30) return "#f5a623";
    return "#4ade80";
  };

  const crosshairGap = () => {
    const fromSpread = Math.round(3 + props.hud.currentSpread * 460);
    return Math.max(4, Math.min(44, fromSpread));
  };

  const wallJumpSlots = () => {
    const count = Math.max(1, props.hud.wallJumpMax);
    const used = props.hud.onGround || props.hud.noclip ? 0 : props.hud.wallJumpsUsed;
    return Array.from({ length: count }, (_, i) => i < count - used);
  };

  const currentMode = () =>
    modeMeta(
      props.hud.mode,
      props.hud.isCrouched,
      props.hud.isSprinting,
      props.hud.noclip,
      props.hud.waterLevel,
    );

  const isUnderwater = () => props.hud.waterLevel >= 3 && !props.hud.noclip;
  const isSwimming = () => props.hud.waterLevel >= 2 && !props.hud.noclip;
  const underwaterClass = () => {
    if (props.hud.waterType === 3) return "underwater-overlay lava";
    if (props.hud.waterType === 2) return "underwater-overlay slime";
    return "underwater-overlay";
  };

  const recentKills = () => props.hud.killFeed.slice(-5);

  const showBandageHint = () =>
    !props.hud.godMode &&
    !props.hud.isBandaging &&
    (props.hud.bleedStacks > 0 || props.hud.limpTicks > 0 || props.hud.health < 50);

  return (
    <>
      {/* Subtle Underwater / Liquid Immersion Vignette */}
      <Show when={isUnderwater()}>
        <div class={underwaterClass()} />
      </Show>

      {/* Subtle Tac Goggles NVG / Thermal Screen Frame */}
      <Show when={props.hud.tacGogglesActive}>
        <div class="tac-goggles-overlay">
          <div class="tac-goggles-badge">TAC GOGGLES · THERMAL ACTIVE</div>
        </div>
      </Show>

      {/* Sniper / Tactical Optical Scope Overlay (SR-8, PSG-1, G36 when zoom >= 2.0x) */}
      <Show when={isScoped()}>
        <div class="scope-overlay">
          <div class="scope-vignette" />
          <svg
            class="scope-reticle-svg"
            viewBox="0 0 1000 1000"
            preserveAspectRatio="xMidYMid slice"
          >
            <line x1="0" y1="500" x2="1000" y2="500" stroke="rgba(10,14,18,0.88)" stroke-width="1.6" />
            <line x1="500" y1="0" x2="500" y2="1000" stroke="rgba(10,14,18,0.88)" stroke-width="1.6" />
            <line x1="0" y1="500" x2="365" y2="500" stroke="#04070a" stroke-width="5.5" />
            <line x1="635" y1="500" x2="1000" y2="500" stroke="#04070a" stroke-width="5.5" />
            <line x1="500" y1="635" x2="500" y2="1000" stroke="#04070a" stroke-width="5.5" />
            <line x1="500" y1="0" x2="500" y2="365" stroke="#04070a" stroke-width="4.5" />
            <circle cx="420" cy="500" r="2.6" fill="#04070a" />
            <circle cx="446" cy="500" r="2.6" fill="#04070a" />
            <circle cx="473" cy="500" r="2.6" fill="#04070a" />
            <circle cx="527" cy="500" r="2.6" fill="#04070a" />
            <circle cx="554" cy="500" r="2.6" fill="#04070a" />
            <circle cx="580" cy="500" r="2.6" fill="#04070a" />
            <circle cx="500" cy="420" r="2.6" fill="#04070a" />
            <circle cx="500" cy="446" r="2.6" fill="#04070a" />
            <circle cx="500" cy="473" r="2.6" fill="#04070a" />
            <circle cx="500" cy="527" r="2.6" fill="#04070a" />
            <circle cx="500" cy="554" r="2.6" fill="#04070a" />
            <circle cx="500" cy="580" r="2.6" fill="#04070a" />
            <circle cx="500" cy="500" r="2.4" fill="#ff3b4d" />
          </svg>
          <div class="scope-readout">
            <span>{props.hud.activeWeaponName}</span>
            <span class="scope-zoom-val">{props.hud.zoomFactor.toFixed(1)}×</span>
          </div>
        </div>
      </Show>

      {/* Top Bar */}
      <div class="hud-top-bar">
        <div class="hud-pill-row">
          <div class="hud-pill brand">UrT HD</div>
          <div class="hud-pill">
            <span class={props.hud.backendLabel === "WebGPU" ? "dot" : "dot fallback"} />
            <span>{props.hud.backendLabel}</span>
          </div>
          <div class="hud-pill">{props.hud.fps} FPS</div>
          <div class="hud-pill map-pill hud-desktop-only">
            {props.hud.activeMapName}
          </div>
          <Show when={props.hud.teleporterCount > 0}>
            <div class="hud-pill tp-pill hud-desktop-only">
              {props.hud.teleporterCount} TELEPORTERS
            </div>
          </Show>
          <div class="hud-pill hud-desktop-only">
            PACK: {props.activePackName} [P]
          </div>
          <Show when={props.hud.playerKills > 0}>
            <div class="hud-pill kills">KILLS: {props.hud.playerKills}</div>
          </Show>
        </div>

        <div class="hud-pill-row">
          <button
            class={props.hud.godMode ? "hud-btn god-active" : "hud-btn"}
            onPointerDown={(e) => e.stopPropagation()}
            onClick={props.onToggleGodMode}
            title="Toggle God Mode (Infinite Stamina + Infinite Ammo & Grenades)"
          >
            GOD
          </button>
          <button
            class={props.hud.noclip ? "hud-btn fly-active" : "hud-btn"}
            onPointerDown={(e) => e.stopPropagation()}
            onClick={props.onToggleNoclip}
            title="Toggle Free-Fly Noclip [V] (Explore rooftops & vaults)"
          >
            FLY
          </button>
          <button
            class={props.armoryOpen ? "hud-btn weapons-btn active" : "hud-btn weapons-btn"}
            onPointerDown={(e) => e.stopPropagation()}
            onClick={props.onToggleArmory}
          >
            Weapons
          </button>
          <button
            class={props.hud.infiniteStamina ? "hud-btn active stam-btn" : "hud-btn stam-btn"}
            onPointerDown={(e) => e.stopPropagation()}
            onClick={props.onToggleInfiniteStamina}
            title="Toggle Jump Mode Infinite Stamina (g_stamina 2)"
          >
            ∞ STAM
          </button>
          <button
            class={
              props.hud.tacGogglesActive
                ? "hud-btn tac-active hud-desktop-only"
                : "hud-btn hud-desktop-only"
            }
            onPointerDown={(e) => e.stopPropagation()}
            onClick={props.onToggleTacGoggles}
            title="Toggle Tac Goggles Thermal / Night Vision [T]"
          >
            TAC [T]
          </button>
          <button
            class={
              props.hud.audioMuted
                ? "hud-btn muted-btn hud-desktop-only"
                : "hud-btn hud-desktop-only"
            }
            onPointerDown={(e) => e.stopPropagation()}
            onClick={props.onToggleAudioMute}
            title="Toggle Tactical Audio"
          >
            {props.hud.audioMuted ? "MUTED" : "SFX"}
          </button>
          <button
            class={props.drawerOpen ? "hud-btn active" : "hud-btn"}
            onPointerDown={(e) => e.stopPropagation()}
            onClick={props.onToggleDrawer}
          >
            {props.drawerOpen ? "Close" : "Maps"}
          </button>
        </div>
      </div>

      {/* Live Free-Fly Noclip Coordinates & Flight Controls Banner */}
      <Show when={props.hud.noclip}>
        <div class="noclip-banner">
          <span class="noclip-tag">FREE-FLY [V]</span>
          <span>
            X: <strong>{Math.round(props.hud.posX)}</strong> · Y:{" "}
            <strong>{Math.round(props.hud.posY)}</strong> · Z:{" "}
            <strong>{Math.round(props.hud.posZ)}</strong> QU
          </span>
          <span class="hud-desktop-only noclip-hint">
            SPACE ↑ · C/CTRL ↓ · SPRINT 2×
          </span>
        </div>
      </Show>

      {/* Top-Right Kill Feed */}
      <Show when={recentKills().length > 0}>
        <div class="kill-feed">
          <For each={recentKills()}>
            {(entry) => (
              <div class="kill-feed-row">
                <span class="kf-attacker">{entry.attacker}</span>
                <span class="kf-weapon">[{entry.weapon}]</span>
                <Show when={entry.headshot}>
                  <span class="kf-tag hs">[HS]</span>
                </Show>
                <Show when={entry.wallbang}>
                  <span class="kf-tag wb">[WB]</span>
                </Show>
                <span class="kf-victim">{entry.victim}</span>
              </div>
            )}
          </For>
        </div>
      </Show>

      {/* Dynamic Spread Crosshair (hidden while optically scoped) */}
      <Show when={!isScoped()}>
        <div class="crosshair">
          <div
            class={props.hud.laserActive ? "crosshair-dot laser" : "crosshair-dot"}
          />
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
      </Show>

      {/* Competitive Hit-Marker X (White = Body, Crimson = Headshot / Kill) */}
      <Show when={props.hud.hitMarkerTicks > 0}>
        <div
          class={
            props.hud.hitMarkerHeadshot || props.hud.hitMarkerKill
              ? "hit-marker crit"
              : "hit-marker"
          }
        >
          <span class="hm-arm tl" />
          <span class="hm-arm tr" />
          <span class="hm-arm bl" />
          <span class="hm-arm br" />
        </div>
      </Show>

      {/* CGaz-Style Airborne Strafe Angle Coach */}
      <Show
        when={
          !props.hud.noclip &&
          !props.hud.onGround &&
          !isScoped() &&
          props.hud.optimalStrafeDeg > 0.5
        }
      >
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

      {/* Bottom-Left Health & Medical Cluster */}
      <div class="hud-bottom-left">
        <div class="health-panel">
          <div class="health-top-row">
            <span class="health-label">HP</span>
            <span
              class="health-value"
              style={{
                color: props.hud.godMode ? "#fbbf24" : healthColor(props.hud.health),
              }}
            >
              {Math.ceil(props.hud.health)}
            </span>
            <Show when={props.hud.godMode}>
              <span class="med-badge god">GOD</span>
            </Show>
            <Show when={props.hud.bleedStacks > 0}>
              <span class="med-badge bleed">BLEED ×{props.hud.bleedStacks}</span>
            </Show>
            <Show when={props.hud.limpTicks > 0}>
              <span class="med-badge limp">LIMP</span>
            </Show>
          </div>
          <div class="health-bar-track">
            <div
              class="health-bar-fill"
              style={{
                width: `${Math.max(0, Math.min(100, props.hud.health))}%`,
                background: props.hud.godMode ? "#fbbf24" : healthColor(props.hud.health),
              }}
            />
          </div>

          <Show when={props.hud.isBandaging}>
            <div class="action-progress-wrap">
              <div class="action-progress-head">
                <span>BANDAGING</span>
                <span>{Math.round(props.hud.bandageProgress * 100)}%</span>
              </div>
              <div class="action-progress-track">
                <div
                  class="action-progress-fill bandage"
                  style={{ width: `${Math.round(props.hud.bandageProgress * 100)}%` }}
                />
              </div>
            </div>
          </Show>

          <Show when={showBandageHint()}>
            <div class="bandage-hint">[Q] Bandage Wound</div>
          </Show>
        </div>

        <Show when={props.hud.infiniteStamina || props.hud.hasCheckpoint}>
          <div class="jump-meta-pill">
            <span>⏱ {formatJumpTimer(props.hud.jumpTimerSecs)}</span>
            <span class="jump-meta-sep">·</span>
            <span>
              {props.hud.hasCheckpoint ? "CP READY [F6]" : "[F5] Save CP"}
            </span>
          </div>
        </Show>
      </div>

      {/* Center-Bottom Movement Cluster */}
      <div class="hud-bottom">
        <Show when={isSwimming()}>
          <div class="swim-hint-pill">SPACE: Swim Up · CROUCH: Dive</div>
        </Show>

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
            <span class="speed-stat-label">CJ Takeoff</span>
            <span class="speed-stat-val">
              {props.hud.takeoffSpeed > 0 ? Math.round(props.hud.takeoffSpeed) : "—"}
            </span>
          </div>

          <div
            class="speed-stat clickable"
            onPointerDown={(e) => e.stopPropagation()}
            onClick={props.onResetPeak}
            title="Click to reset Peak UPS"
          >
            <span class="speed-stat-label">Peak</span>
            <span class="speed-stat-val">{Math.round(props.hud.peakSpeed)}</span>
          </div>

          <div class="speed-stat hud-desktop-only">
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
              {props.hud.godMode
                ? "GOD"
                : props.hud.infiniteStamina
                  ? "INF"
                  : `${Math.round(staminaPct())}%`}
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

      {/* Bottom-Right Weapon & Ammo Cluster */}
      <div class="hud-bottom-right">
        <div class="weapon-hud-panel">
          <div class="weapon-hud-top">
            <span class="weapon-hud-name">{props.hud.activeWeaponName}</span>
            <div class="weapon-hud-badges">
              <span class="firemode-badge">{props.hud.activeFireMode}</span>
              <Show when={props.hud.silencerActive}>
                <span class="attach-badge">SUPP</span>
              </Show>
              <Show when={props.hud.laserActive}>
                <span class="attach-badge laser">LASER</span>
              </Show>
            </div>
          </div>

          <div class="ammo-readout-row">
            <Show
              when={props.hud.activeWeaponId !== "knife"}
              fallback={
                <div class="ammo-main">
                  <span class="ammo-mag">{props.hud.magAmmo}</span>
                  <span class="ammo-reserve">THROWABLE</span>
                </div>
              }
            >
              <div class="ammo-main">
                <span
                  class={
                    props.hud.magAmmo === 0
                      ? "ammo-mag empty"
                      : props.hud.magAmmo <= Math.max(2, Math.floor(props.hud.magSize * 0.25))
                        ? "ammo-mag low"
                        : "ammo-mag"
                  }
                >
                  {props.hud.magAmmo}
                </span>
                <span class="ammo-sep">/</span>
                <span class="ammo-reserve">
                  {props.hud.godMode ? "∞" : props.hud.reserveAmmo}
                </span>
              </div>
            </Show>

            <div class="grenade-counts">
              <span class="nade-pill he">
                HE ×{props.hud.godMode ? "∞" : props.hud.heGrenades}
              </span>
              <span class="nade-pill smk">
                SMK ×{props.hud.godMode ? "∞" : props.hud.smokeGrenades}
              </span>
            </div>
          </div>

          <Show when={props.hud.isReloading}>
            <div class="action-progress-wrap">
              <div class="action-progress-head">
                <span>RELOADING</span>
                <span>{Math.round(props.hud.reloadProgress * 100)}%</span>
              </div>
              <div class="action-progress-track">
                <div
                  class="action-progress-fill reload"
                  style={{ width: `${Math.round(props.hud.reloadProgress * 100)}%` }}
                />
              </div>
            </div>
          </Show>

          {/* Compact 1-4 Weapon Slot Strip */}
          <div class="slot-strip">
            <For each={props.hud.slots}>
              {(slot) => (
                <button
                  class={
                    slot.slot === props.hud.activeSlot
                      ? "slot-pill active"
                      : "slot-pill"
                  }
                  onPointerDown={(e) => e.stopPropagation()}
                  onClick={() => props.onSelectSlot(slot.slot)}
                >
                  <span class="slot-num">{slot.slot + 1}</span>
                  <span class="slot-wep">{shortWeaponLabel(slot.weapon_id)}</span>
                </button>
              )}
            </For>
          </div>
        </div>
      </div>
    </>
  );
};
