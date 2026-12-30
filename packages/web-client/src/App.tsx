import { createSignal, onCleanup, onMount, Show, type Component } from "solid-js";
import type {
  MaterialLayerModifiers,
  QualityTier,
  TexturePackManifest,
} from "@urt-hd/material-system";
import { ArmoryModal } from "./components/ArmoryModal.js";
import { ControlDrawer } from "./components/ControlDrawer.js";
import { TacticalHud } from "./components/TacticalHud.js";
import { TouchControls } from "./components/TouchControls.js";
import {
  GameSession,
  type HudTelemetry,
  type LoadoutStateDto,
  type PhysicsConfigDto,
  type WeaponsCatalogDto,
} from "./gameLoop.js";
import type { ControlScheme } from "./input.js";

const INITIAL_HUD: HudTelemetry = {
  activeMapId: "ut4_abbey",
  activeMapName: "Abbey (ut4_abbey)",
  teleporterCount: 0,
  godMode: false,
  noclip: false,
  posX: 0,
  posY: 0,
  posZ: 28,

  horizontalSpeed: 0,
  takeoffSpeed: 0,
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
  groundMaterial: "sandstone/abbey_stone",
  waterLevel: 0,
  waterType: 0,
  jumpTimerSecs: 0,
  hasCheckpoint: false,

  health: 100,
  bleedStacks: 0,
  limpTicks: 0,
  isBandaging: false,
  bandageProgress: 0,

  activeSlot: 0,
  activeWeaponId: "lr300",
  activeWeaponName: "ZM LR300 ML",
  activeFireMode: "AUTO",
  magAmmo: 30,
  magSize: 30,
  reserveAmmo: 60,
  isReloading: false,
  reloadProgress: 0,
  adsStage: 0,
  zoomFactor: 1.0,
  currentSpread: 0.006,
  heGrenades: 2,
  smokeGrenades: 1,
  tacGogglesActive: false,
  silencerActive: false,
  laserActive: false,
  hitMarkerTicks: 0,
  hitMarkerHeadshot: false,
  hitMarkerKill: false,
  playerKills: 0,
  slots: [],
  killFeed: [],

  fps: 60,
  tickRate: 125,
  backendLabel: "WebGPU",
  audioMuted: false,
};

export const App: Component = () => {
  let canvasRef!: HTMLCanvasElement;
  let session: GameSession | null = null;

  const isTouchDevice =
    typeof window !== "undefined" &&
    (navigator.maxTouchPoints > 0 || window.matchMedia("(pointer: coarse)").matches);

  const [ready, setReady] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const [loadingLabel, setLoadingLabel] = createSignal<string | null>(
    "Loading Abbey (1:1 Official BSP + Scanned PBR)...",
  );
  const [locked, setLocked] = createSignal(false);
  const [touchActive, setTouchActive] = createSignal(false);
  const [drawerOpen, setDrawerOpen] = createSignal(false);
  const [armoryOpen, setArmoryOpen] = createSignal(false);
  const [sessionRef, setSessionRef] = createSignal<GameSession | null>(null);

  const [hud, setHud] = createSignal<HudTelemetry>(INITIAL_HUD);
  const [activeMapId, setActiveMapId] = createSignal("ut4_abbey");
  const [activeMapName, setActiveMapName] = createSignal("Abbey (ut4_abbey)");
  const [teleporterCount, setTeleporterCount] = createSignal(0);
  const [mapLoading, setMapLoading] = createSignal(false);
  const [mapError, setMapError] = createSignal<string | null>(null);
  const [godMode, setGodMode] = createSignal(false);
  const [noclip, setNoclip] = createSignal(false);
  const [cameraFeedbackEnabled, setCameraFeedbackEnabled] = createSignal(false);

  const [packs, setPacks] = createSignal<TexturePackManifest[]>([]);
  const [activePack, setActivePack] = createSignal<TexturePackManifest | null>(null);
  const [qualityTier, setQualityTier] = createSignal<QualityTier>("high");
  const [modifiers, setModifiers] = createSignal<MaterialLayerModifiers>({
    wetness: 0.06,
    grime: 0.14,
    macroVariation: 0.32,
    normalStrength: 1.15,
    tacGoggles: 0,
  });
  const [physics, setPhysics] = createSignal<PhysicsConfigDto | null>(null);
  const [weaponsCatalog, setWeaponsCatalog] = createSignal<WeaponsCatalogDto | null>(null);
  const [loadout, setLoadout] = createSignal<LoadoutStateDto | null>(null);
  const [controlScheme, setControlScheme] = createSignal<ControlScheme>("urt_classic");
  const [fov, setFov] = createSignal(100);
  const [sensitivity, setSensitivity] = createSignal(0.0022);

  const syncModalBlock = (nextDrawer: boolean, nextArmory: boolean) => {
    session?.setUiModalOpen(nextDrawer || nextArmory);
  };

  const toggleDrawer = () => {
    const next = !drawerOpen();
    setDrawerOpen(next);
    if (next) {
      setArmoryOpen(false);
      session?.exitPointerLock();
    }
    syncModalBlock(next, next ? false : armoryOpen());
  };

  const toggleArmory = () => {
    const next = !armoryOpen();
    setArmoryOpen(next);
    if (next) {
      setDrawerOpen(false);
      session?.exitPointerLock();
      const fresh = session?.getLoadout();
      if (fresh) setLoadout(fresh);
    }
    syncModalBlock(next ? false : drawerOpen(), next);
  };

  const openArmory = () => {
    setDrawerOpen(false);
    setArmoryOpen(true);
    session?.exitPointerLock();
    const fresh = session?.getLoadout();
    if (fresh) setLoadout(fresh);
    syncModalBlock(false, true);
  };

  const closeModals = () => {
    setDrawerOpen(false);
    setArmoryOpen(false);
    syncModalBlock(false, false);
  };

  const enterSandbox = () => {
    session?.unlockAudio();
    closeModals();
    if (isTouchDevice) {
      setTouchActive(true);
    } else {
      session?.requestPointerLock();
    }
  };

  const handleSelectMap = (mapId: string) => {
    if (!session || mapLoading()) return;
    setMapLoading(true);
    setMapError(null);
    session
      .loadMap(mapId)
      .catch((err: unknown) => {
        setMapError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        setMapLoading(false);
      });
  };

  const handleLoadCustomBspJson = (rawJson: string, filename: string) => {
    if (!session) return;
    setMapError(null);
    try {
      session.loadCustomBspJson(rawJson);
    } catch (err: unknown) {
      setMapError(
        `Failed to load ${filename}: ${err instanceof Error ? err.message : String(err)}`,
      );
    }
  };

  onMount(() => {
    session = new GameSession(canvasRef, {
      onHudUpdate: (nextHud) => setHud(nextHud),
      onPointerLockChange: (isLocked) => {
        setLocked(isLocked);
        if (isLocked) {
          closeModals();
        }
      },
      onToggleDrawer: toggleDrawer,
      onToggleArmory: toggleArmory,
      onEscapeModal: closeModals,
      onPackChanged: (pack, mods) => {
        setActivePack(pack);
        setModifiers(mods);
      },
      onModifiersChanged: (mods) => setModifiers(mods),
      onConfigChanged: (cfg) => setPhysics(cfg),
      onLoadoutChanged: (lo) => setLoadout(lo),
      onControlSchemeChanged: (scheme) => setControlScheme(scheme),
      onAudioMuteChanged: (muted) =>
        setHud((prev) => ({ ...prev, audioMuted: muted })),
      onMapChanged: (id, name, tpCount) => {
        setActiveMapId(id);
        setActiveMapName(name);
        setTeleporterCount(tpCount);
      },
      onMapLoadProgress: (label) => setLoadingLabel(label),
      onSandboxFlagsChanged: (god, fly) => {
        setGodMode(god);
        setNoclip(fly);
      },
    });

    session
      .start()
      .then((boot) => {
        setSessionRef(session);
        setPacks(boot.packs);
        setActivePack(boot.activePack);
        setModifiers(boot.modifiers);
        setPhysics(boot.config);
        setWeaponsCatalog(boot.catalog);
        setLoadout(boot.loadout);
        setActiveMapId(boot.activeMapId);
        setActiveMapName(boot.activeMapName);
        setTeleporterCount(boot.teleporterCount);
        setHud((prev) => ({
          ...prev,
          backendLabel: boot.backend,
          activeMapId: boot.activeMapId,
          activeMapName: boot.activeMapName,
          teleporterCount: boot.teleporterCount,
          slots: boot.loadout.slots,
        }));
        setLoadingLabel(null);
        setReady(true);
      })
      .catch((err: unknown) => {
        setLoadingLabel(null);
        setError(err instanceof Error ? err.message : String(err));
      });
  });

  onCleanup(() => {
    session?.dispose();
    session = null;
    setSessionRef(null);
  });

  return (
    <div class="viewport-root">
      <canvas
        ref={canvasRef}
        class="game-canvas"
        onClick={() => {
          if (ready() && !locked() && !drawerOpen() && !armoryOpen()) {
            session?.requestPointerLock();
          }
        }}
      />

      {/* Non-blocking Map / Boot Streaming Indicator */}
      <Show when={loadingLabel() && !error()}>
        {(msg) => (
          <div class={ready() ? "map-loading-toast" : "map-loading-screen"}>
            <div class="map-loading-card">
              <div class="map-loading-spinner" />
              <div class="map-loading-text">
                <strong>UrT HD</strong>
                <span>{msg()}</span>
              </div>
            </div>
          </div>
        )}
      </Show>

      <Show when={ready()}>
        <TacticalHud
          hud={hud()}
          activePackName={activePack()?.name ?? "Photoreal Scanned PBR"}
          presetName={physics()?.preset_name ?? "UrT 4.3 Authentic"}
          drawerOpen={drawerOpen()}
          armoryOpen={armoryOpen()}
          onToggleDrawer={toggleDrawer}
          onToggleArmory={toggleArmory}
          onToggleGodMode={() => session?.toggleGodMode()}
          onToggleNoclip={() => session?.toggleNoclip()}
          onToggleInfiniteStamina={() => session?.toggleInfiniteStamina()}
          onToggleTacGoggles={() => session?.toggleTacGoggles()}
          onToggleAudioMute={() => session?.toggleAudioMuted()}
          onSelectSlot={(slot) => session?.selectWeaponSlot(slot)}
          onResetPeak={() => session?.resetPeakSpeed()}
        />
      </Show>

      {/* Loadout Armory Modal (All 17 Weapons + Grenades + 7 Gear) */}
      <Show when={ready() && armoryOpen() && weaponsCatalog() && loadout()}>
        <ArmoryModal
          catalog={weaponsCatalog()!}
          loadout={loadout()!}
          onEquipWeapon={(id) => session?.equipWeapon(id)}
          onSetGear={(ids) => session?.setGear(ids)}
          onSetGrenadeType={(isSmoke) => session?.setGrenadeType(isSmoke)}
          onClose={closeModals}
          onResumePlay={enterSandbox}
        />
      </Show>

      {/* Maps, Sandbox, Modular PBR Packs & Physics Drawer */}
      <Show when={ready() && drawerOpen() && physics()}>
        {(cfg) => (
          <ControlDrawer
            activeMapId={activeMapId()}
            activeMapName={activeMapName()}
            teleporterCount={teleporterCount()}
            mapLoading={mapLoading()}
            mapError={mapError()}
            godMode={godMode()}
            noclip={noclip()}
            cameraFeedbackEnabled={cameraFeedbackEnabled()}
            posX={hud().posX}
            posY={hud().posY}
            posZ={hud().posZ}
            packs={packs()}
            activePackId={activePack()?.id ?? ""}
            qualityTier={qualityTier()}
            modifiers={modifiers()}
            physics={cfg()}
            controlScheme={controlScheme()}
            fov={fov()}
            sensitivity={sensitivity()}
            onSelectMap={handleSelectMap}
            onLoadCustomBspJson={handleLoadCustomBspJson}
            onToggleGodMode={() => session?.toggleGodMode()}
            onToggleNoclip={() => session?.toggleNoclip()}
            onChangeCameraFeedback={(enabled) => {
              setCameraFeedbackEnabled(enabled);
              session?.setCameraFeedbackEnabled(enabled);
            }}
            onOpenArmory={openArmory}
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
            onChangeControlScheme={(scheme) => session?.setControlScheme(scheme)}
            onChangeFov={(v) => {
              setFov(v);
              session?.setFov(v);
            }}
            onChangeSensitivity={(v) => {
              setSensitivity(v);
              session?.setSensitivity(v);
            }}
            onSaveCheckpoint={() => session?.saveCheckpoint()}
            onLoadCheckpoint={() => session?.loadCheckpoint()}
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

      {/* Mobile Touch Controls */}
      <Show when={ready() && touchActive() && !drawerOpen() && !armoryOpen() && sessionRef()}>
        {(s) => (
          <TouchControls
            input={s().input}
            hud={hud()}
            onOpenArmory={openArmory}
            onToggleGodMode={() => session?.toggleGodMode()}
            onToggleNoclip={() => session?.toggleNoclip()}
            onCyclePack={() => session?.cycleTexturePack()}
            onToggleAds={() => session?.toggleAds()}
            onReload={() => session?.startReload()}
            onThrowGrenade={() => session?.throwGrenade()}
            onBandage={() => session?.startBandage()}
            onSelectSlot={(slot) => session?.selectWeaponSlot(slot)}
          />
        )}
      </Show>

      {/* Click-to-Play Overlay */}
      <Show
        when={
          ready() &&
          !locked() &&
          !touchActive() &&
          !drawerOpen() &&
          !armoryOpen() &&
          !error()
        }
      >
        <div class="play-overlay">
          <div class="play-card">
            <h1>UrT HD — {activeMapName()}</h1>
            <p class="subtitle">
              1:1 Official <strong>Urban Terror 4.3.4</strong> compiled BSP maps (Abbey,
              Casa, Turnpike, Orbital &amp; BST Jumps) with{" "}
              <strong>125Hz Rust/WASM movement &amp; BVH collision</strong>, baked GI
              lightmaps, scanned Poly Haven CC0 PBR materials, HDRI skies, and 17 weapons.
            </p>

            <div class="controls-grid">
              <div class="control-item">
                <span>Move / Strafe</span>
                <span class="kbd">{isTouchDevice ? "LEFT STICK" : "W A S D"}</span>
              </div>
              <div class="control-item">
                <span>Fire / Scope &amp; Knife Throw</span>
                <span class="kbd">{isTouchDevice ? "FIRE / SCOPE" : "LMB / RMB"}</span>
              </div>
              <div class="control-item">
                <span>Sprint / Quiet Walk</span>
                <span class="kbd">
                  {isTouchDevice
                    ? "OUTER STICK"
                    : controlScheme() === "urt_classic"
                      ? "E / SHIFT"
                      : "SHIFT / ALT"}
                </span>
              </div>
              <div class="control-item">
                <span>Jump &amp; 3× Wall-Jump</span>
                <span class="kbd">{isTouchDevice ? "JUMP / UP" : "SPACE / WHEEL"}</span>
              </div>
              <div class="control-item">
                <span>Crouch / Powerslide</span>
                <span class="kbd">{isTouchDevice ? "SLIDE / DN" : "C / CTRL"}</span>
              </div>
              <div class="control-item">
                <span>Free-Fly Noclip / God Mode</span>
                <span class="kbd">{isTouchDevice ? "FLY · GOD" : "V · TOP BAR"}</span>
              </div>
              <div class="control-item">
                <span>17-Weapon Armory / Slots</span>
                <span class="kbd">{isTouchDevice ? "WEP / NEXT" : "B · 1–4 · G"}</span>
              </div>
              <div class="control-item">
                <span>Maps / PBR Packs / TAC</span>
                <span class="kbd">{isTouchDevice ? "TOP BAR" : "TAB · P · T"}</span>
              </div>
            </div>

            <div class="play-cta-row">
              <button class="btn-primary" onClick={enterSandbox}>
                {isTouchDevice
                  ? `Tap to Play · Touch (${hud().backendLabel})`
                  : `Click to Play (${hud().backendLabel} · 125Hz)`}
              </button>
              <button class="hud-btn weapons-btn" onClick={toggleArmory}>
                Weapons [B]
              </button>
              <button class="hud-btn" onClick={toggleDrawer}>
                Maps &amp; Tuner
              </button>
            </div>
          </div>
        </div>
      </Show>
    </div>
  );
};
