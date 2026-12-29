import { createMemo, createSignal, For, Show, type Component } from "solid-js";
import type {
  MaterialLayerModifiers,
  QualityTier,
  TexturePackManifest,
} from "@urt-hd/material-system";
import { MAP_CATALOG, type PhysicsConfigDto } from "../gameLoop.js";
import type { ControlScheme } from "../input.js";

interface ControlDrawerProps {
  activeMapId: string;
  activeMapName: string;
  teleporterCount: number;
  mapLoading: boolean;
  mapError: string | null;
  godMode: boolean;
  noclip: boolean;
  cameraFeedbackEnabled: boolean;
  posX: number;
  posY: number;
  posZ: number;
  packs: TexturePackManifest[];
  activePackId: string;
  qualityTier: QualityTier;
  modifiers: MaterialLayerModifiers;
  physics: PhysicsConfigDto;
  controlScheme: ControlScheme;
  fov: number;
  sensitivity: number;
  onSelectMap: (mapId: string) => void;
  onLoadCustomBspJson: (rawJson: string, filename: string) => void;
  onToggleGodMode: () => void;
  onToggleNoclip: () => void;
  onChangeCameraFeedback: (enabled: boolean) => void;
  onOpenArmory: () => void;
  onSelectPack: (packId: string) => void;
  onSelectQuality: (tier: QualityTier) => void;
  onChangeModifiers: (partial: Partial<MaterialLayerModifiers>) => void;
  onSelectPhysicsPreset: (id: "urt_authentic" | "urt_jump_mode" | "quake3_classic") => void;
  onPatchPhysics: (partial: Partial<PhysicsConfigDto>) => void;
  onChangeControlScheme: (scheme: ControlScheme) => void;
  onChangeFov: (fov: number) => void;
  onChangeSensitivity: (sens: number) => void;
  onSaveCheckpoint: () => void;
  onLoadCheckpoint: () => void;
  onRespawn: () => void;
}

const QUALITY_TIERS: { id: QualityTier; label: string }[] = [
  { id: "low", label: "Low (128)" },
  { id: "medium", label: "Med (256)" },
  { id: "high", label: "High (512)" },
  { id: "ultra", label: "Ultra" },
];

export const ControlDrawer: Component<ControlDrawerProps> = (props) => {
  const [tab, setTab] = createSignal<"maps" | "materials" | "physics">("maps");
  let bspFileInput!: HTMLInputElement;

  // Present Photoreal Scanned PBR (Poly Haven CC0) first among modular PBR packs
  const orderedPacks = createMemo(() => {
    const list = [...props.packs];
    list.sort((a, b) => {
      if (a.id === "photoreal-pbr") return -1;
      if (b.id === "photoreal-pbr") return 1;
      return 0;
    });
    return list;
  });

  const handleFileChange = (e: Event) => {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    file
      .text()
      .then((raw) => {
        props.onLoadCustomBspJson(raw, file.name);
      })
      .finally(() => {
        input.value = "";
      });
  };

  return (
    <aside class="drawer">
      <div class="drawer-tabs">
        <button
          class={tab() === "maps" ? "drawer-tab active" : "drawer-tab"}
          onClick={() => setTab("maps")}
        >
          Maps &amp; Sandbox
        </button>
        <button
          class={tab() === "materials" ? "drawer-tab active" : "drawer-tab"}
          onClick={() => setTab("materials")}
        >
          PBR ({props.packs.length})
        </button>
        <button
          class={tab() === "physics" ? "drawer-tab active" : "drawer-tab"}
          onClick={() => setTab("physics")}
        >
          Physics
        </button>
      </div>

      <div class="drawer-body">
        {/* TAB 1: Official 1:1 UrT Maps, Sandbox Cheats & Custom BSP Loader */}
        <Show when={tab() === "maps"}>
          <div>
            <div class="section-title">Official 1:1 UrT Maps &amp; Sandbox</div>
            <For each={MAP_CATALOG}>
              {(entry) => {
                const active = () => props.activeMapId === entry.id;
                return (
                  <button
                    class={active() ? "pack-card active" : "pack-card"}
                    disabled={props.mapLoading}
                    onClick={() => props.onSelectMap(entry.id)}
                  >
                    <div class="pack-card-head-row">
                      <span class="pack-card-name">{entry.name}</span>
                      <div class="map-card-pills">
                        <Show when={active() && props.teleporterCount > 0}>
                          <span class="map-tp-pill">
                            {props.teleporterCount} teleporters
                          </span>
                        </Show>
                        <Show when={active()}>
                          <span class="map-live-pill">ACTIVE</span>
                        </Show>
                      </div>
                    </div>
                    <div class="pack-card-desc">{entry.tagline}</div>
                  </button>
                );
              }}
            </For>
            <Show when={props.mapLoading}>
              <div class="map-status-msg">
                Streaming 1:1 BSP geometry, BVH collision &amp; baked GI lightmaps...
              </div>
            </Show>
            <Show when={props.mapError}>
              {(err) => <div class="map-error-msg">{err()}</div>}
            </Show>
          </div>

          <div>
            <div class="section-title">Sandbox Exploration &amp; Cheats</div>
            <div class="drawer-action-grid">
              <button
                class={props.godMode ? "hud-btn god-active" : "hud-btn"}
                onClick={props.onToggleGodMode}
              >
                {props.godMode ? "GOD MODE: ON" : "GOD MODE: OFF"}
              </button>
              <button
                class={props.noclip ? "hud-btn fly-active" : "hud-btn"}
                onClick={props.onToggleNoclip}
              >
                {props.noclip ? "FLY NOCLIP: ON" : "FLY NOCLIP [V]"}
              </button>
            </div>
            <div class="sandbox-coords-box">
              <div class="sandbox-meta-row">
                <span>
                  MAP: <strong>{props.activeMapName}</strong>
                </span>
                <Show when={props.teleporterCount > 0}>
                  <span class="map-tp-pill">{props.teleporterCount} teleporters</span>
                </Show>
              </div>
              <span>
                POS: <strong>{Math.round(props.posX)}</strong>,{" "}
                <strong>{Math.round(props.posY)}</strong>,{" "}
                <strong>{Math.round(props.posZ)}</strong> QU
              </span>
            </div>
            <button
              class="btn-primary"
              style={{ width: "100%", "margin-top": "8px" }}
              onClick={props.onOpenArmory}
            >
              Open 17-Weapon Armory [B]
            </button>
          </div>

          <div>
            <div class="section-title">Import Custom BSP / Arena JSON</div>
            <div class="bsp-upload-box">
              <p class="pack-card-desc" style={{ "margin-bottom": "8px" }}>
                Load any compiled <code>crates/bsp-loader</code> JSON (e.g.{" "}
                <code>ut42_bstjumps_u2.json</code>) with native BVH collision, baked
                lightmaps &amp; teleporters directly into WebGPU.
              </p>
              <input
                ref={bspFileInput}
                type="file"
                accept=".json,application/json"
                style={{ display: "none" }}
                onChange={handleFileChange}
              />
              <button
                class="hud-btn"
                style={{ width: "100%" }}
                onClick={() => bspFileInput.click()}
              >
                Load BSP / Arena JSON File...
              </button>
            </div>
          </div>
        </Show>

        {/* TAB 2: Modular PBR Texture Packs & Live TSL Modifiers */}
        <Show when={tab() === "materials"}>
          <div>
            <div class="section-title">
              Hot-Swappable PBR Packs ({orderedPacks().length}) · Cycle [P]
            </div>
            <For each={orderedPacks()}>
              {(pack, index) => (
                <button
                  class={pack.id === props.activePackId ? "pack-card active" : "pack-card"}
                  onClick={() => props.onSelectPack(pack.id)}
                >
                  <div class="pack-card-name">
                    #{index() + 1} · {pack.name}
                  </div>
                  <div class="pack-card-desc">{pack.tagline}</div>
                </button>
              )}
            </For>
          </div>

          <div>
            <div class="section-title">Texture Resolution Tier</div>
            <div class="chip-row">
              <For each={QUALITY_TIERS}>
                {(tier) => (
                  <button
                    class={tier.id === props.qualityTier ? "chip active" : "chip"}
                    onClick={() => props.onSelectQuality(tier.id)}
                  >
                    {tier.label}
                  </button>
                )}
              </For>
            </div>
          </div>

          <div>
            <div class="section-title">Live TSL Surface Layers (Zero Recompile)</div>

            <div class="slider-row">
              <div class="slider-head">
                <span>Tac Goggles Thermal / NVG [T]</span>
                <span class="slider-val">
                  {Math.round(props.modifiers.tacGoggles * 100)}%
                </span>
              </div>
              <input
                type="range"
                min="0"
                max="1"
                step="0.02"
                value={props.modifiers.tacGoggles}
                onInput={(e) =>
                  props.onChangeModifiers({
                    tacGoggles: parseFloat(e.currentTarget.value),
                  })
                }
              />
            </div>

            <div class="slider-row">
              <div class="slider-head">
                <span>Rain Wetness &amp; Puddles</span>
                <span class="slider-val">{Math.round(props.modifiers.wetness * 100)}%</span>
              </div>
              <input
                type="range"
                min="0"
                max="1"
                step="0.02"
                value={props.modifiers.wetness}
                onInput={(e) =>
                  props.onChangeModifiers({ wetness: parseFloat(e.currentTarget.value) })
                }
              />
            </div>

            <div class="slider-row">
              <div class="slider-head">
                <span>Architectural Grime</span>
                <span class="slider-val">{Math.round(props.modifiers.grime * 100)}%</span>
              </div>
              <input
                type="range"
                min="0"
                max="1"
                step="0.02"
                value={props.modifiers.grime}
                onInput={(e) =>
                  props.onChangeModifiers({ grime: parseFloat(e.currentTarget.value) })
                }
              />
            </div>

            <div class="slider-row">
              <div class="slider-head">
                <span>Anti-Tiling Macro Variation</span>
                <span class="slider-val">
                  {Math.round(props.modifiers.macroVariation * 100)}%
                </span>
              </div>
              <input
                type="range"
                min="0"
                max="1"
                step="0.02"
                value={props.modifiers.macroVariation}
                onInput={(e) =>
                  props.onChangeModifiers({
                    macroVariation: parseFloat(e.currentTarget.value),
                  })
                }
              />
            </div>

            <div class="slider-row">
              <div class="slider-head">
                <span>Normal Map Micro-Relief</span>
                <span class="slider-val">{props.modifiers.normalStrength.toFixed(2)}×</span>
              </div>
              <input
                type="range"
                min="0"
                max="2"
                step="0.05"
                value={props.modifiers.normalStrength}
                onInput={(e) =>
                  props.onChangeModifiers({
                    normalStrength: parseFloat(e.currentTarget.value),
                  })
                }
              />
            </div>
          </div>
        </Show>

        {/* TAB 3: 125Hz UrT Physics & Control Scheme */}
        <Show when={tab() === "physics"}>
          <div>
            <div class="section-title">Control Scheme</div>
            <div class="chip-row">
              <button
                class={props.controlScheme === "urt_classic" ? "chip active" : "chip"}
                onClick={() => props.onChangeControlScheme("urt_classic")}
              >
                UrT Classic (E Sprint / Shift Walk)
              </button>
              <button
                class={props.controlScheme === "modern_fps" ? "chip active" : "chip"}
                onClick={() => props.onChangeControlScheme("modern_fps")}
              >
                Modern FPS (Shift Sprint / Alt Walk)
              </button>
            </div>
          </div>

          <div>
            <div class="section-title">Movement Presets</div>
            <div class="chip-row">
              <button
                class={
                  props.physics.preset_name.includes("4.3") ? "chip active" : "chip"
                }
                onClick={() => props.onSelectPhysicsPreset("urt_authentic")}
              >
                UrT 4.3 Authentic
              </button>
              <button
                class={
                  props.physics.preset_name.includes("Jump Mode") ? "chip active" : "chip"
                }
                onClick={() => props.onSelectPhysicsPreset("urt_jump_mode")}
              >
                UrT Jump Mode
              </button>
              <button
                class={
                  props.physics.preset_name.includes("Quake III") ? "chip active" : "chip"
                }
                onClick={() => props.onSelectPhysicsPreset("quake3_classic")}
              >
                Quake III (320)
              </button>
            </div>
          </div>

          <div>
            <div class="section-title">Core Rules &amp; Camera Parity</div>
            <label class="toggle-row">
              <span>Infinite Stamina (g_stamina 2)</span>
              <input
                type="checkbox"
                checked={props.physics.infinite_stamina}
                onChange={(e) =>
                  props.onPatchPhysics({ infinite_stamina: e.currentTarget.checked })
                }
              />
            </label>
            <label class="toggle-row">
              <span>Hold-Space Auto-Hop</span>
              <input
                type="checkbox"
                checked={props.physics.auto_hop_on_hold}
                onChange={(e) =>
                  props.onPatchPhysics({ auto_hop_on_hold: e.currentTarget.checked })
                }
              />
            </label>
            <label class="toggle-row">
              <span>Camera Tilt &amp; FOV Kick (Off = Pure UrT 4.3.4)</span>
              <input
                type="checkbox"
                checked={props.cameraFeedbackEnabled}
                onChange={(e) =>
                  props.onChangeCameraFeedback(e.currentTarget.checked)
                }
              />
            </label>
            <label class="toggle-row">
              <span>Ledge-Grab / Mantle</span>
              <input
                type="checkbox"
                checked={props.physics.ledge_grab_enabled}
                onChange={(e) =>
                  props.onPatchPhysics({ ledge_grab_enabled: e.currentTarget.checked })
                }
              />
            </label>
            <label class="toggle-row">
              <span>Legacy Q3 SnapVector Velocity</span>
              <input
                type="checkbox"
                checked={props.physics.snap_velocity_q3}
                onChange={(e) =>
                  props.onPatchPhysics({ snap_velocity_q3: e.currentTarget.checked })
                }
              />
            </label>
          </div>

          <div>
            <div class="section-title">Live Constants (QU / s)</div>

            <div class="slider-row">
              <div class="slider-head">
                <span>Gravity (g_gravity)</span>
                <span class="slider-val">{Math.round(props.physics.gravity)}</span>
              </div>
              <input
                type="range"
                min="300"
                max="1100"
                step="10"
                value={props.physics.gravity}
                onInput={(e) =>
                  props.onPatchPhysics({ gravity: parseFloat(e.currentTarget.value) })
                }
              />
            </div>

            <div class="slider-row">
              <div class="slider-head">
                <span>Sprint Speed</span>
                <span class="slider-val">{Math.round(props.physics.sprint_speed)}</span>
              </div>
              <input
                type="range"
                min="220"
                max="380"
                step="5"
                value={props.physics.sprint_speed}
                onInput={(e) =>
                  props.onPatchPhysics({ sprint_speed: parseFloat(e.currentTarget.value) })
                }
              />
            </div>

            <div class="slider-row">
              <div class="slider-head">
                <span>Air Accelerate (PM_Accelerate)</span>
                <span class="slider-val">{props.physics.air_accelerate.toFixed(2)}</span>
              </div>
              <input
                type="range"
                min="0.5"
                max="3.0"
                step="0.05"
                value={props.physics.air_accelerate}
                onInput={(e) =>
                  props.onPatchPhysics({
                    air_accelerate: parseFloat(e.currentTarget.value),
                  })
                }
              />
            </div>

            <div class="slider-row">
              <div class="slider-head">
                <span>Powerslide Friction</span>
                <span class="slider-val">{props.physics.powerslide_friction.toFixed(2)}</span>
              </div>
              <input
                type="range"
                min="0.5"
                max="4.0"
                step="0.05"
                value={props.physics.powerslide_friction}
                onInput={(e) =>
                  props.onPatchPhysics({
                    powerslide_friction: parseFloat(e.currentTarget.value),
                  })
                }
              />
            </div>

            <div class="slider-row">
              <div class="slider-head">
                <span>Wall-Jump Normal Push</span>
                <span class="slider-val">
                  {Math.round(props.physics.wall_jump_normal_push)}
                </span>
              </div>
              <input
                type="range"
                min="160"
                max="340"
                step="5"
                value={props.physics.wall_jump_normal_push}
                onInput={(e) =>
                  props.onPatchPhysics({
                    wall_jump_normal_push: parseFloat(e.currentTarget.value),
                  })
                }
              />
            </div>
          </div>

          <div>
            <div class="section-title">Camera, Checkpoints &amp; Respawn</div>
            <div class="slider-row">
              <div class="slider-head">
                <span>Base FOV</span>
                <span class="slider-val">{props.fov}°</span>
              </div>
              <input
                type="range"
                min="80"
                max="118"
                step="1"
                value={props.fov}
                onInput={(e) => props.onChangeFov(parseInt(e.currentTarget.value, 10))}
              />
            </div>
            <div class="slider-row">
              <div class="slider-head">
                <span>Mouse Sensitivity</span>
                <span class="slider-val">{(props.sensitivity * 1000).toFixed(1)}</span>
              </div>
              <input
                type="range"
                min="0.0006"
                max="0.005"
                step="0.0001"
                value={props.sensitivity}
                onInput={(e) => props.onChangeSensitivity(parseFloat(e.currentTarget.value))}
              />
            </div>
            <div class="drawer-action-grid">
              <button class="hud-btn" onClick={props.onSaveCheckpoint}>
                Save CP [F5]
              </button>
              <button class="hud-btn" onClick={props.onLoadCheckpoint}>
                Load CP [F6]
              </button>
            </div>
            <button
              class="hud-btn"
              style={{ width: "100%", "margin-top": "8px" }}
              onClick={props.onRespawn}
            >
              Respawn at Spawn [Backspace]
            </button>
          </div>
        </Show>
      </div>
    </aside>
  );
};
