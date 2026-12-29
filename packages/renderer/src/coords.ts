import * as THREE from "three";

/** Exact scale bridge: 32 Quake Units = 1.0 meter (standing player = 56 QU = 1.75 m). */
export const QU_PER_METER = 32.0;
export const QU_TO_METERS = 1.0 / QU_PER_METER;

export interface SimVec3 {
  x: number;
  y: number;
  z: number;
}

/**
 * Orientation-preserving right-handed transform (det = +1) from
 * Quake III / UrT Z-up coordinates (QU) to Three.js Y-up coordinates (meters):
 *   Sim (+X fwd, +Y left, +Z up) -> Three (+X fwd, +Y up, -Z left)
 */
export function simToRenderPos(
  x: number,
  y: number,
  z: number,
  target = new THREE.Vector3(),
): THREE.Vector3 {
  return target.set(x * QU_TO_METERS, z * QU_TO_METERS, -y * QU_TO_METERS);
}

/** Converts a simulation direction/normal vector to Three.js Y-up space. */
export function simToRenderDir(
  x: number,
  y: number,
  z: number,
  target = new THREE.Vector3(),
): THREE.Vector3 {
  return target.set(x, z, -y);
}

const _fwd = new THREE.Vector3();
const _right0 = new THREE.Vector3();
const _up0 = new THREE.Vector3();
const _right = new THREE.Vector3();
const _up = new THREE.Vector3();
const _negFwd = new THREE.Vector3();
const _basis = new THREE.Matrix4();

/**
 * Computes an exact gimbal-free Three.js camera quaternion matching sim-core's
 * `angle_vectors(yaw, pitch)` plus an optional camera roll (powerslide / walljump lean).
 */
export function applySimCameraOrientation(
  camera: THREE.Camera,
  yaw: number,
  pitch: number,
  roll = 0,
): void {
  const sy = Math.sin(yaw);
  const cy = Math.cos(yaw);
  const sp = Math.sin(pitch);
  const cp = Math.cos(pitch);

  // Sim forward = (cp*cy, cp*sy, sp) -> Three = (cp*cy, sp, -cp*sy)
  _fwd.set(cp * cy, sp, -cp * sy).normalize();
  // Sim right = (sy, -cy, 0) -> Three = (sy, 0, cy)
  _right0.set(sy, 0, cy).normalize();
  // Right-handed up = right × forward
  _up0.crossVectors(_right0, _fwd).normalize();

  if (Math.abs(roll) > 1e-5) {
    const cr = Math.cos(roll);
    const sr = Math.sin(roll);
    _right.copy(_right0).multiplyScalar(cr).addScaledVector(_up0, sr);
    _up.copy(_up0).multiplyScalar(cr).addScaledVector(_right0, -sr);
  } else {
    _right.copy(_right0);
    _up.copy(_up0);
  }

  _negFwd.copy(_fwd).negate();
  _basis.makeBasis(_right, _up, _negFwd);
  camera.quaternion.setFromRotationMatrix(_basis);
}
