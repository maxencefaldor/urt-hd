import * as THREE from "three";
import { simToRenderPos } from "./coords.js";
import { normalizeWeaponId, type WeaponId } from "./viewmodel.js";

export type CharacterTeam = "red" | "blue" | "bot" | "neutral";

export interface CharacterSnapshot {
  /** Stable unique ID (e.g., "bot_0", player peer ID). */
  id: string;
  /** Authoritative position in Quake Units (matches sim-core `PlayerState.pos`). */
  x: number;
  y: number;
  z: number;
  /** Optional velocity in QU/s for procedural walk/run stride cadence. */
  vx?: number;
  vy?: number;
  vz?: number;
  /** Look yaw & pitch in radians (sim-core convention). */
  yaw: number;
  pitch: number;
  /** Current health points. */
  health: number;
  /** Maximum health points (default: 100). */
  maxHealth?: number;
  alive: boolean;
  isCrouched?: boolean;
  isPowersliding?: boolean;
  /** Active weapon ID for third-person weapon silhouette. */
  weaponId?: WeaponId | string;
  team?: CharacterTeam;
  /** Optional floating callsign above the health bar. */
  name?: string;
  /** Set true on a frame/tick when struck to pulse hit-flash highlight. */
  justHit?: boolean;
  /** Optional headshot marker for hotter hit-flash highlight. */
  justHeadshot?: boolean;
  /** Set true on a frame/tick when firing to trigger 3rd-person muzzle flash. */
  justFired?: boolean;
  /** Whether this character is hostile to the local player (drives Tac Goggles thermal color). */
  isEnemy?: boolean;
  /** Show subtle floating health bar above head (default: true). */
  showHealthBar?: boolean;
}

type WeaponSilhouetteClass =
  | "rifle"
  | "smg"
  | "sniper"
  | "shotgun"
  | "lmg"
  | "pistol"
  | "launcher"
  | "knife"
  | "grenade";

interface TeamPalette {
  armor: number;
  uniform: number;
  helmet: number;
  visor: number;
  accent: number;
  darkGear: number;
}

const TEAM_PALETTES: Record<CharacterTeam, TeamPalette> = {
  red: {
    armor: 0x3b2729,
    uniform: 0x4b423b,
    helmet: 0x2d2224,
    visor: 0xff4538,
    accent: 0xc9362b,
    darkGear: 0x1d1f23,
  },
  blue: {
    armor: 0x25354a,
    uniform: 0x344254,
    helmet: 0x1d2b3d,
    visor: 0x36d6ff,
    accent: 0x2b7de0,
    darkGear: 0x1a1e24,
  },
  bot: {
    armor: 0x3a4236,
    uniform: 0x4f4b41,
    helmet: 0x2b3228,
    visor: 0xffb32c,
    accent: 0xd98424,
    darkGear: 0x1e2024,
  },
  neutral: {
    armor: 0x3e444c,
    uniform: 0x52575e,
    helmet: 0x2c3138,
    visor: 0x58e09e,
    accent: 0x7c8a99,
    darkGear: 0x1e2126,
  },
};

function weaponToSilhouetteClass(id?: WeaponId | string): WeaponSilhouetteClass {
  if (!id) return "rifle";
  const w = normalizeWeaponId(id);
  switch (w) {
    case "sr8":
    case "psg1":
      return "sniper";
    case "spas12":
      return "shotgun";
    case "negev":
      return "lmg";
    case "hk69":
      return "launcher";
    case "mp5k":
    case "ump45":
    case "p90":
    case "mac11":
      return "smg";
    case "beretta":
    case "deagle":
    case "glock18":
      return "pistol";
    case "knife":
      return "knife";
    case "he_grenade":
    case "smoke_grenade":
      return "grenade";
    default:
      return "rifle";
  }
}

interface OperatorMaterialEntry {
  mat: THREE.MeshStandardMaterial;
  baseColor: THREE.Color;
  baseEmissive: THREE.Color;
  baseEmissiveIntensity: number;
  isVisor: boolean;
}

interface OperatorRecord {
  id: string;
  team: CharacterTeam;
  isEnemy: boolean;
  weaponClass: WeaponSilhouetteClass;
  name?: string;

  root: THREE.Group;
  pelvisGroup: THREE.Group;
  torsoGroup: THREE.Group;
  headPivot: THREE.Group;
  upperAimPivot: THREE.Group;
  leftLegPivot: THREE.Group;
  rightLegPivot: THREE.Group;
  leftArmPivot: THREE.Group;
  rightArmPivot: THREE.Group;
  weaponMount: THREE.Group;
  muzzleFlashMesh: THREE.Mesh;

  healthBarGroup: THREE.Group;
  healthFillMesh: THREE.Mesh;
  healthFillMat: THREE.MeshBasicMaterial;
  nameSprite: THREE.Sprite | null;

  materials: OperatorMaterialEntry[];
  muzzleFlashMat: THREE.MeshBasicMaterial;

  // Dynamic animation state
  lastSimPos: THREE.Vector3;
  hasPrevPos: boolean;
  stridePhase: number;
  crouchLerp: number;
  deathLerp: number;
  deathTimer: number;
  deathTiltDir: number;
  hitFlashTimer: number;
  hitFlashHeadshot: boolean;
  muzzleFlashTimer: number;
  alive: boolean;
}

interface SharedCharacterGeometries {
  thigh: THREE.BoxGeometry;
  shin: THREE.BoxGeometry;
  boot: THREE.BoxGeometry;
  kneePad: THREE.BoxGeometry;
  pelvis: THREE.BoxGeometry;
  torsoVest: THREE.BoxGeometry;
  chestPouch: THREE.BoxGeometry;
  backpack: THREE.BoxGeometry;
  shoulderPad: THREE.BoxGeometry;
  neck: THREE.CylinderGeometry;
  head: THREE.SphereGeometry;
  helmetDome: THREE.SphereGeometry;
  helmetRim: THREE.CylinderGeometry;
  visor: THREE.BoxGeometry;
  upperArm: THREE.BoxGeometry;
  forearm: THREE.BoxGeometry;
  hand: THREE.BoxGeometry;
  muzzleFlash: THREE.OctahedronGeometry;
  barBg: THREE.PlaneGeometry;
  barFill: THREE.PlaneGeometry;
  weaponBody: THREE.BoxGeometry;
  weaponBarrel: THREE.CylinderGeometry;
  weaponMag: THREE.BoxGeometry;
  weaponScope: THREE.CylinderGeometry;
}

/**
 * Renders articulated PBR Tactical Operator figures for both Arena Combat Bots and
 * Remote Multiplayer Players with exact `sim-core` locational hitbox alignment:
 *  - Standing feet at `-24 QU` (-0.75 m), head top at `+32 QU` (+1.0 m), eyes at `+26 QU` (+0.8125 m)
 *  - Crouched head lowers cleanly to `+16 QU` (+0.50 m)
 *  - Procedural stride cycle, look pitch tracking, 3rd-person weapon silhouettes, hit-flash,
 *    death collapse/fade, floating health bar, and UrT Tac Goggles thermal highlight glow.
 */
export class CharacterManager {
  readonly group = new THREE.Group();

  private readonly geo: SharedCharacterGeometries;
  private readonly records = new Map<string, OperatorRecord>();
  private tacGoggles = 0;

  private readonly tmpColorA = new THREE.Color();
  private readonly tmpColorB = new THREE.Color();
  private readonly hitWhite = new THREE.Color(0xfff3d6);
  private readonly hitHeadColor = new THREE.Color(0xff5238);
  private readonly thermalEnemyBody = new THREE.Color(0xffaa1c);
  private readonly thermalEnemyRim = new THREE.Color(0x38ff8c);
  private readonly thermalAllyBody = new THREE.Color(0x28e8c8);

  constructor(parentScene?: THREE.Scene) {
    this.group.name = "TacticalOperators";
    this.geo = this.createSharedGeometries();
    if (parentScene) {
      parentScene.add(this.group);
    }
  }

  getCharacterCount(): number {
    return this.records.size;
  }

  /** Syncs UrT Tac Goggles thermal highlight glow (0..1) across all live characters. */
  setTacGoggles(amount: number): void {
    this.tacGoggles = Math.max(0, Math.min(1, amount));
  }

  /** Imperatively pulses hit-flash highlight on a specific character ID. */
  triggerHitFlash(id: string, isHeadshot = false): void {
    const rec = this.records.get(id);
    if (!rec) return;
    rec.hitFlashTimer = isHeadshot ? 0.16 : 0.115;
    rec.hitFlashHeadshot = isHeadshot;
  }

  /** Imperatively triggers third-person muzzle flash on a specific character ID. */
  triggerMuzzleFlash(id: string): void {
    const rec = this.records.get(id);
    if (!rec) return;
    rec.muzzleFlashTimer = 0.05;
  }

  /**
   * Synchronizes all Arena Combat Bots and/or Remote Players from authoritative snapshots.
   * Any previously rendered entity not present in `snapshots` is cleanly removed & disposed.
   */
  sync(snapshots: readonly CharacterSnapshot[], frameDt: number, camera?: THREE.Camera): void {
    const dt = Math.min(0.05, Math.max(0.001, frameDt));
    const activeIds = new Set<string>();

    for (const snap of snapshots) {
      activeIds.add(snap.id);
      let rec = this.records.get(snap.id);
      const team: CharacterTeam = snap.team ?? "bot";

      if (!rec) {
        rec = this.createOperator(snap.id, team, snap.isEnemy ?? true, snap.name);
        this.records.set(snap.id, rec);
        this.group.add(rec.root);
      } else if (rec.team !== team) {
        this.applyTeamPalette(rec, team);
      }

      rec.isEnemy = snap.isEnemy ?? true;
      if (snap.name !== rec.name) {
        this.updateNameSprite(rec, snap.name);
      }

      const desiredWeaponClass = weaponToSilhouetteClass(snap.weaponId);
      if (desiredWeaponClass !== rec.weaponClass) {
        this.rebuildThirdPersonWeapon(rec, desiredWeaponClass);
      }

      if (snap.justHit) {
        rec.hitFlashTimer = snap.justHeadshot ? 0.16 : 0.115;
        rec.hitFlashHeadshot = Boolean(snap.justHeadshot);
      }
      if (snap.justFired) {
        rec.muzzleFlashTimer = 0.05;
      }

      this.updateOperatorRecord(rec, snap, dt);
    }

    // Remove departed entities cleanly
    for (const [id, rec] of this.records.entries()) {
      if (!activeIds.has(id)) {
        this.disposeOperator(rec);
        this.records.delete(id);
      }
    }

    if (camera) {
      this.orientBillboards(camera);
    }
  }

  /** Keeps floating health bars facing the active FPS camera (called automatically by `RenderEngine`). */
  orientBillboards(camera: THREE.Camera): void {
    for (const rec of this.records.values()) {
      if (rec.healthBarGroup.visible) {
        rec.healthBarGroup.quaternion.copy(camera.quaternion);
      }
    }
  }

  remove(id: string): void {
    const rec = this.records.get(id);
    if (!rec) return;
    this.disposeOperator(rec);
    this.records.delete(id);
  }

  clear(): void {
    for (const rec of this.records.values()) {
      this.disposeOperator(rec);
    }
    this.records.clear();
  }

  dispose(): void {
    this.clear();
    this.group.removeFromParent();
    for (const g of Object.values(this.geo)) {
      g.dispose();
    }
  }

  private updateOperatorRecord(rec: OperatorRecord, snap: CharacterSnapshot, dt: number): void {
    // 1. Exact sim-core -> Three.js Y-up position & yaw alignment
    simToRenderPos(snap.x, snap.y, snap.z, rec.root.position);
    // Operator local forward is +Z; rotate +Y by (yaw + PI/2) so +Z maps to (cos(yaw), 0, -sin(yaw))
    rec.root.rotation.y = snap.yaw + Math.PI / 2;

    // 2. Estimate horizontal speed for locomotion stride animation
    let horizSpeed = 0;
    if (snap.vx !== undefined && snap.vy !== undefined) {
      horizSpeed = Math.hypot(snap.vx, snap.vy);
    } else if (rec.hasPrevPos) {
      const dx = snap.x - rec.lastSimPos.x;
      const dy = snap.y - rec.lastSimPos.y;
      horizSpeed = Math.hypot(dx, dy) / dt;
    }
    rec.lastSimPos.set(snap.x, snap.y, snap.z);
    rec.hasPrevPos = true;

    const isAlive = snap.alive && snap.health > 0;
    if (isAlive && !rec.alive) {
      // Respawned — snap upright & opaque immediately
      rec.deathLerp = 0;
      rec.deathTimer = 0;
      rec.root.visible = true;
    }
    rec.alive = isAlive;

    // 3. Crouch / Powerslide & Death collapse kinematics
    const targetCrouch = isAlive && (snap.isCrouched || snap.isPowersliding) ? 1 : 0;
    rec.crouchLerp += (targetCrouch - rec.crouchLerp) * Math.min(1, 14 * dt);

    if (!isAlive) {
      rec.deathLerp = Math.min(1, rec.deathLerp + dt * 3.8);
      rec.deathTimer += dt;
    } else {
      rec.deathLerp = Math.max(0, rec.deathLerp - dt * 8);
      rec.deathTimer = 0;
    }

    const crouchDrop = rec.crouchLerp * 0.34;
    const deathEase = 1 - Math.pow(1 - rec.deathLerp, 3);

    // Standing pelvis sits at y = 0.0 (feet at -0.75m, helmet top at +1.00m -> exact 56 QU hull!)
    rec.pelvisGroup.position.set(
      0,
      -crouchDrop * (1 - deathEase) - deathEase * 0.62,
      -deathEase * 0.25,
    );
    rec.pelvisGroup.rotation.set(
      -deathEase * 1.44 + (snap.isPowersliding && isAlive ? -0.35 : 0),
      0,
      deathEase * 0.22 * rec.deathTiltDir,
    );

    // 4. Leg stride cycle & crouch knee tuck
    if (isAlive && horizSpeed > 18 && !snap.isPowersliding) {
      const rate = Math.min(14, 5.5 + (horizSpeed / 220) * 6.0);
      rec.stridePhase += dt * rate;
    } else {
      rec.stridePhase *= Math.exp(-8 * dt);
    }

    const strideAmp = isAlive && !snap.isPowersliding ? Math.min(0.62, horizSpeed / 360) : 0;
    const swing = Math.sin(rec.stridePhase) * strideAmp;
    const crouchBend = rec.crouchLerp * 0.48;
    const slidePose = snap.isPowersliding && isAlive ? 0.72 : 0;

    rec.leftLegPivot.rotation.set(
      swing - crouchBend - slidePose + deathEase * 0.25,
      0,
      deathEase * 0.14,
    );
    rec.rightLegPivot.rotation.set(
      -swing - crouchBend + slidePose * 0.4 + deathEase * 0.18,
      0,
      -deathEase * 0.18,
    );

    // Subtle vertical stride bob & forward torso lean
    const bobY = isAlive ? Math.abs(Math.sin(rec.stridePhase)) * 0.028 * strideAmp : 0;
    rec.torsoGroup.position.y = 0.04 + bobY;
    rec.torsoGroup.rotation.x = rec.crouchLerp * 0.22 + (isAlive ? 0.04 : 0);

    // 5. Head & Aiming Arms pitch tracking
    const clampedPitch = Math.max(-1.25, Math.min(1.25, snap.pitch));
    rec.headPivot.rotation.set(-clampedPitch * 0.85, 0, deathEase * 0.35 * rec.deathTiltDir);
    rec.upperAimPivot.rotation.set(
      isAlive ? -clampedPitch * 0.68 : 0.45 * deathEase,
      0,
      0,
    );
    rec.leftArmPivot.rotation.z = deathEase * 0.65;
    rec.rightArmPivot.rotation.z = -deathEase * 0.55;

    // 6. Floating Health Bar
    const showBar = isAlive && snap.showHealthBar !== false;
    rec.healthBarGroup.visible = showBar;
    if (showBar) {
      const maxHp = Math.max(1, snap.maxHealth ?? 100);
      const hpFrac = Math.max(0, Math.min(1, snap.health / maxHp));
      rec.healthBarGroup.position.set(0, 1.24 - crouchDrop, 0);
      rec.healthFillMesh.scale.x = Math.max(0.001, hpFrac);
      rec.healthFillMesh.position.x = -(1 - hpFrac) * 0.31;

      if (hpFrac > 0.55) {
        rec.healthFillMat.color.setHex(0x38e882);
      } else if (hpFrac > 0.28) {
        rec.healthFillMat.color.setHex(0xf5b82e);
      } else {
        rec.healthFillMat.color.setHex(0xff4545);
      }
    }

    // 7. Third-person muzzle flash decay
    if (rec.muzzleFlashTimer > 0) {
      rec.muzzleFlashTimer = Math.max(0, rec.muzzleFlashTimer - dt);
      rec.muzzleFlashMesh.visible = true;
      rec.muzzleFlashMesh.rotation.z = Math.random() * Math.PI * 2;
      rec.muzzleFlashMesh.scale.setScalar(0.75 + Math.random() * 0.5);
      rec.muzzleFlashMat.opacity = Math.min(1, rec.muzzleFlashTimer / 0.05);
    } else {
      rec.muzzleFlashMesh.visible = false;
    }

    // 8. Hit-flash highlight, Tac Goggles thermal glow & death fade
    if (rec.hitFlashTimer > 0) {
      rec.hitFlashTimer = Math.max(0, rec.hitFlashTimer - dt);
    }
    const hitAlpha = Math.min(1, rec.hitFlashTimer / 0.115);

    // Fade corpse softly after settling on floor for 1.0s
    let bodyOpacity = 1.0;
    if (!isAlive && rec.deathTimer > 1.0) {
      bodyOpacity = Math.max(0.0, 1.0 - (rec.deathTimer - 1.0) / 2.2);
    }
    rec.root.visible = bodyOpacity > 0.02;

    const tac = this.tacGoggles;
    const isThermalHostile = rec.isEnemy;

    for (const entry of rec.materials) {
      const mat = entry.mat;

      // Death opacity fade
      const needsTransparent = bodyOpacity < 0.99;
      if (mat.transparent !== needsTransparent) {
        mat.transparent = needsTransparent;
        mat.needsUpdate = true;
      }
      mat.opacity = bodyOpacity;

      // Base color & emissive
      this.tmpColorA.copy(entry.baseColor);
      this.tmpColorB.copy(entry.baseEmissive);
      let emissiveInt = entry.baseEmissiveIntensity;

      // UrT Tactical Goggles thermal highlight glow (alive operators glow bright thermal amber/emerald!)
      if (tac > 0.01 && isAlive) {
        if (isThermalHostile) {
          this.tmpColorA.lerp(this.thermalEnemyBody, tac * 0.72);
          this.tmpColorB.lerp(entry.isVisor ? this.hitHeadColor : this.thermalEnemyBody, tac * 0.9);
          this.tmpColorB.lerp(this.thermalEnemyRim, tac * 0.22);
          emissiveInt = Math.max(emissiveInt, tac * (entry.isVisor ? 2.4 : 1.15));
        } else {
          this.tmpColorA.lerp(this.thermalAllyBody, tac * 0.6);
          this.tmpColorB.lerp(this.thermalAllyBody, tac * 0.75);
          emissiveInt = Math.max(emissiveInt, tac * 0.85);
        }
      }

      // Crisp hit-flash highlight override
      if (hitAlpha > 0.01) {
        const flashColor = rec.hitFlashHeadshot ? this.hitHeadColor : this.hitWhite;
        this.tmpColorA.lerp(flashColor, hitAlpha * 0.85);
        this.tmpColorB.lerp(flashColor, hitAlpha);
        emissiveInt = Math.max(emissiveInt, hitAlpha * 2.2);
      }

      mat.color.copy(this.tmpColorA);
      mat.emissive.copy(this.tmpColorB);
      mat.emissiveIntensity = emissiveInt;
    }
  }

  private createOperator(
    id: string,
    team: CharacterTeam,
    isEnemy: boolean,
    name?: string,
  ): OperatorRecord {
    const pal = TEAM_PALETTES[team];
    const materials: OperatorMaterialEntry[] = [];

    const makeMat = (
      hex: number,
      roughness: number,
      metalness: number,
      emissiveHex = 0x000000,
      emissiveInt = 0,
      isVisor = false,
    ): THREE.MeshStandardMaterial => {
      const mat = new THREE.MeshStandardMaterial({
        color: hex,
        roughness,
        metalness,
        emissive: emissiveHex,
        emissiveIntensity: emissiveInt,
      });
      materials.push({
        mat,
        baseColor: new THREE.Color(hex),
        baseEmissive: new THREE.Color(emissiveHex),
        baseEmissiveIntensity: emissiveInt,
        isVisor,
      });
      return mat;
    };

    const armorMat = makeMat(pal.armor, 0.7, 0.14);
    const uniformMat = makeMat(pal.uniform, 0.84, 0.04);
    const helmetMat = makeMat(pal.helmet, 0.56, 0.22);
    const visorMat = makeMat(pal.visor, 0.12, 0.45, pal.visor, 0.75, true);
    const accentMat = makeMat(pal.accent, 0.62, 0.12);
    const darkGearMat = makeMat(pal.darkGear, 0.5, 0.65);

    const root = new THREE.Group();
    root.name = `Operator_${id}`;

    const pelvisGroup = new THREE.Group();
    root.add(pelvisGroup);

    const addPart = (
      parent: THREE.Object3D,
      geo: THREE.BufferGeometry,
      mat: THREE.Material,
      x: number,
      y: number,
      z: number,
      rx = 0,
      ry = 0,
      rz = 0,
    ): THREE.Mesh => {
      const mesh = new THREE.Mesh(geo, mat);
      mesh.position.set(x, y, z);
      mesh.rotation.set(rx, ry, rz);
      mesh.castShadow = true;
      mesh.receiveShadow = true;
      parent.add(mesh);
      return mesh;
    };

    // Pelvis / Tactical Utility Belt (centered at y = 0.0 = exact sim pos.z)
    addPart(pelvisGroup, this.geo.pelvis, darkGearMat, 0, -0.02, 0);

    // Legs (hip at y = -0.06 down to boot sole at y = -0.75 = -24 QU)
    const buildLeg = (sideSign: number): THREE.Group => {
      const pivot = new THREE.Group();
      pivot.position.set(sideSign * 0.115, -0.06, 0);
      addPart(pivot, this.geo.thigh, uniformMat, 0, -0.17, 0);
      addPart(pivot, this.geo.kneePad, darkGearMat, 0, -0.34, 0.065);
      addPart(pivot, this.geo.shin, uniformMat, 0, -0.49, -0.01);
      addPart(pivot, this.geo.boot, darkGearMat, 0, -0.64, 0.045);
      return pivot;
    };

    const leftLegPivot = buildLeg(1);
    const rightLegPivot = buildLeg(-1);
    pelvisGroup.add(leftLegPivot);
    pelvisGroup.add(rightLegPivot);

    // Torso & Kevlar Plate Carrier (y = +0.04 .. +0.62)
    const torsoGroup = new THREE.Group();
    torsoGroup.position.set(0, 0.04, 0);
    pelvisGroup.add(torsoGroup);

    addPart(torsoGroup, this.geo.torsoVest, armorMat, 0, 0.27, 0);
    // Chest magazine pouches + tactical accent stripe
    addPart(torsoGroup, this.geo.chestPouch, darkGearMat, -0.075, 0.18, 0.145);
    addPart(torsoGroup, this.geo.chestPouch, darkGearMat, 0.0, 0.18, 0.145);
    addPart(torsoGroup, this.geo.chestPouch, darkGearMat, 0.075, 0.18, 0.145);
    addPart(torsoGroup, this.geo.backpack, darkGearMat, 0, 0.3, -0.165);
    addPart(torsoGroup, this.geo.shoulderPad, accentMat, 0.23, 0.45, 0);
    addPart(torsoGroup, this.geo.shoulderPad, accentMat, -0.23, 0.45, 0);

    // Head & MICH/FAST Ballistic Helmet (eyes at y = +0.81 = +26 QU, top at +1.00 = +32 QU)
    const headPivot = new THREE.Group();
    headPivot.position.set(0, 0.58, 0.01);
    torsoGroup.add(headPivot);

    addPart(headPivot, this.geo.neck, darkGearMat, 0, 0.05, 0);
    addPart(headPivot, this.geo.head, uniformMat, 0, 0.19, 0);
    addPart(headPivot, this.geo.helmetDome, helmetMat, 0, 0.235, -0.01);
    addPart(headPivot, this.geo.helmetRim, helmetMat, 0, 0.225, -0.01);
    addPart(headPivot, this.geo.visor, visorMat, 0, 0.195, 0.115);

    // Aiming Upper Arm & Third-Person Weapon Rig
    const upperAimPivot = new THREE.Group();
    upperAimPivot.position.set(0, 0.46, 0.04);
    torsoGroup.add(upperAimPivot);

    const rightArmPivot = new THREE.Group();
    rightArmPivot.position.set(-0.22, 0, 0);
    addPart(rightArmPivot, this.geo.upperArm, uniformMat, 0, -0.11, 0.05, -0.55, 0, 0);
    addPart(rightArmPivot, this.geo.forearm, armorMat, 0.06, -0.16, 0.22, -1.35, 0.25, 0);
    addPart(rightArmPivot, this.geo.hand, darkGearMat, 0.1, -0.15, 0.34);
    upperAimPivot.add(rightArmPivot);

    const leftArmPivot = new THREE.Group();
    leftArmPivot.position.set(0.22, 0, 0);
    addPart(leftArmPivot, this.geo.upperArm, uniformMat, 0, -0.1, 0.08, -0.75, 0, 0);
    addPart(leftArmPivot, this.geo.forearm, armorMat, -0.14, -0.14, 0.29, -1.35, -0.45, 0);
    addPart(leftArmPivot, this.geo.hand, darkGearMat, -0.24, -0.14, 0.45);
    upperAimPivot.add(leftArmPivot);

    const weaponMount = new THREE.Group();
    weaponMount.position.set(-0.08, -0.12, 0.42);
    upperAimPivot.add(weaponMount);

    const muzzleFlashMat = new THREE.MeshBasicMaterial({
      color: 0xffcf6e,
      transparent: true,
      opacity: 0.9,
      blending: THREE.AdditiveBlending,
      depthWrite: false,
    });
    const muzzleFlashMesh = new THREE.Mesh(this.geo.muzzleFlash, muzzleFlashMat);
    muzzleFlashMesh.visible = false;
    weaponMount.add(muzzleFlashMesh);

    // Floating Subtle Health Bar (billboarded toward camera)
    const healthBarGroup = new THREE.Group();
    healthBarGroup.position.set(0, 1.24, 0);
    root.add(healthBarGroup);

    const bgMat = new THREE.MeshBasicMaterial({
      color: 0x0b0f14,
      transparent: true,
      opacity: 0.68,
      depthWrite: false,
      side: THREE.DoubleSide,
    });
    const bgMesh = new THREE.Mesh(this.geo.barBg, bgMat);
    healthBarGroup.add(bgMesh);

    const healthFillMat = new THREE.MeshBasicMaterial({
      color: 0x38e882,
      transparent: true,
      opacity: 0.92,
      depthWrite: false,
      side: THREE.DoubleSide,
    });
    const healthFillMesh = new THREE.Mesh(this.geo.barFill, healthFillMat);
    healthFillMesh.position.set(0, 0, 0.004);
    healthBarGroup.add(healthFillMesh);

    const rec: OperatorRecord = {
      id,
      team,
      isEnemy,
      weaponClass: "rifle",
      name: undefined,
      root,
      pelvisGroup,
      torsoGroup,
      headPivot,
      upperAimPivot,
      leftLegPivot,
      rightLegPivot,
      leftArmPivot,
      rightArmPivot,
      weaponMount,
      muzzleFlashMesh,
      healthBarGroup,
      healthFillMesh,
      healthFillMat,
      nameSprite: null,
      materials,
      muzzleFlashMat,
      lastSimPos: new THREE.Vector3(),
      hasPrevPos: false,
      stridePhase: Math.random() * Math.PI * 2,
      crouchLerp: 0,
      deathLerp: 0,
      deathTimer: 0,
      deathTiltDir: Math.random() < 0.5 ? -1 : 1,
      hitFlashTimer: 0,
      hitFlashHeadshot: false,
      muzzleFlashTimer: 0,
      alive: true,
    };

    this.rebuildThirdPersonWeapon(rec, "rifle");
    if (name) {
      this.updateNameSprite(rec, name);
    }
    return rec;
  }

  private applyTeamPalette(rec: OperatorRecord, team: CharacterTeam): void {
    rec.team = team;
    const pal = TEAM_PALETTES[team];
    const hexList = [pal.armor, pal.uniform, pal.helmet, pal.visor, pal.accent, pal.darkGear];
    for (let i = 0; i < Math.min(rec.materials.length, hexList.length); i++) {
      const entry = rec.materials[i];
      const hex = hexList[i];
      if (!entry || hex === undefined) continue;
      entry.baseColor.setHex(hex);
      if (entry.isVisor) {
        entry.baseEmissive.setHex(hex);
      }
    }
  }

  private rebuildThirdPersonWeapon(rec: OperatorRecord, cls: WeaponSilhouetteClass): void {
    rec.weaponClass = cls;
    // Remove previous weapon meshes (keeping muzzleFlashMesh attached)
    const toRemove: THREE.Object3D[] = [];
    for (const child of rec.weaponMount.children) {
      if (child !== rec.muzzleFlashMesh) toRemove.push(child);
    }
    for (const c of toRemove) {
      rec.weaponMount.remove(c);
    }

    const gunMat = rec.materials[5]?.mat ?? rec.materials[0]!.mat;
    const accentMat = rec.materials[4]?.mat ?? gunMat;

    const addPart = (
      geo: THREE.BufferGeometry,
      mat: THREE.Material,
      sx: number,
      sy: number,
      sz: number,
      x: number,
      y: number,
      z: number,
      rx = 0,
    ) => {
      const mesh = new THREE.Mesh(geo, mat);
      mesh.scale.set(sx, sy, sz);
      mesh.position.set(x, y, z);
      mesh.rotation.x = rx;
      mesh.castShadow = true;
      rec.weaponMount.add(mesh);
    };

    switch (cls) {
      case "sniper":
        addPart(this.geo.weaponBody, gunMat, 0.06, 0.09, 0.52, 0, 0, 0.08);
        addPart(this.geo.weaponBarrel, gunMat, 0.018, 0.55, 0.018, 0, 0.02, 0.54, Math.PI / 2);
        addPart(this.geo.weaponScope, accentMat, 0.026, 0.3, 0.026, 0, 0.085, 0.08, Math.PI / 2);
        rec.muzzleFlashMesh.position.set(0, 0.02, 0.85);
        break;
      case "lmg":
        addPart(this.geo.weaponBody, gunMat, 0.095, 0.11, 0.52, 0, 0, 0.1);
        addPart(this.geo.weaponBarrel, gunMat, 0.022, 0.38, 0.022, 0, 0.02, 0.48, Math.PI / 2);
        addPart(this.geo.weaponMag, accentMat, 0.14, 0.14, 0.14, 0, -0.1, 0.08);
        rec.muzzleFlashMesh.position.set(0, 0.02, 0.7);
        break;
      case "shotgun":
        addPart(this.geo.weaponBody, gunMat, 0.065, 0.095, 0.42, 0, 0, 0.08);
        addPart(this.geo.weaponBarrel, gunMat, 0.024, 0.46, 0.024, 0, 0.025, 0.44, Math.PI / 2);
        addPart(this.geo.weaponBarrel, accentMat, 0.02, 0.4, 0.02, 0, -0.015, 0.4, Math.PI / 2);
        rec.muzzleFlashMesh.position.set(0, 0.025, 0.7);
        break;
      case "launcher":
        addPart(this.geo.weaponBody, gunMat, 0.08, 0.1, 0.25, 0, 0, 0.02);
        addPart(this.geo.weaponBarrel, accentMat, 0.044, 0.38, 0.044, 0, 0.03, 0.25, Math.PI / 2);
        rec.muzzleFlashMesh.position.set(0, 0.03, 0.48);
        break;
      case "smg":
        addPart(this.geo.weaponBody, gunMat, 0.06, 0.085, 0.32, 0, 0, 0.06);
        addPart(this.geo.weaponBarrel, gunMat, 0.016, 0.16, 0.016, 0, 0.01, 0.26, Math.PI / 2);
        addPart(this.geo.weaponMag, gunMat, 0.03, 0.19, 0.045, 0, -0.11, 0.1);
        rec.muzzleFlashMesh.position.set(0, 0.01, 0.38);
        break;
      case "pistol":
        addPart(this.geo.weaponBody, gunMat, 0.04, 0.06, 0.22, 0, 0.02, 0.1);
        addPart(this.geo.weaponMag, gunMat, 0.036, 0.1, 0.05, 0, -0.05, 0.02);
        rec.muzzleFlashMesh.position.set(0, 0.02, 0.24);
        break;
      case "knife":
        addPart(this.geo.weaponBody, accentMat, 0.018, 0.05, 0.24, 0, 0.02, 0.14);
        rec.muzzleFlashMesh.position.set(0, 0.02, 0.28);
        break;
      case "grenade":
        addPart(this.geo.weaponMag, accentMat, 0.09, 0.1, 0.09, 0, 0, 0.08);
        rec.muzzleFlashMesh.position.set(0, 0, 0.15);
        break;
      case "rifle":
      default:
        addPart(this.geo.weaponBody, gunMat, 0.065, 0.095, 0.44, 0, 0, 0.08);
        addPart(this.geo.weaponBarrel, gunMat, 0.018, 0.32, 0.018, 0, 0.02, 0.42, Math.PI / 2);
        addPart(this.geo.weaponMag, gunMat, 0.035, 0.16, 0.075, 0, -0.1, 0.14, 0.18);
        rec.muzzleFlashMesh.position.set(0, 0.02, 0.62);
        break;
    }
  }

  private updateNameSprite(rec: OperatorRecord, name?: string): void {
    rec.name = name;
    if (rec.nameSprite) {
      rec.healthBarGroup.remove(rec.nameSprite);
      const smat = rec.nameSprite.material as THREE.SpriteMaterial;
      smat.map?.dispose();
      smat.dispose();
      rec.nameSprite = null;
    }
    if (!name || typeof document === "undefined") return;

    const canvas = document.createElement("canvas");
    canvas.width = 256;
    canvas.height = 56;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    ctx.clearRect(0, 0, canvas.width, canvas.height);
    ctx.font = "700 28px Inter, system-ui, -apple-system, sans-serif";
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillStyle = "rgba(8, 12, 18, 0.72)";
    ctx.fillText(name.slice(0, 16), 130, 30);
    ctx.fillStyle = "#f2f6fb";
    ctx.fillText(name.slice(0, 16), 128, 28);

    const tex = new THREE.CanvasTexture(canvas);
    tex.colorSpace = THREE.SRGBColorSpace;
    const mat = new THREE.SpriteMaterial({ map: tex, transparent: true, depthWrite: false });
    const sprite = new THREE.Sprite(mat);
    sprite.position.set(0, 0.14, 0);
    sprite.scale.set(0.88, 0.2, 1);
    rec.healthBarGroup.add(sprite);
    rec.nameSprite = sprite;
  }

  private disposeOperator(rec: OperatorRecord): void {
    rec.root.removeFromParent();
    for (const entry of rec.materials) {
      entry.mat.dispose();
    }
    rec.muzzleFlashMat.dispose();
    rec.healthFillMat.dispose();
    for (const child of rec.healthBarGroup.children) {
      if (child instanceof THREE.Mesh && child.material !== rec.healthFillMat) {
        (child.material as THREE.Material).dispose();
      }
    }
    if (rec.nameSprite) {
      const smat = rec.nameSprite.material as THREE.SpriteMaterial;
      smat.map?.dispose();
      smat.dispose();
    }
  }

  private createSharedGeometries(): SharedCharacterGeometries {
    return {
      thigh: new THREE.BoxGeometry(0.15, 0.34, 0.16),
      shin: new THREE.BoxGeometry(0.125, 0.32, 0.135),
      boot: new THREE.BoxGeometry(0.135, 0.11, 0.24),
      kneePad: new THREE.BoxGeometry(0.13, 0.11, 0.05),
      pelvis: new THREE.BoxGeometry(0.36, 0.14, 0.22),
      torsoVest: new THREE.BoxGeometry(0.4, 0.52, 0.25),
      chestPouch: new THREE.BoxGeometry(0.06, 0.12, 0.055),
      backpack: new THREE.BoxGeometry(0.28, 0.34, 0.12),
      shoulderPad: new THREE.BoxGeometry(0.11, 0.14, 0.2),
      neck: new THREE.CylinderGeometry(0.065, 0.075, 0.1, 10),
      head: new THREE.SphereGeometry(0.115, 14, 12),
      helmetDome: new THREE.SphereGeometry(0.138, 14, 10, 0, Math.PI * 2, 0, Math.PI * 0.58),
      helmetRim: new THREE.CylinderGeometry(0.138, 0.142, 0.045, 14, 1, true),
      visor: new THREE.BoxGeometry(0.18, 0.062, 0.045),
      upperArm: new THREE.BoxGeometry(0.115, 0.24, 0.115),
      forearm: new THREE.BoxGeometry(0.095, 0.24, 0.095),
      hand: new THREE.BoxGeometry(0.085, 0.085, 0.095),
      muzzleFlash: new THREE.OctahedronGeometry(0.09, 0),
      barBg: new THREE.PlaneGeometry(0.66, 0.082),
      barFill: new THREE.PlaneGeometry(0.62, 0.052),
      weaponBody: new THREE.BoxGeometry(1, 1, 1),
      weaponBarrel: new THREE.CylinderGeometry(1, 1, 1, 8),
      weaponMag: new THREE.BoxGeometry(1, 1, 1),
      weaponScope: new THREE.CylinderGeometry(1, 1, 1, 8),
    };
  }
}
