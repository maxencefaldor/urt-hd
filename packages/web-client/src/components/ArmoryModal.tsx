import { createMemo, createSignal, For, Show, type Component } from "solid-js";
import type {
  LoadoutStateDto,
  WeaponCatalogEntryDto,
  WeaponsCatalogDto,
} from "../gameLoop.js";

interface ArmoryModalProps {
  catalog: WeaponsCatalogDto;
  loadout: LoadoutStateDto;
  onEquipWeapon: (weaponId: string) => void;
  onSetGear: (gearIds: string[]) => void;
  onSetGrenadeType: (isSmoke: boolean) => void;
  onClose: () => void;
  onResumePlay: () => void;
}

type ArmoryTab = "primary" | "secondary" | "sidearm" | "melee_launcher";

const ARMORY_TABS: { id: ArmoryTab; label: string; slotHint: string }[] = [
  { id: "primary", label: "Primary", slotHint: "[1]" },
  { id: "secondary", label: "Secondary", slotHint: "[2]" },
  { id: "sidearm", label: "Sidearm", slotHint: "[3]" },
  { id: "melee_launcher", label: "Melee & Launcher", slotHint: "[4 / 1]" },
];

function computeRpm(intervalTicks: number): number {
  return Math.round((125 / Math.max(1, intervalTicks)) * 60);
}

export const ArmoryModal: Component<ArmoryModalProps> = (props) => {
  const [tab, setTab] = createSignal<ArmoryTab>("primary");

  const filteredWeapons = createMemo<WeaponCatalogEntryDto[]>(() => {
    const all = props.catalog.weapons;
    switch (tab()) {
      case "primary":
        return all.filter((w) => w.category === "Primary");
      case "secondary":
        return all.filter((w) => w.category === "Secondary");
      case "sidearm":
        return all.filter((w) => w.category === "Sidearm");
      case "melee_launcher":
        return all.filter((w) => w.category === "Melee" || w.category === "Launcher");
    }
  });

  const tabCount = (id: ArmoryTab): number => {
    const all = props.catalog.weapons;
    switch (id) {
      case "primary":
        return all.filter((w) => w.category === "Primary").length;
      case "secondary":
        return all.filter((w) => w.category === "Secondary").length;
      case "sidearm":
        return all.filter((w) => w.category === "Sidearm").length;
      case "melee_launcher":
        return all.filter((w) => w.category === "Melee" || w.category === "Launcher").length;
    }
  };

  const isEquipped = (weaponId: string): boolean => {
    const lo = props.loadout;
    return (
      lo.primary === weaponId ||
      lo.secondary === weaponId ||
      lo.sidearm === weaponId ||
      (weaponId === "knife" && lo.active_slot === 3)
    );
  };

  const isActiveHand = (weaponId: string): boolean => {
    const active = props.loadout.slots.find((s) => s.slot === props.loadout.active_slot);
    return active?.weapon_id === weaponId;
  };

  const toggleGearItem = (gearId: string) => {
    const current = props.loadout.gear;
    if (current.includes(gearId)) {
      props.onSetGear(current.filter((id) => id !== gearId));
      return;
    }
    if (current.length < 3) {
      props.onSetGear([...current, gearId]);
    } else {
      // Smoothly rotate oldest item out when picking a 4th item so selection is always 1-click
      props.onSetGear([...current.slice(1), gearId]);
    }
  };

  return (
    <div
      class="armory-overlay"
      onClick={(e) => {
        if (e.target === e.currentTarget) props.onClose();
      }}
    >
      <div class="armory-modal">
        {/* Header */}
        <div class="armory-header">
          <div>
            <div class="armory-title-row">
              <h2>UrT Tactical Armory</h2>
              <span class="armory-badge">17 WEAPONS · 7 GEAR</span>
            </div>
            <p class="armory-subtitle">
              Equipping any weapon or attachment updates the 125Hz simulation and 3D PBR
              viewmodel immediately.
            </p>
          </div>
          <div class="armory-header-actions">
            <button class="btn-primary armory-resume-btn" onClick={props.onResumePlay}>
              Deploy &amp; Resume
            </button>
            <button class="hud-btn" onClick={props.onClose}>
              Close [B]
            </button>
          </div>
        </div>

        {/* Active Loadout Strip */}
        <div class="armory-loadout-strip">
          <For each={props.loadout.slots}>
            {(slot) => (
              <div
                class={
                  slot.slot === props.loadout.active_slot
                    ? "loadout-chip active"
                    : "loadout-chip"
                }
              >
                <span class="loadout-chip-slot">[{slot.slot + 1}]</span>
                <span class="loadout-chip-name">{slot.name}</span>
              </div>
            )}
          </For>
          <div class="loadout-chip">
            <span class="loadout-chip-slot">[G]</span>
            <span class="loadout-chip-name">
              {props.loadout.grenade === "smoke" ? "Smoke Grenade" : "HE Frag"}
            </span>
          </div>
        </div>

        {/* Main 2-Column Content */}
        <div class="armory-body">
          {/* Left: 17 Weapons Catalog */}
          <div class="armory-weapons-col">
            <div class="armory-tabs">
              <For each={ARMORY_TABS}>
                {(t) => (
                  <button
                    class={tab() === t.id ? "armory-tab active" : "armory-tab"}
                    onClick={() => setTab(t.id)}
                  >
                    <span>{t.label}</span>
                    <span class="armory-tab-meta">
                      {tabCount(t.id)} · {t.slotHint}
                    </span>
                  </button>
                )}
              </For>
            </div>

            <div class="armory-weapon-grid">
              <For each={filteredWeapons()}>
                {(w) => {
                  const equipped = () => isEquipped(w.str_id);
                  const inHand = () => isActiveHand(w.str_id);
                  const rpm = computeRpm(w.fire_interval_ticks);
                  const dmgPct = Math.min(
                    100,
                    Math.round(((w.damage_torso * w.pellets) / 140) * 100),
                  );
                  const rofPct = Math.min(100, Math.round((rpm / 1050) * 100));
                  const penPct = Math.round(w.penetration_power * 100);

                  return (
                    <button
                      class={
                        inHand()
                          ? "weapon-card active"
                          : equipped()
                            ? "weapon-card equipped"
                            : "weapon-card"
                      }
                      onClick={() => props.onEquipWeapon(w.str_id)}
                    >
                      <div class="weapon-card-head">
                        <div>
                          <div class="weapon-card-name">{w.name}</div>
                          <div class="weapon-card-tags">
                            <span class="wtag">{w.supported_fire_modes.join(" / ")}</span>
                            <Show when={w.scope_levels.length > 0}>
                              <span class="wtag cyan">
                                {w.scope_levels.map((z) => `${z}×`).join("/")} SCOPE
                              </span>
                            </Show>
                            <Show when={w.silencer_compatible}>
                              <span class="wtag">SUPP</span>
                            </Show>
                            <Show when={w.laser_compatible}>
                              <span class="wtag">LASER</span>
                            </Show>
                            <Show when={w.is_projectile}>
                              <span class="wtag amber">40MM HE</span>
                            </Show>
                          </div>
                        </div>
                        <Show when={inHand()} fallback={
                          <Show when={equipped()}>
                            <span class="weapon-state-pill">SLOTTED</span>
                          </Show>
                        }>
                          <span class="weapon-state-pill active">EQUIPPED</span>
                        </Show>
                      </div>

                      <div class="weapon-stats">
                        <div class="wstat-row">
                          <span class="wstat-lbl">DMG</span>
                          <div class="wstat-bar">
                            <div class="wstat-fill dmg" style={{ width: `${dmgPct}%` }} />
                          </div>
                          <span class="wstat-val">
                            {Math.round(w.damage_head)}/{Math.round(w.damage_torso)}
                            {w.pellets > 1 ? `×${w.pellets}` : ""}
                          </span>
                        </div>

                        <div class="wstat-row">
                          <span class="wstat-lbl">ROF</span>
                          <div class="wstat-bar">
                            <div class="wstat-fill rof" style={{ width: `${rofPct}%` }} />
                          </div>
                          <span class="wstat-val">{rpm} RPM</span>
                        </div>

                        <div class="wstat-row">
                          <span class="wstat-lbl">PEN</span>
                          <div class="wstat-bar">
                            <div class="wstat-fill pen" style={{ width: `${penPct}%` }} />
                          </div>
                          <span class="wstat-val">{penPct}%</span>
                        </div>

                        <div class="wstat-footer">
                          <span>
                            MAG:{" "}
                            <strong>
                              {w.str_id === "knife"
                                ? `${w.mag_size} Throw`
                                : `${w.mag_size} / ${w.mag_size * w.reserve_mags}`}
                            </strong>
                          </span>
                          <span>
                            MOBILITY: <strong>{Math.round(w.weight_speed_mult * 100)}%</strong>
                          </span>
                        </div>
                      </div>
                    </button>
                  );
                }}
              </For>
            </div>
          </div>

          {/* Right: Grenades & 7 Tactical Gear Toggles (up to 3 active) */}
          <div class="armory-gear-col">
            <div class="armory-section">
              <div class="section-title">Primary Grenade [G]</div>
              <div class="grenade-grid">
                <button
                  class={
                    props.loadout.grenade === "he" ? "grenade-card active" : "grenade-card"
                  }
                  onClick={() => props.onSetGrenadeType(false)}
                >
                  <div class="grenade-name">HE Frag</div>
                  <div class="grenade-desc">High-explosive blast &amp; wall-bounce</div>
                </button>
                <button
                  class={
                    props.loadout.grenade === "smoke"
                      ? "grenade-card active"
                      : "grenade-card"
                  }
                  onClick={() => props.onSetGrenadeType(true)}
                >
                  <div class="grenade-name">Smoke Canister</div>
                  <div class="grenade-desc">18s volumetric sightline obscurant</div>
                </button>
              </div>
            </div>

            <div class="armory-section">
              <div class="gear-header-row">
                <span class="section-title" style={{ "margin-bottom": "0" }}>
                  Tactical Gear
                </span>
                <span class="gear-count-pill">{props.loadout.gear.length} / 3 ACTIVE</span>
              </div>

              <div class="gear-list">
                <For each={props.catalog.gear}>
                  {(item) => {
                    const active = () => props.loadout.gear.includes(item.id);
                    return (
                      <button
                        class={active() ? "gear-card active" : "gear-card"}
                        onClick={() => toggleGearItem(item.id)}
                      >
                        <div class="gear-card-top">
                          <span class="gear-name">{item.name}</span>
                          <span class={active() ? "gear-check active" : "gear-check"}>
                            {active() ? "ON" : "OFF"}
                          </span>
                        </div>
                        <div class="gear-desc">{item.description}</div>
                      </button>
                    );
                  }}
                </For>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};
