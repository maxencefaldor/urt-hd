import * as THREE from "three";
import { applySimCameraOrientation, simToRenderPos } from "./coords.js";

export interface CameraPoseSample {
  x: number;
  y: number;
  z: number;
  viewHeight: number;
  yaw: number;
  pitch: number;
  horizontalSpeed: number;
  /** 0 = Grounded, 1 = Airborne, 2 = Powersliding, 3 = LedgeGrab */
  mode: number;
  justWallJumped: boolean;
  justLandedSpeed: number;
  strafeInput: number;
}

/**
 * Competitive FPS camera rig:
 *  - Alpha-interpolates between previous & current 125Hz simulation states for butter-smooth 240Hz+ visuals
 *  - Subtle, crisp movement feedback (powerslide roll, landing spring dip, speed FOV scaling)
 *    while staying 100% decoupled from authoritative simulation math.
 */
export class FpsCameraRig {
  readonly camera: THREE.PerspectiveCamera;
  private baseFov = 100;
  private currentFov = 100;
  private currentRoll = 0;
  private landingDip = 0;
  private landingDipVel = 0;

  constructor(aspect: number, baseFov = 100) {
    this.baseFov = baseFov;
    this.currentFov = baseFov;
    this.camera = new THREE.PerspectiveCamera(baseFov, aspect, 0.08, 900);
  }

  setBaseFov(fov: number): void {
    this.baseFov = Math.max(75, Math.min(120, fov));
  }

  resize(width: number, height: number): void {
    this.camera.aspect = width / Math.max(1, height);
    this.camera.updateProjectionMatrix();
  }

  update(prev: CameraPoseSample, curr: CameraPoseSample, alpha: number, frameDt: number): void {
    const t = Math.max(0, Math.min(1, alpha));
    const dt = Math.min(0.05, Math.max(0.001, frameDt));

    const ix = prev.x + (curr.x - prev.x) * t;
    const iy = prev.y + (curr.y - prev.y) * t;
    const iz = prev.z + (curr.z - prev.z) * t;
    const ivh = prev.viewHeight + (curr.viewHeight - prev.viewHeight) * t;

    // Trigger subtle landing dip impulse on hard touchdowns
    if (curr.justLandedSpeed > 180) {
      const impact = Math.min(1.0, (curr.justLandedSpeed - 180) / 420);
      this.landingDipVel -= impact * 22.0;
    }

    // Critically damped spring for landing dip (in QU)
    const stiffness = 190.0;
    const damping = 24.0;
    this.landingDipVel += (-stiffness * this.landingDip - damping * this.landingDipVel) * dt;
    this.landingDip += this.landingDipVel * dt;
    this.landingDip = Math.max(-5.5, Math.min(2.0, this.landingDip));

    simToRenderPos(ix, iy, iz + ivh + this.landingDip, this.camera.position);

    // Subtle dynamic roll: powerslide leans slightly into slide, gentle strafe lean
    let targetRoll = -curr.strafeInput * 0.012;
    if (curr.mode === 2) {
      targetRoll = -0.055; // Crisp UrT powerslide lean (~3.1°)
    } else if (curr.justWallJumped) {
      this.currentRoll += (curr.strafeInput >= 0 ? 1 : -1) * 0.04;
    }
    this.currentRoll += (targetRoll - this.currentRoll) * Math.min(1, 14 * dt);

    applySimCameraOrientation(this.camera, curr.yaw, curr.pitch, this.currentRoll);

    // Subtle competitive speed-sense FOV kick above sprint speed (280 -> 600 QU/s)
    const excessSpeed = Math.max(0, curr.horizontalSpeed - 280);
    const fovBonus = Math.min(9.0, (excessSpeed / 320) * 9.0);
    const targetFov = this.baseFov + fovBonus;
    this.currentFov += (targetFov - this.currentFov) * Math.min(1, 10 * dt);
    if (Math.abs(this.camera.fov - this.currentFov) > 0.02) {
      this.camera.fov = this.currentFov;
      this.camera.updateProjectionMatrix();
    }
  }
}
