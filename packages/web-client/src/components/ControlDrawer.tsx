import { createSignal, For, Show, type Component } from "solid-js";
import type {
  MaterialLayerModifiers,
  QualityTier,
  TexturePackManifest,
} from "@urt-hd/material-system";
import type { PhysicsConfigDto } from "../gameLoop.js";

interface ControlDrawerProps {
  packs: TexturePackManifest[];
  activePackId: string;
  qualityTier: QualityTier;
  modifiers: MaterialLayerModifiers;
  physics: PhysicsConfigDto;
  fov: number;
  sensitivity: number;
  onSelectPack: (packId: string) => void;
  onSelectQuality: (tier: QualityTier) => void;
  onChangeModifiers: (partial: Partial<MaterialLayerModifiers>) => void;
  onSelectPhysicsPreset: (id: "urt_authentic" | "urt_jump_mode" | "quake3_classic") => void;
  onPatchPhysics: (partial: Partial<PhysicsConfigDto>) => void;
  onChangeFov: (fov: number) => void;
  onChangeSensitivity: (sens: number) => void;
  onRespawn: () => void;
}

const QUALITY_TIERS: { id: QualityTier; label: string }[] = [
  { id: "low", label: "Low (128)" },
  { id: "medium", label: "Med (256)" },
  { id: "high", label: "High (512)" },
  { id: "ultra", label: "Ultra" },
];

export const ControlDrawer: Component<ControlDrawerProps> = (props) => {
  const [tab, setTab] = createSignal<"materials" | "physics">("materials");

  return (
    <aside class="drawer">
      <div class="drawer-tabs">
        <button
          class={tab() === "materials" ? "drawer-tab active" : "drawer-tab"}
          onClick={() => setTab("materials")}
        >
          Modular PBR Packs
        </button>
        <button
          class={tab() === "physics" ? "drawer-tab active" : "drawer-tab"}
          onClick={() => setTab("physics")}
        >
          125Hz UrT Physics
        </button>
      </div>

      <div class="drawer-body">
        <Show when={tab() === "materials"}>
          <div>
            <div class="section-title">Hot-Swappable Texture Packs</div>
            <For each={props.packs}>
              {(pack, index) => (
                <button
                  class={pack.id === props.activePackId ? "pack-card active" : "pack-card"}
                  onClick={() => props.onSelectPack(pack.id)}
                >
                  <div class="pack-card-name">
                    [{index() + 1}] {pack.name}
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
                <span>Rain Wetness & Puddles</span>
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

        <Show when={tab() === "physics"}>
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
            <div class="section-title">Core Rules</div>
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
            <div class="section-title">Camera & Aim</div>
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
            <button class="hud-btn" style={{ width: "100%" }} onClick={props.onRespawn}>
              Respawn at Arena Center [R]
            </button>
          </div>
        </Show>
      </div>
    </aside>
  );
};
