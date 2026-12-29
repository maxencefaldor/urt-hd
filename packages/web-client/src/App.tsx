import { createSignal, onCleanup, onMount, Show, type Component } from "solid-js";
import type {
  MaterialLayerModifiers,
  QualityTier,
  TexturePackManifest,
} from "@urt-hd/material-system";
import { ControlDrawer } from "./components/ControlDrawer.js";
import { TacticalHud } from "./components/TacticalHud.js";
import { TouchControls } from "./components/TouchControls.js";
import { GameSession, type HudTelemetry, type PhysicsConfigDto } from "./gameLoop.js";

const INITIAL_HUD: HudTelemetry = {
  horizontalSpeed: 0,
  peakSpeed: 0,
  lastJumpDistance: 0,
  stamina: 300,
  maxStamina: 300,
  infiniteStamina: false,
  isExhausted: false,
  wallJumpsUsed: 0,
  wallJumpMax: 3,
  mode: 0,
  onGround: true,
  isCrouched: false,
  isSprinting: false,
  optimalStrafeDeg: 0,
  actualStrafeDeg: 0,
  strafeEfficiency: 0,
  groundMaterial: "concrete/floor_grid",
  fps: 60,
  tickRate: 125,
  backendLabel: "WebGPU",
};

export const App: Component = () => {
  let canvasRef!: HTMLCanvasElement;
  let session: GameSession | null = null;

  const isTouchDevice =
    typeof window !== "undefined" &&
    (navigator.maxTouchPoints > 0 || window.matchMedia("(pointer: coarse)").matches);

  const [ready, setReady] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const [locked, setLocked] = createSignal(false);
  const [touchActive, setTouchActive] = createSignal(false);
  const [drawerOpen, setDrawerOpen] = createSignal(false);
  const [sessionRef, setSessionRef] = createSignal<GameSession | null>(null);

  const [hud, setHud] = createSignal<HudTelemetry>(INITIAL_HUD);
  const [packs, setPacks] = createSignal<TexturePackManifest[]>([]);
  const [activePack, setActivePack] = createSignal<TexturePackManifest | null>(null);
  const [qualityTier, setQualityTier] = createSignal<QualityTier>("high");
  const [modifiers, setModifiers] = createSignal<MaterialLayerModifiers>({
    wetness: 0.14,
    grime: 0.28,
    macroVariation: 0.42,
    normalStrength: 1.15,
  });
  const [physics, setPhysics] = createSignal<PhysicsConfigDto | null>(null);
  const [fov, setFov] = createSignal(100);
  const [sensitivity, setSensitivity] = createSignal(0.0022);

  const toggleDrawer = () => {
    const next = !drawerOpen();
    setDrawerOpen(next);
    if (next) {
      session?.exitPointerLock();
    }
  };

  onMount(() => {
    session = new GameSession(canvasRef, {
      onHudUpdate: (nextHud) => setHud(nextHud),
      onPointerLockChange: (isLocked) => {
        setLocked(isLocked);
        if (isLocked) setDrawerOpen(false);
      },
      onToggleDrawer: toggleDrawer,
      onPackChanged: (pack, mods) => {
        setActivePack(pack);
        setModifiers(mods);
      },
      onConfigChanged: (cfg) => setPhysics(cfg),
    });

    session
      .start()
      .then((boot) => {
        setSessionRef(session);
        setPacks(boot.packs);
        setActivePack(boot.activePack);
        setModifiers(boot.modifiers);
        setPhysics(boot.config);
        setHud((prev) => ({ ...prev, backendLabel: boot.backend }));
        setReady(true);
      })
      .catch((err: unknown) => {
        setError(err instanceof Error ? err.message : String(err));
      });
  });

  onCleanup(() => {
    session?.dispose();
    session = null;
    setSessionRef(null);
  });

  const enterSandbox = () => {
    setDrawerOpen(false);
    if (isTouchDevice) {
      setTouchActive(true);
    } else {
      session?.requestPointerLock();
    }
  };

  const cyclePack = () => {
    const list = packs();
    const cur = activePack();
    if (!list.length || !cur) return;
    const idx = list.findIndex((p) => p.id === cur.id);
    const next = list[(idx + 1) % list.length];
    if (next) session?.selectTexturePack(next.id);
  };

  return (
    <div class="viewport-root">
      <canvas
        ref={canvasRef}
        class="game-canvas"
        onClick={() => {
          if (ready() && !locked() && !drawerOpen()) {
            session?.requestPointerLock();
          }
        }}
      />

      <Show when={ready()}>
        <TacticalHud
          hud={hud()}
          activePackName={activePack()?.name ?? "Default"}
          presetName={physics()?.preset_name ?? "UrT 4.3 Authentic"}
          drawerOpen={drawerOpen()}
          onToggleDrawer={toggleDrawer}
          onResetPeak={() => session?.resetPeakSpeed()}
        />
      </Show>

      <Show when={ready() && drawerOpen() && physics()}>
        {(cfg) => (
          <ControlDrawer
            packs={packs()}
            activePackId={activePack()?.id ?? ""}
            qualityTier={qualityTier()}
            modifiers={modifiers()}
            physics={cfg()}
            fov={fov()}
            sensitivity={sensitivity()}
            onSelectPack={(id) => session?.selectTexturePack(id)}
            onSelectQuality={(tier) => {
              setQualityTier(tier);
              session?.setQualityTier(tier);
            }}
            onChangeModifiers={(partial) => {
              if (!session) return;
              setModifiers(session.setMaterialModifiers(partial));
            }}
            onSelectPhysicsPreset={(preset) => session?.applyPhysicsPreset(preset)}
            onPatchPhysics={(partial) => session?.patchPhysicsConfig(partial)}
            onChangeFov={(v) => {
              setFov(v);
              session?.setFov(v);
            }}
            onChangeSensitivity={(v) => {
              setSensitivity(v);
              session?.setSensitivity(v);
            }}
            onRespawn={() => session?.respawn()}
          />
        )}
      </Show>

      <Show when={error()}>
        {(msg) => (
          <div class="play-overlay">
            <div class="play-card">
              <h1>Initialization Error</h1>
              <p class="subtitle">{msg()}</p>
            </div>
          </div>
        )}
      </Show>

      <Show when={ready() && touchActive() && !drawerOpen() && sessionRef()}>
        {(s) => <TouchControls input={s().input} onCyclePack={cyclePack} />}
      </Show>

      <Show when={ready() && !locked() && !touchActive() && !drawerOpen() && !error()}>
        <div class="play-overlay">
          <div class="play-card">
            <h1>UrT HD — Movement & PBR Sandbox</h1>
            <p class="subtitle">
              Deterministic <strong>125Hz Rust/WASM UrT PMove</strong> (Swept-AABB brush
              collision, strafe-jumping, 3× wall-jumping, powersliding & ledge-grabbing)
              rendered with <strong>Three.js WebGPU + TSL</strong> hot-swappable PBR packs.
            </p>

            <div class="controls-grid">
              <div class="control-item">
                <span>Move / Strafe</span>
                <span class="kbd">{isTouchDevice ? "LEFT STICK" : "W A S D"}</span>
              </div>
              <div class="control-item">
                <span>Look / Aim</span>
                <span class="kbd">{isTouchDevice ? "DRAG SCREEN" : "MOUSE"}</span>
              </div>
              <div class="control-item">
                <span>Jump & 3× Wall-Jump</span>
                <span class="kbd">{isTouchDevice ? "JUMP BTN" : "SPACE / WHEEL"}</span>
              </div>
              <div class="control-item">
                <span>Crouch / Powerslide</span>
                <span class="kbd">{isTouchDevice ? "SLIDE BTN" : "CTRL / C"}</span>
              </div>
              <div class="control-item">
                <span>Sprint</span>
                <span class="kbd">{isTouchDevice ? "PUSH STICK" : "SHIFT"}</span>
              </div>
              <div class="control-item">
                <span>Hot-Swap PBR Pack</span>
                <span class="kbd">{isTouchDevice ? "PACK BTN" : "1 · 2 · 3"}</span>
              </div>
            </div>

            <div class="play-cta-row">
              <button class="btn-primary" onClick={enterSandbox}>
                {isTouchDevice
                  ? `Tap to Play · Touch (${hud().backendLabel})`
                  : `Click to Play (${hud().backendLabel} · 125Hz)`}
              </button>
              <button class="hud-btn" onClick={toggleDrawer}>
                Open Tuner
              </button>
            </div>
          </div>
        </div>
      </Show>
    </div>
  );
};
