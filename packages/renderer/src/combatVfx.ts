import * as THREE from "three";
import { QU_TO_METERS, simToRenderDir, simToRenderPos, type SimVec3 } from "./coords.js";

export type ImpactSurfaceKind = "stone" | "metal" | "wood" | "ice" | "flesh";
export type DecalSurfaceKind = "stone" | "metal" | "wood" | "ice" | "scorch";
export type ProjectileKind = "he_grenade" | "smoke_grenade" | "hk69_grenade" | "thrown_knife";

export interface TracerOptions {
  /** Hex color for tracer core (default: 0xffe49e). */
  color?: number;
  /** Visual duration in seconds (default: 0.085). */
  durationSec?: number;
  /** Beam thickness in meters (default: 0.016). */
  thicknessMeters?: number;
}

export interface ImpactOptions {
  /** Spawn surface-aligned persistent bullet-hole decal when surface !== "flesh" (default: true). */
  createDecal?: boolean;
  /** Particle burst multiplier (e.g., 1.5 for headshots or high-caliber rifles). */
  intensity?: number;
  /** Custom bullet-hole decal diameter in meters. */
  decalSizeMeters?: number;
}

export interface ProjectileSnapshot {
  id: string | number;
  kind: ProjectileKind | string;
  /** Authoritative position in Quake Units (sim-core space). */
  x: number;
  y: number;
  z: number;
  /** Optional velocity in QU/s (used for shell alignment & knife/grenade spin). */
  vx?: number;
  vy?: number;
  vz?: number;
}

export interface SmokeCloudSnapshot {
  id: string | number;
  /** Center position in Quake Units. */
  x: number;
  y: number;
  z: number;
  /** Radius in Quake Units (typical UrT smoke ~128–160 QU = 4–5m). */
  radiusQu: number;
  /** Optional normalized visibility/lifecycle strength (0..1). */
  opacity?: number;
  /** Optional elapsed age in seconds (for smooth bloom-in expansion). */
  ageSec?: number;
}

interface TracerSlot {
  active: boolean;
  age: number;
  duration: number;
  start: THREE.Vector3;
  end: THREE.Vector3;
  totalLen: number;
  thickness: number;
  mesh: THREE.Mesh;
  mat: THREE.MeshBasicMaterial;
}

interface ParticleSlot {
  active: boolean;
  age: number;
  life: number;
  pos: THREE.Vector3;
  vel: THREE.Vector3;
  gravity: number;
  drag: number;
  size: number;
  color: THREE.Color;
}

interface ExplosionFlashSlot {
  active: boolean;
  age: number;
  duration: number;
  maxRadius: number;
  mesh: THREE.Mesh;
  mat: THREE.MeshBasicMaterial;
}

interface ProjectileRecord {
  id: string;
  kind: ProjectileKind;
  group: THREE.Group;
  lastPos: THREE.Vector3;
  spinAngle: number;
  trailAccum: number;
}

interface SmokePuffDef {
  mesh: THREE.Mesh;
  mat: THREE.MeshLambertMaterial;
  baseOffset: THREE.Vector3;
  baseScale: number;
  phase: number;
  driftSpeed: number;
  baseOpacity: number;
}

interface SmokeCloudRecord {
  id: string;
  group: THREE.Group;
  puffs: SmokePuffDef[];
  age: number;
  maxDuration: number | null; // null when driven externally by syncSmokeClouds()
  radiusMeters: number;
  targetOpacity: number;
}

const MAX_TRACERS = 64;
const MAX_DECALS = 128;
const MAX_PARTICLES = 512;
const MAX_EXPLOSION_FLASHES = 6;
const PUFFS_PER_SMOKE_CLOUD = 16;

const LOCAL_X = new THREE.Vector3(1, 0, 0);
const LOCAL_Y = new THREE.Vector3(0, 1, 0);
const LOCAL_Z = new THREE.Vector3(0, 0, 1);

function normalizeProjectileKind(kind: string): ProjectileKind {
  const k = kind.toLowerCase();
  if (k.includes("smoke")) return "smoke_grenade";
  if (k.includes("hk69") || k.includes("40mm") || k.includes("shell") || k.includes("rocket")) {
    return "hk69_grenade";
  }
  if (k.includes("knife")) return "thrown_knife";
  return "he_grenade";
}

/**
 * Zero-GC pooled Combat VFX Manager for UrT HD:
 *  - Fast fading glowing bullet tracers (64-slot ring pool)
 *  - Persistent surface-aligned bullet-hole & blast-scorch decals (128-slot ring buffer, zero Z-fighting)
 *  - Single-draw-call InstancedMesh impact sparks, concrete/wood/ice debris, blood bursts & HE explosions (512 particles)
 *  - Live airborne projectiles (HE Grenades, Smoke Grenades, HK69 40mm shells, spinning Thrown Knives)
 *  - Multi-puff volumetric tactical smoke clouds that genuinely obscure sightlines!
 */
export class CombatVfxManager {
  readonly group = new THREE.Group();

  // 1. Pooled Bullet Tracers
  private readonly tracers: TracerSlot[] = [];
  private tracerCursor = 0;
  private readonly tracerGeo: THREE.CylinderGeometry;

  // 2. Pooled Persistent Bullet-Hole Decals (128 ring buffer, zero GC)
  private readonly decalMeshes: THREE.Mesh[] = [];
  private decalCursor = 0;
  private readonly decalGeo: THREE.PlaneGeometry;
  private readonly decalMaterials: Record<DecalSurfaceKind, THREE.MeshBasicMaterial>;

  // 3. Single-draw-call InstancedMesh Particles (512 slots)
  private readonly particleInstancedMesh: THREE.InstancedMesh;
  private readonly particles: ParticleSlot[] = [];
  private particleCursor = 0;
  private readonly particleGeo: THREE.BoxGeometry;
  private readonly particleMat: THREE.MeshBasicMaterial;

  // 4. Pooled HE Explosion Flash + Single Always-Visible Shared PointLight (zero WebGPU shader recompiles!)
  private readonly explosionFlashes: ExplosionFlashSlot[] = [];
  private readonly explosionLight: THREE.PointLight;
  private explosionCursor = 0;
  private readonly explosionGeo: THREE.SphereGeometry;

  // 5. Live Airborne Projectiles
  private readonly projectileRoot = new THREE.Group();
  private readonly projectiles = new Map<string, ProjectileRecord>();
  private readonly projMats: {
    olive: THREE.MeshStandardMaterial;
    heBand: THREE.MeshStandardMaterial;
    smokeCan: THREE.MeshStandardMaterial;
    smokeBand: THREE.MeshStandardMaterial;
    steel: THREE.MeshStandardMaterial;
    brass: THREE.MeshStandardMaterial;
    darkPolymer: THREE.MeshStandardMaterial;
    bladeChrome: THREE.MeshStandardMaterial;
  };

  // 6. Volumetric Tactical Smoke Clouds
  private readonly smokeRoot = new THREE.Group();
  private readonly smokeClouds = new Map<string, SmokeCloudRecord>();
  private readonly smokePuffGeo: THREE.PlaneGeometry;
  private readonly smokePuffTex: THREE.Texture;
  private localSmokeSeq = 1;

  // Scratch vectors/matrices (zero hot-path allocations)
  private readonly tmpA = new THREE.Vector3();
  private readonly tmpB = new THREE.Vector3();
  private readonly tmpDir = new THREE.Vector3();
  private readonly tmpQuat = new THREE.Quaternion();
  private readonly tmpSpinQuat = new THREE.Quaternion();
  private readonly tmpEuler = new THREE.Euler();
  private readonly tmpScale = new THREE.Vector3();
  private readonly tmpMat4 = new THREE.Matrix4();
  private readonly tmpColor = new THREE.Color();

  constructor(parentScene?: THREE.Scene) {
    this.group.name = "CombatVfx";
    this.group.add(this.projectileRoot);
    this.group.add(this.smokeRoot);

    // --- 1. Initialize 64 Bullet Tracer pool ---
    this.tracerGeo = new THREE.CylinderGeometry(0.5, 0.5, 1.0, 6, 1, true);
    for (let i = 0; i < MAX_TRACERS; i++) {
      const mat = new THREE.MeshBasicMaterial({
        color: 0xffe49e,
        transparent: true,
        opacity: 0,
        blending: THREE.AdditiveBlending,
        depthWrite: false,
      });
      const mesh = new THREE.Mesh(this.tracerGeo, mat);
      mesh.visible = false;
      mesh.frustumCulled = false;
      this.group.add(mesh);
      this.tracers.push({
        active: false,
        age: 0,
        duration: 0.085,
        start: new THREE.Vector3(),
        end: new THREE.Vector3(),
        totalLen: 0,
        thickness: 0.016,
        mesh,
        mat,
      });
    }

    // --- 2. Initialize 128 Persistent Bullet-Hole Decal ring buffer ---
    this.decalGeo = new THREE.PlaneGeometry(1, 1);
    this.decalMaterials = {
      stone: this.createDecalMaterial("stone"),
      metal: this.createDecalMaterial("metal"),
      wood: this.createDecalMaterial("wood"),
      ice: this.createDecalMaterial("ice"),
      scorch: this.createDecalMaterial("scorch"),
    };
    for (let i = 0; i < MAX_DECALS; i++) {
      const mesh = new THREE.Mesh(this.decalGeo, this.decalMaterials.stone);
      mesh.visible = false;
      mesh.renderOrder = 2;
      this.group.add(mesh);
      this.decalMeshes.push(mesh);
    }

    // --- 3. Initialize 512 InstancedMesh Particles ---
    this.particleGeo = new THREE.BoxGeometry(1, 1, 1);
    this.particleMat = new THREE.MeshBasicMaterial({
      color: 0xffffff,
      transparent: true,
      opacity: 0.92,
      depthWrite: false,
    });
    this.particleInstancedMesh = new THREE.InstancedMesh(
      this.particleGeo,
      this.particleMat,
      MAX_PARTICLES,
    );
    this.particleInstancedMesh.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
    this.particleInstancedMesh.frustumCulled = false;

    const zeroMat = new THREE.Matrix4().makeScale(0, 0, 0);
    const white = new THREE.Color(0xffffff);
    for (let i = 0; i < MAX_PARTICLES; i++) {
      this.particleInstancedMesh.setMatrixAt(i, zeroMat);
      this.particleInstancedMesh.setColorAt(i, white);
      this.particles.push({
        active: false,
        age: 0,
        life: 0.5,
        pos: new THREE.Vector3(),
        vel: new THREE.Vector3(),
        gravity: 9.8,
        drag: 2.0,
        size: 0.04,
        color: new THREE.Color(0xffffff),
      });
    }
    this.particleInstancedMesh.instanceMatrix.needsUpdate = true;
    if (this.particleInstancedMesh.instanceColor) {
      this.particleInstancedMesh.instanceColor.needsUpdate = true;
    }
    this.group.add(this.particleInstancedMesh);

    // --- 4. Initialize Explosion Flash pool + single permanently visible PointLight ---
    this.explosionLight = new THREE.PointLight(0xff9b38, 0, 22, 1.8);
    this.explosionLight.visible = true;
    this.group.add(this.explosionLight);

    this.explosionGeo = new THREE.SphereGeometry(1, 14, 12);
    for (let i = 0; i < MAX_EXPLOSION_FLASHES; i++) {
      const mat = new THREE.MeshBasicMaterial({
        color: 0xffa438,
        transparent: true,
        opacity: 0,
        blending: THREE.AdditiveBlending,
        depthWrite: false,
      });
      const mesh = new THREE.Mesh(this.explosionGeo, mat);
      mesh.visible = false;
      this.group.add(mesh);
      this.explosionFlashes.push({
        active: false,
        age: 0,
        duration: 0.34,
        maxRadius: 2.4,
        mesh,
        mat,
      });
    }

    // --- 5. Shared Projectile PBR Materials ---
    this.projMats = {
      olive: new THREE.MeshStandardMaterial({ color: 0x4b5940, roughness: 0.62, metalness: 0.18 }),
      heBand: new THREE.MeshStandardMaterial({ color: 0xebb82c, roughness: 0.4, metalness: 0.2 }),
      smokeCan: new THREE.MeshStandardMaterial({ color: 0x525a64, roughness: 0.46, metalness: 0.65 }),
      smokeBand: new THREE.MeshStandardMaterial({ color: 0x46c8ee, roughness: 0.38, metalness: 0.2 }),
      steel: new THREE.MeshStandardMaterial({ color: 0x737d8a, roughness: 0.28, metalness: 0.9 }),
      brass: new THREE.MeshStandardMaterial({ color: 0xc99c3c, roughness: 0.25, metalness: 0.88 }),
      darkPolymer: new THREE.MeshStandardMaterial({ color: 0x202328, roughness: 0.72, metalness: 0.1 }),
      bladeChrome: new THREE.MeshStandardMaterial({ color: 0xd4dce4, roughness: 0.16, metalness: 0.96 }),
    };

    // --- 6. Volumetric Smoke Puff Geometry & Soft Radial Cloud Texture ---
    this.smokePuffGeo = new THREE.PlaneGeometry(2.0, 2.0);
    this.smokePuffTex = this.createSmokePuffTexture();

    if (parentScene) {
      parentScene.add(this.group);
    }
  }

  /** Spawns a fast fading glowing bullet tracer in Three.js render coordinates (meters). */
  spawnTracer(
    startRender: THREE.Vector3,
    endRender: THREE.Vector3,
    options: TracerOptions = {},
  ): void {
    const slot = this.tracers[this.tracerCursor]!;
    this.tracerCursor = (this.tracerCursor + 1) % MAX_TRACERS;

    slot.start.copy(startRender);
    slot.end.copy(endRender);
    slot.totalLen = startRender.distanceTo(endRender);
    if (slot.totalLen < 0.05) return;

    slot.active = true;
    slot.age = 0;
    slot.duration = options.durationSec ?? 0.085;
    slot.thickness = options.thicknessMeters ?? 0.016;
    slot.mat.color.setHex(options.color ?? 0xffe49e);
    slot.mat.opacity = 0.95;

    this.tmpDir.subVectors(endRender, startRender).normalize();
    slot.mesh.quaternion.setFromUnitVectors(LOCAL_Y, this.tmpDir);
    slot.mesh.visible = true;
    this.positionTracerSlot(slot, 0);
  }

  /** Convenience wrapper converting sim-core QU coordinates directly to a bullet tracer. */
  spawnTracerSim(startSim: SimVec3, endSim: SimVec3, options?: TracerOptions): void {
    simToRenderPos(startSim.x, startSim.y, startSim.z, this.tmpA);
    simToRenderPos(endSim.x, endSim.y, endSim.z, this.tmpB);
    this.spawnTracer(this.tmpA, this.tmpB, options);
  }

  /** Places a persistent surface-aligned bullet-hole or scorch decal (128-slot ring buffer, zero Z-fighting). */
  spawnDecal(
    posRender: THREE.Vector3,
    normalRender: THREE.Vector3,
    surface: DecalSurfaceKind = "stone",
    sizeMeters?: number,
  ): void {
    const slotIndex = this.decalCursor;
    const mesh = this.decalMeshes[slotIndex]!;
    this.decalCursor = (this.decalCursor + 1) % MAX_DECALS;

    this.tmpDir.copy(normalRender);
    if (this.tmpDir.lengthSq() < 1e-6) {
      this.tmpDir.set(0, 1, 0);
    } else {
      this.tmpDir.normalize();
    }

    // Offset slightly along hit normal (+ staggered micro-layer) so overlapping decals never Z-fight
    const normalOffset = 0.0065 + (slotIndex % 8) * 0.0005;
    mesh.position.copy(posRender).addScaledVector(this.tmpDir, normalOffset);

    this.tmpQuat.setFromUnitVectors(LOCAL_Z, this.tmpDir);
    this.tmpSpinQuat.setFromAxisAngle(LOCAL_Z, Math.random() * Math.PI * 2);
    mesh.quaternion.copy(this.tmpQuat).multiply(this.tmpSpinQuat);

    const defaultSize = surface === "scorch" ? 1.85 : 0.14 + Math.random() * 0.05;
    const size = sizeMeters ?? defaultSize;
    mesh.scale.set(size, size, 1);
    mesh.material = this.decalMaterials[surface];
    mesh.visible = true;
  }

  /** Sim-core QU wrapper for persistent surface-aligned bullet decals. */
  spawnDecalSim(
    posSim: SimVec3,
    normalSim: SimVec3,
    surface: DecalSurfaceKind = "stone",
    sizeMeters?: number,
  ): void {
    simToRenderPos(posSim.x, posSim.y, posSim.z, this.tmpA);
    simToRenderDir(normalSim.x, normalSim.y, normalSim.z, this.tmpB).normalize();
    this.spawnDecal(this.tmpA, this.tmpB, surface, sizeMeters);
  }

  /** Spawns surface-specific sparks / concrete debris / wood splinters / ice shards / blood spray (+ optional decal). */
  spawnImpact(
    posRender: THREE.Vector3,
    normalRender: THREE.Vector3,
    surface: ImpactSurfaceKind = "stone",
    options: ImpactOptions = {},
  ): void {
    this.tmpDir.copy(normalRender);
    if (this.tmpDir.lengthSq() < 1e-6) {
      this.tmpDir.set(0, 1, 0);
    } else {
      this.tmpDir.normalize();
    }

    const intensity = Math.max(0.4, Math.min(3.0, options.intensity ?? 1.0));

    if (surface !== "flesh" && options.createDecal !== false) {
      this.spawnDecal(posRender, this.tmpDir, surface, options.decalSizeMeters);
    }

    const count = Math.round((surface === "metal" ? 16 : surface === "flesh" ? 18 : 12) * intensity);
    for (let i = 0; i < count; i++) {
      let colorHex = 0xb8b2a6;
      let speed = 2.0 + Math.random() * 3.8;
      let gravity = 11.5;
      let drag = 1.6;
      let size = 0.024 + Math.random() * 0.024;
      let life = 0.25 + Math.random() * 0.3;

      switch (surface) {
        case "metal":
          colorHex = Math.random() < 0.65 ? 0xffcb52 : 0xfff3c4;
          speed = 3.5 + Math.random() * 6.5;
          gravity = 13.0;
          drag = 0.8;
          size = 0.016 + Math.random() * 0.018;
          life = 0.16 + Math.random() * 0.22;
          break;
        case "wood":
          colorHex = Math.random() < 0.5 ? 0xa87a4a : 0x7a542f;
          speed = 1.8 + Math.random() * 3.4;
          gravity = 10.5;
          drag = 2.0;
          size = 0.022 + Math.random() * 0.026;
          life = 0.28 + Math.random() * 0.28;
          break;
        case "ice":
          colorHex = Math.random() < 0.6 ? 0xb5f0ff : 0xffffff;
          speed = 2.2 + Math.random() * 4.5;
          gravity = 11.0;
          drag = 1.2;
          size = 0.02 + Math.random() * 0.022;
          life = 0.24 + Math.random() * 0.24;
          break;
        case "flesh":
          colorHex = Math.random() < 0.7 ? 0xb5141c : 0x6e080e;
          speed = 1.4 + Math.random() * 3.6;
          gravity = 10.0;
          drag = 2.8;
          size = 0.026 + Math.random() * 0.032;
          life = 0.22 + Math.random() * 0.26;
          break;
        case "stone":
        default:
          colorHex = Math.random() < 0.55 ? 0xc2bcb0 : 0x7c7870;
          speed = 1.6 + Math.random() * 3.5;
          gravity = i % 3 === 0 ? -0.4 : 11.5; // mix rising concrete dust + falling chips
          drag = i % 3 === 0 ? 3.5 : 1.5;
          size = i % 3 === 0 ? 0.055 + Math.random() * 0.045 : 0.02 + Math.random() * 0.02;
          life = 0.28 + Math.random() * 0.34;
          break;
      }

      this.emitParticle(
        posRender,
        this.tmpDir,
        speed * intensity,
        0.78,
        gravity,
        drag,
        size,
        life,
        colorHex,
      );
    }
  }

  /** Sim-core QU wrapper for surface impact particles & decals. */
  spawnImpactSim(
    posSim: SimVec3,
    normalSim: SimVec3,
    surface: ImpactSurfaceKind = "stone",
    options?: ImpactOptions,
  ): void {
    simToRenderPos(posSim.x, posSim.y, posSim.z, this.tmpA);
    simToRenderDir(normalSim.x, normalSim.y, normalSim.z, this.tmpB).normalize();
    this.spawnImpact(this.tmpA, this.tmpB, surface, options);
  }

  /** Triggers a dramatic HE Grenade / HK69 40mm explosion burst (flash, PointLight, scorch decal & 48 embers/debris). */
  spawnExplosion(posRender: THREE.Vector3, radiusMeters = 3.2): void {
    // 1. Expanding fiery shockwave flash + dynamic PointLight
    const flash = this.explosionFlashes[this.explosionCursor]!;
    this.explosionCursor = (this.explosionCursor + 1) % MAX_EXPLOSION_FLASHES;
    flash.active = true;
    flash.age = 0;
    flash.duration = 0.36;
    flash.maxRadius = Math.max(1.4, radiusMeters * 0.82);
    flash.mesh.position.copy(posRender);
    flash.mesh.scale.setScalar(0.25);
    flash.mesh.visible = true;
    flash.mat.opacity = 0.95;
    this.explosionLight.position.copy(posRender);
    this.explosionLight.intensity = 28;

    // 2. Ground blast scorch decal slightly beneath blast if near floor/surface
    this.tmpB.set(0, 1, 0);
    this.spawnDecal(posRender, this.tmpB, "scorch", Math.max(1.6, radiusMeters * 0.72));

    // 3. Burst of fiery sparks, glowing embers, and dark shrapnel/smoke chunks
    const upDir = this.tmpDir.set(0, 1, 0);
    for (let i = 0; i < 48; i++) {
      const isEmber = i < 24;
      const isSmoke = i >= 36;
      const colorHex = isEmber
        ? Math.random() < 0.5
          ? 0xffb838
          : 0xff5a1f
        : isSmoke
          ? 0x2c2a28
          : 0x6b655c;
      const speed = isSmoke ? 1.8 + Math.random() * 2.5 : 4.2 + Math.random() * 8.5;
      const gravity = isSmoke ? -1.4 : 12.0;
      const drag = isSmoke ? 2.4 : 1.1;
      const size = isSmoke ? 0.14 + Math.random() * 0.16 : 0.035 + Math.random() * 0.045;
      const life = isSmoke ? 0.65 + Math.random() * 0.55 : 0.3 + Math.random() * 0.45;
      this.emitParticle(posRender, upDir, speed, 1.4, gravity, drag, size, life, colorHex);
    }
  }

  /** Sim-core QU wrapper for HE Grenade / HK69 explosions. */
  spawnExplosionSim(posSim: SimVec3, radiusQu = 128): void {
    simToRenderPos(posSim.x, posSim.y, posSim.z, this.tmpA);
    this.spawnExplosion(this.tmpA, radiusQu * QU_TO_METERS);
  }

  /**
   * Synchronizes airborne simulation projectiles:
   *  - HE Grenades (`"he_grenade"`)
   *  - Smoke Grenades (`"smoke_grenade"`)
   *  - HK69 40mm shells (`"hk69_grenade"`)
   *  - Spinning Thrown Combat Knives (`"thrown_knife"`)
   */
  syncProjectiles(snapshots: readonly ProjectileSnapshot[], frameDt: number): void {
    const dt = Math.min(0.05, Math.max(0.001, frameDt));
    const activeIds = new Set<string>();

    for (const snap of snapshots) {
      const id = String(snap.id);
      activeIds.add(id);

      let rec = this.projectiles.get(id);
      const kind = normalizeProjectileKind(snap.kind);
      if (!rec) {
        rec = this.createProjectileRecord(id, kind);
        this.projectiles.set(id, rec);
        this.projectileRoot.add(rec.group);
      }

      simToRenderPos(snap.x, snap.y, snap.z, this.tmpA);

      // Compute travel velocity vector (from snapshot vel or delta pos)
      if (snap.vx !== undefined && snap.vy !== undefined && snap.vz !== undefined) {
        simToRenderDir(snap.vx, snap.vy, snap.vz, this.tmpDir);
      } else {
        this.tmpDir.subVectors(this.tmpA, rec.lastPos).divideScalar(dt);
      }
      rec.lastPos.copy(this.tmpA);
      rec.group.position.copy(this.tmpA);

      const speedSq = this.tmpDir.lengthSq();
      if (rec.kind === "hk69_grenade") {
        // 40mm shell points nose-first along velocity + emits subtle smoke wisp trail
        if (speedSq > 0.01) {
          this.tmpDir.normalize();
          rec.group.quaternion.setFromUnitVectors(LOCAL_Z, this.tmpDir);
        }
        rec.trailAccum += dt;
        if (rec.trailAccum > 0.025) {
          rec.trailAccum = 0;
          this.emitParticle(this.tmpA, LOCAL_Y, 0.35, 1.0, -0.5, 3.0, 0.065, 0.25, 0xc8c4ba);
        }
      } else if (rec.kind === "thrown_knife") {
        // Iconic UrT spinning thrown combat knife: orient heading along travel, spin rapidly end-over-end!
        rec.spinAngle += dt * 24.0;
        if (speedSq > 0.01) {
          this.tmpDir.normalize();
          this.tmpQuat.setFromUnitVectors(LOCAL_Z, this.tmpDir);
          this.tmpSpinQuat.setFromAxisAngle(LOCAL_X, rec.spinAngle);
          rec.group.quaternion.copy(this.tmpQuat).multiply(this.tmpSpinQuat);
        } else {
          rec.group.rotation.x += dt * 20;
        }
      } else {
        // HE & Smoke canisters tumble smoothly through the air
        rec.group.rotation.x += dt * 7.5;
        rec.group.rotation.z += dt * 5.2;
      }
    }

    for (const [id, rec] of this.projectiles.entries()) {
      if (!activeIds.has(id)) {
        this.disposeProjectileRecord(rec);
        this.projectiles.delete(id);
      }
    }
  }

  /**
   * Synchronizes simulation-owned volumetric tactical smoke clouds.
   * Each cloud renders 16 drifting, overlapping soft volumetric puffs that genuinely obscure sightlines.
   */
  syncSmokeClouds(snapshots: readonly SmokeCloudSnapshot[], frameDt: number): void {
    const dt = Math.min(0.05, Math.max(0.001, frameDt));
    const activeIds = new Set<string>();

    for (const snap of snapshots) {
      const id = `sim_${snap.id}`;
      activeIds.add(id);

      let rec = this.smokeClouds.get(id);
      const radiusMeters = Math.max(1.2, snap.radiusQu * QU_TO_METERS);
      if (!rec) {
        rec = this.createSmokeCloudRecord(id, radiusMeters, null);
        this.smokeClouds.set(id, rec);
        this.smokeRoot.add(rec.group);
      }

      simToRenderPos(snap.x, snap.y, snap.z, rec.group.position);
      rec.radiusMeters = radiusMeters;
      rec.targetOpacity = snap.opacity !== undefined ? Math.max(0, Math.min(1, snap.opacity)) : 1.0;
      rec.age = snap.ageSec !== undefined ? snap.ageSec : rec.age + dt;
    }

    for (const [id, rec] of this.smokeClouds.entries()) {
      if (rec.maxDuration === null && !activeIds.has(id)) {
        this.disposeSmokeCloud(rec);
        this.smokeClouds.delete(id);
      }
    }
  }

  /**
   * Imperatively spawns a self-managed volumetric smoke cloud (auto-blooms, drifts, and dissipates).
   * Useful if smoke lifetime is tracked client-side or triggered from a detonation event.
   */
  spawnSmokeCloudSim(posSim: SimVec3, radiusQu = 148, durationSec = 14.0): string {
    const id = `local_smoke_${this.localSmokeSeq++}`;
    const radiusMeters = Math.max(1.2, radiusQu * QU_TO_METERS);
    const rec = this.createSmokeCloudRecord(id, radiusMeters, durationSec);
    simToRenderPos(posSim.x, posSim.y, posSim.z, rec.group.position);
    this.smokeClouds.set(id, rec);
    this.smokeRoot.add(rec.group);
    return id;
  }

  /** Advances all pooled tracers, particles, explosion flashes & smoke clouds (call once per render frame). */
  update(frameDt: number, camera?: THREE.Camera): void {
    const dt = Math.min(0.05, Math.max(0.001, frameDt));

    // 1. Update Bullet Tracers
    for (let i = 0; i < MAX_TRACERS; i++) {
      const slot = this.tracers[i]!;
      if (!slot.active) continue;
      slot.age += dt;
      if (slot.age >= slot.duration) {
        slot.active = false;
        slot.mesh.visible = false;
        continue;
      }
      const frac = slot.age / slot.duration;
      this.positionTracerSlot(slot, frac);
      slot.mat.opacity = Math.max(0, (1 - frac) * (1 - frac) * 0.95);
    }

    // 2. Update InstancedMesh Particles (single draw call!)
    let anyParticleUpdated = false;
    for (let i = 0; i < MAX_PARTICLES; i++) {
      const p = this.particles[i]!;
      if (!p.active) continue;
      anyParticleUpdated = true;
      p.age += dt;
      if (p.age >= p.life) {
        p.active = false;
        this.tmpMat4.makeScale(0, 0, 0);
        this.particleInstancedMesh.setMatrixAt(i, this.tmpMat4);
        continue;
      }

      const damping = Math.exp(-p.drag * dt);
      p.vel.multiplyScalar(damping);
      p.vel.y -= p.gravity * dt;
      p.pos.addScaledVector(p.vel, dt);

      const remain = 1 - p.age / p.life;
      const curSize = p.size * (0.25 + remain * 0.75);
      this.tmpScale.set(curSize, curSize, curSize);
      this.tmpEuler.set(p.age * 7, p.age * 5, p.age * 4);
      this.tmpQuat.setFromEuler(this.tmpEuler);
      this.tmpMat4.compose(p.pos, this.tmpQuat, this.tmpScale);
      this.particleInstancedMesh.setMatrixAt(i, this.tmpMat4);

      this.tmpColor.copy(p.color).multiplyScalar(0.45 + remain * 0.55);
      this.particleInstancedMesh.setColorAt(i, this.tmpColor);
    }
    if (anyParticleUpdated) {
      this.particleInstancedMesh.instanceMatrix.needsUpdate = true;
      if (this.particleInstancedMesh.instanceColor) {
        this.particleInstancedMesh.instanceColor.needsUpdate = true;
      }
    }

    // 3. Update HE Explosion Flashes
    let peakExplosionIntensity = 0;
    for (const flash of this.explosionFlashes) {
      if (!flash.active) continue;
      flash.age += dt;
      if (flash.age >= flash.duration) {
        flash.active = false;
        flash.mesh.visible = false;
        continue;
      }
      const t = flash.age / flash.duration;
      const easeOut = 1 - Math.pow(1 - t, 3);
      flash.mesh.scale.setScalar(0.3 + easeOut * flash.maxRadius);
      flash.mat.opacity = Math.max(0, (1 - t) * (1 - t) * 0.92);
      const inten = Math.max(0, (1 - t) * (1 - t) * 28);
      if (inten > peakExplosionIntensity) {
        peakExplosionIntensity = inten;
        this.explosionLight.position.copy(flash.mesh.position);
      }
    }
    this.explosionLight.intensity = peakExplosionIntensity;

    // 4. Update Volumetric Tactical Smoke Clouds
    for (const [id, rec] of this.smokeClouds.entries()) {
      if (rec.maxDuration !== null) {
        rec.age += dt;
        if (rec.age >= rec.maxDuration) {
          this.disposeSmokeCloud(rec);
          this.smokeClouds.delete(id);
          continue;
        }
        // Smooth bloom-in (0..1.3s) and smooth dissipation fade-out (last 2.6s)
        const fadeIn = Math.min(1, rec.age / 1.3);
        const fadeOut = Math.min(1, (rec.maxDuration - rec.age) / 2.6);
        rec.targetOpacity = Math.min(fadeIn, fadeOut);
      }

      const expand = Math.min(1, 0.28 + (rec.age / 1.45) * 0.72);
      const r = rec.radiusMeters * expand;

      for (const puff of rec.puffs) {
        const swirl = rec.age * puff.driftSpeed + puff.phase;
        const driftX = Math.cos(swirl) * r * 0.14;
        const driftY = Math.sin(swirl * 0.75) * r * 0.08 + Math.min(0.45, rec.age * 0.04);
        const driftZ = Math.sin(swirl * 1.1) * r * 0.14;

        puff.mesh.position.set(
          puff.baseOffset.x * r + driftX,
          puff.baseOffset.y * r * 0.72 + driftY,
          puff.baseOffset.z * r + driftZ,
        );
        const s = puff.baseScale * r * (0.94 + Math.sin(swirl * 0.8) * 0.08);
        puff.mesh.scale.set(s, s, 1);
        puff.mat.opacity = puff.baseOpacity * rec.targetOpacity;
      }
    }

    if (camera) {
      this.orientBillboards(camera);
    }
  }

  /** Keeps volumetric smoke puffs camera-facing (called automatically by `RenderEngine.render()`). */
  orientBillboards(camera: THREE.Camera): void {
    for (const rec of this.smokeClouds.values()) {
      for (const puff of rec.puffs) {
        puff.mesh.quaternion.copy(camera.quaternion);
      }
    }
  }

  /** Clears active decals, tracers, particles, projectiles & smoke clouds (e.g., on map change / round reset). */
  clearAll(): void {
    for (const t of this.tracers) {
      t.active = false;
      t.mesh.visible = false;
    }
    for (const d of this.decalMeshes) {
      d.visible = false;
    }
    const zeroMat = new THREE.Matrix4().makeScale(0, 0, 0);
    for (let i = 0; i < MAX_PARTICLES; i++) {
      this.particles[i]!.active = false;
      this.particleInstancedMesh.setMatrixAt(i, zeroMat);
    }
    this.particleInstancedMesh.instanceMatrix.needsUpdate = true;

    for (const f of this.explosionFlashes) {
      f.active = false;
      f.mesh.visible = false;
    }
    this.explosionLight.intensity = 0;
    for (const rec of this.projectiles.values()) {
      this.disposeProjectileRecord(rec);
    }
    this.projectiles.clear();

    for (const rec of this.smokeClouds.values()) {
      this.disposeSmokeCloud(rec);
    }
    this.smokeClouds.clear();
  }

  dispose(): void {
    this.clearAll();
    this.group.removeFromParent();
    this.tracerGeo.dispose();
    for (const t of this.tracers) t.mat.dispose();
    this.decalGeo.dispose();
    for (const mat of Object.values(this.decalMaterials)) {
      mat.map?.dispose();
      mat.dispose();
    }
    this.particleGeo.dispose();
    this.particleMat.dispose();
    this.explosionGeo.dispose();
    for (const f of this.explosionFlashes) f.mat.dispose();
    for (const mat of Object.values(this.projMats)) mat.dispose();
    this.smokePuffGeo.dispose();
    this.smokePuffTex.dispose();
  }

  private positionTracerSlot(slot: TracerSlot, frac: number): void {
    // Head streaks rapidly from start -> end while tail follows closely for snappy UrT tracer feel
    const headFrac = Math.min(1.0, frac * 2.4 + 0.25);
    const tailFrac = Math.max(0.0, headFrac - Math.min(0.65, 6.5 / Math.max(1.0, slot.totalLen)));
    const midFrac = (headFrac + tailFrac) * 0.5;
    const segLen = Math.max(0.15, (headFrac - tailFrac) * slot.totalLen);

    slot.mesh.position.lerpVectors(slot.start, slot.end, midFrac);
    slot.mesh.scale.set(slot.thickness, segLen, slot.thickness);
  }

  private emitParticle(
    origin: THREE.Vector3,
    normal: THREE.Vector3,
    speed: number,
    spread: number,
    gravity: number,
    drag: number,
    size: number,
    life: number,
    colorHex: number,
  ): void {
    const idx = this.particleCursor;
    this.particleCursor = (this.particleCursor + 1) % MAX_PARTICLES;
    const p = this.particles[idx]!;

    p.active = true;
    p.age = 0;
    p.life = life;
    p.pos.copy(origin);
    p.vel
      .set(
        normal.x + (Math.random() - 0.5) * 2 * spread,
        normal.y + (Math.random() - 0.5) * 2 * spread,
        normal.z + (Math.random() - 0.5) * 2 * spread,
      )
      .normalize()
      .multiplyScalar(speed);
    p.gravity = gravity;
    p.drag = drag;
    p.size = size;
    p.color.setHex(colorHex);
  }

  private createProjectileRecord(id: string, kind: ProjectileKind): ProjectileRecord {
    const g = new THREE.Group();
    g.name = `Projectile_${kind}_${id}`;
    const m = this.projMats;

    if (kind === "he_grenade") {
      const body = new THREE.Mesh(new THREE.SphereGeometry(0.055, 10, 8), m.olive);
      const band = new THREE.Mesh(new THREE.CylinderGeometry(0.056, 0.056, 0.014, 10), m.heBand);
      band.position.y = 0.012;
      const fuse = new THREE.Mesh(new THREE.CylinderGeometry(0.018, 0.022, 0.036, 8), m.steel);
      fuse.position.y = 0.062;
      g.add(body, band, fuse);
    } else if (kind === "smoke_grenade") {
      const can = new THREE.Mesh(new THREE.CylinderGeometry(0.045, 0.045, 0.155, 12), m.smokeCan);
      const band = new THREE.Mesh(new THREE.CylinderGeometry(0.046, 0.046, 0.026, 12), m.smokeBand);
      band.position.y = 0.02;
      const fuse = new THREE.Mesh(new THREE.CylinderGeometry(0.018, 0.02, 0.032, 8), m.steel);
      fuse.position.y = 0.088;
      g.add(can, band, fuse);
    } else if (kind === "hk69_grenade") {
      // 40mm golden-olive ogive shell pointing along +Z
      const casing = new THREE.Mesh(new THREE.CylinderGeometry(0.028, 0.028, 0.095, 10), m.brass);
      casing.rotation.x = Math.PI / 2;
      const nose = new THREE.Mesh(new THREE.SphereGeometry(0.028, 10, 8), m.olive);
      nose.position.z = 0.048;
      g.add(casing, nose);
    } else {
      // Spinning Thrown Combat Knife aligned along Z
      const hilt = new THREE.Mesh(new THREE.CylinderGeometry(0.016, 0.018, 0.12, 8), m.darkPolymer);
      hilt.rotation.x = Math.PI / 2;
      hilt.position.z = -0.07;
      const guard = new THREE.Mesh(new THREE.BoxGeometry(0.065, 0.016, 0.016), m.steel);
      guard.position.z = -0.005;
      const blade = new THREE.Mesh(new THREE.BoxGeometry(0.008, 0.042, 0.21), m.bladeChrome);
      blade.position.z = 0.105;
      g.add(hilt, guard, blade);
    }

    return {
      id,
      kind,
      group: g,
      lastPos: new THREE.Vector3(),
      spinAngle: 0,
      trailAccum: 0,
    };
  }

  private disposeProjectileRecord(rec: ProjectileRecord): void {
    rec.group.removeFromParent();
    rec.group.traverse((child) => {
      if (child instanceof THREE.Mesh) {
        child.geometry.dispose();
      }
    });
  }

  private createSmokeCloudRecord(
    id: string,
    radiusMeters: number,
    maxDuration: number | null,
  ): SmokeCloudRecord {
    const group = new THREE.Group();
    group.name = `SmokeCloud_${id}`;
    const puffs: SmokePuffDef[] = [];

    for (let i = 0; i < PUFFS_PER_SMOKE_CLOUD; i++) {
      // Layered volumetric distribution: dense core puffs + wide outer billowing canopy
      const isCore = i < 6;
      const theta = (i / PUFFS_PER_SMOKE_CLOUD) * Math.PI * 2 + (i % 3) * 0.6;
      const elev = isCore ? (Math.random() - 0.3) * 0.45 : (Math.random() - 0.15) * 0.95;
      const dist = isCore ? 0.12 + Math.random() * 0.32 : 0.38 + Math.random() * 0.48;

      const baseOffset = new THREE.Vector3(
        Math.cos(theta) * dist,
        elev * 0.6 + 0.22,
        Math.sin(theta) * dist,
      );

      const shade = isCore ? 0xcad0d6 : 0xdbe0e6;
      const mat = new THREE.MeshLambertMaterial({
        map: this.smokePuffTex,
        color: shade,
        transparent: true,
        opacity: 0,
        depthWrite: false,
        side: THREE.DoubleSide,
      });

      const mesh = new THREE.Mesh(this.smokePuffGeo, mat);
      mesh.renderOrder = 3;
      group.add(mesh);

      puffs.push({
        mesh,
        mat,
        baseOffset,
        baseScale: isCore ? 0.85 + Math.random() * 0.25 : 0.68 + Math.random() * 0.32,
        phase: Math.random() * Math.PI * 2,
        driftSpeed: (Math.random() < 0.5 ? -1 : 1) * (0.28 + Math.random() * 0.35),
        baseOpacity: isCore ? 0.82 : 0.64,
      });
    }

    return {
      id,
      group,
      puffs,
      age: 0,
      maxDuration,
      radiusMeters,
      targetOpacity: 1.0,
    };
  }

  private disposeSmokeCloud(rec: SmokeCloudRecord): void {
    rec.group.removeFromParent();
    for (const p of rec.puffs) {
      p.mat.dispose();
    }
  }

  private createDecalMaterial(kind: DecalSurfaceKind): THREE.MeshBasicMaterial {
    const tex = this.createBulletDecalTexture(kind);
    return new THREE.MeshBasicMaterial({
      map: tex,
      transparent: true,
      depthWrite: false,
      polygonOffset: true,
      polygonOffsetFactor: -2,
      polygonOffsetUnits: -2,
    });
  }

  private createBulletDecalTexture(kind: DecalSurfaceKind): THREE.Texture {
    if (typeof document === "undefined") {
      return new THREE.DataTexture(new Uint8Array([0, 0, 0, 255]), 1, 1);
    }
    const size = 128;
    const canvas = document.createElement("canvas");
    canvas.width = size;
    canvas.height = size;
    const ctx = canvas.getContext("2d")!;
    const cx = size / 2;
    const cy = size / 2;

    ctx.clearRect(0, 0, size, size);

    if (kind === "scorch") {
      const grad = ctx.createRadialGradient(cx, cy, 4, cx, cy, size * 0.48);
      grad.addColorStop(0, "rgba(10, 9, 8, 0.94)");
      grad.addColorStop(0.38, "rgba(26, 22, 18, 0.78)");
      grad.addColorStop(0.72, "rgba(42, 36, 30, 0.34)");
      grad.addColorStop(1, "rgba(20, 18, 16, 0)");
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(cx, cy, size * 0.48, 0, Math.PI * 2);
      ctx.fill();
    } else {
      // Outer dust / metal rim / crystal fracture halo
      const outer = ctx.createRadialGradient(cx, cy, 8, cx, cy, size * 0.45);
      if (kind === "metal") {
        outer.addColorStop(0, "rgba(200, 212, 225, 0.92)");
        outer.addColorStop(0.38, "rgba(130, 142, 155, 0.65)");
        outer.addColorStop(1, "rgba(30, 35, 42, 0)");
      } else if (kind === "ice") {
        outer.addColorStop(0, "rgba(220, 250, 255, 0.9)");
        outer.addColorStop(0.45, "rgba(140, 220, 245, 0.55)");
        outer.addColorStop(1, "rgba(120, 210, 240, 0)");
      } else if (kind === "wood") {
        outer.addColorStop(0, "rgba(115, 82, 48, 0.85)");
        outer.addColorStop(0.45, "rgba(74, 52, 30, 0.45)");
        outer.addColorStop(1, "rgba(40, 26, 14, 0)");
      } else {
        outer.addColorStop(0, "rgba(185, 178, 166, 0.88)");
        outer.addColorStop(0.42, "rgba(118, 112, 104, 0.52)");
        outer.addColorStop(1, "rgba(60, 56, 52, 0)");
      }
      ctx.fillStyle = outer;
      ctx.beginPath();
      ctx.arc(cx, cy, size * 0.45, 0, Math.PI * 2);
      ctx.fill();

      // Radial impact fractures / splinters
      ctx.strokeStyle =
        kind === "ice"
          ? "rgba(235, 252, 255, 0.78)"
          : kind === "metal"
            ? "rgba(195, 206, 220, 0.6)"
            : "rgba(32, 28, 24, 0.55)";
      ctx.lineWidth = kind === "ice" ? 2.2 : 1.8;
      for (let i = 0; i < 8; i++) {
        const ang = (i / 8) * Math.PI * 2 + (i % 2) * 0.22;
        const len = size * (0.24 + ((i * 37) % 10) * 0.018);
        ctx.beginPath();
        ctx.moveTo(cx + Math.cos(ang) * 10, cy + Math.sin(ang) * 10);
        ctx.lineTo(cx + Math.cos(ang) * len, cy + Math.sin(ang) * len);
        ctx.stroke();
      }

      // Deep dark bullet entry crater core
      const core = ctx.createRadialGradient(cx, cy, 2, cx, cy, size * 0.2);
      core.addColorStop(0, "rgba(6, 6, 8, 0.98)");
      core.addColorStop(0.62, "rgba(16, 15, 16, 0.88)");
      core.addColorStop(1, "rgba(25, 24, 24, 0)");
      ctx.fillStyle = core;
      ctx.beginPath();
      ctx.arc(cx, cy, size * 0.2, 0, Math.PI * 2);
      ctx.fill();
    }

    const tex = new THREE.CanvasTexture(canvas);
    tex.colorSpace = THREE.SRGBColorSpace;
    tex.anisotropy = 4;
    return tex;
  }

  private createSmokePuffTexture(): THREE.Texture {
    if (typeof document === "undefined") {
      return new THREE.DataTexture(new Uint8Array([215, 220, 225, 200]), 1, 1);
    }
    const size = 256;
    const canvas = document.createElement("canvas");
    canvas.width = size;
    canvas.height = size;
    const ctx = canvas.getContext("2d")!;
    ctx.clearRect(0, 0, size, size);

    // Layered offset soft radial puffs for volumetric organic silhouette (no harsh circle edges)
    const blobs: Array<[number, number, number, number]> = [
      [128, 128, 114, 0.72],
      [96, 110, 74, 0.45],
      [162, 118, 72, 0.42],
      [122, 158, 76, 0.44],
      [148, 92, 62, 0.36],
      [98, 152, 60, 0.35],
    ];
    for (const [bx, by, br, alpha] of blobs) {
      const grad = ctx.createRadialGradient(bx, by, br * 0.08, bx, by, br);
      grad.addColorStop(0, `rgba(242, 246, 250, ${alpha})`);
      grad.addColorStop(0.55, `rgba(216, 223, 230, ${alpha * 0.65})`);
      grad.addColorStop(1, "rgba(195, 204, 214, 0)");
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(bx, by, br, 0, Math.PI * 2);
      ctx.fill();
    }

    const tex = new THREE.CanvasTexture(canvas);
    tex.colorSpace = THREE.SRGBColorSpace;
    return tex;
  }
}
