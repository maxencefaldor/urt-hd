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
 *  - Defaults to pure Urban Terror 4.3.4 camera parity: rock-steady fixed FOV (`fovBonus = 0`) and
 *    dead-level horizon (`targetRoll = 0`) during powerslides, strafe-jumps, and wall-jumps so speed
 *    and movement perception remain 100% honest and undistorted.
 *  - Optional `cameraFeedbackEnabled` flag (default `false`) enables subtle movement feedback.
 */
export class FpsCameraRig {
  readonly camera: THREE.PerspectiveCamera;
  private baseFov = 100;
  private currentFov = 100;
  private currentRoll = 0;
  private landingDip = 0;
  private landingDipVel = 0;
  private cameraFeedbackEnabled = false;

  constructor(aspect: number, baseFov = 100, cameraFeedbackEnabled = false) {
    this.baseFov = baseFov;
    this.currentFov = baseFov;
    this.cameraFeedbackEnabled = cameraFeedbackEnabled;
    this.camera = new THREE.PerspectiveCamera(baseFov, aspect, 0.08, 900);
  }

  setBaseFov(fov: number): void {
    this.baseFov = Math.max(75, Math.min(120, fov));
    if (!this.cameraFeedbackEnabled) {
      this.currentFov = this.baseFov;
      if (Math.abs(this.camera.fov - this.baseFov) > 1e-4) {
        this.camera.fov = this.baseFov;
        this.camera.updateProjectionMatrix();
      }
    }
  }

  setCameraFeedbackEnabled(enabled: boolean): void {
    this.cameraFeedbackEnabled = enabled;
    if (!enabled) {
      this.currentRoll = 0;
      this.landingDip = 0;
      this.landingDipVel = 0;
      this.currentFov = this.baseFov;
      if (Math.abs(this.camera.fov - this.baseFov) > 1e-4) {
        this.camera.fov = this.baseFov;
        this.camera.updateProjectionMatrix();
      }
    }
  }

  isCameraFeedbackEnabled(): boolean {
    return this.cameraFeedbackEnabled;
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

    if (this.cameraFeedbackEnabled) {
      // Optional subtle landing dip spring on hard touchdowns
      if (curr.justLandedSpeed > 180) {
        const impact = Math.min(1.0, (curr.justLandedSpeed - 180) / 420);
        this.landingDipVel -= impact * 16.0;
      }

      const stiffness = 190.0;
      const damping = 24.0;
      this.landingDipVel += (-stiffness * this.landingDip - damping * this.landingDipVel) * dt;
      this.landingDip += this.landingDipVel * dt;
      this.landingDip = Math.max(-4.0, Math.min(1.5, this.landingDip));
    } else {
      this.landingDip = 0;
      this.landingDipVel = 0;
    }

    simToRenderPos(ix, iy, iz + ivh + this.landingDip, this.camera.position);

    // Pure UrT parity: dead-level horizon (targetRoll = 0) unless optional feedback is enabled
    let targetRoll = 0;
    if (this.cameraFeedbackEnabled) {
      targetRoll = -curr.strafeInput * 0.008;
      if (curr.mode === 2) {
        targetRoll = -0.025;
      } else if (curr.justWallJumped) {
        this.currentRoll += (curr.strafeInput >= 0 ? 1 : -1) * 0.025;
      }
      this.currentRoll += (targetRoll - this.currentRoll) * Math.min(1, 14 * dt);
    } else {
      this.currentRoll = 0;
    }

    applySimCameraOrientation(this.camera, curr.yaw, curr.pitch, this.currentRoll);

    // Pure UrT parity: rock-steady fixed FOV (fovBonus = 0) unless optional feedback is enabled
    const fovBonus = this.cameraFeedbackEnabled
      ? Math.min(5.0, (Math.max(0, curr.horizontalSpeed - 300) / 360) * 5.0)
      : 0;
    const targetFov = this.baseFov + fovBonus;
    if (this.cameraFeedbackEnabled) {
      this.currentFov += (targetFov - this.currentFov) * Math.min(1, 10 * dt);
    } else {
      this.currentFov = targetFov;
    }
    if (Math.abs(this.camera.fov - this.currentFov) > 0.01) {
      this.camera.fov = this.currentFov;
      this.camera.updateProjectionMatrix();
    }
  }
}
