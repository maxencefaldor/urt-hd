use serde::{Deserialize, Serialize};

/// Deterministic 3D vector in Quake III / Urban Terror Z-up coordinates.
/// +X = Forward (at yaw = 0), +Y = Left, +Z = Up.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    pub const UP: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    };

    #[inline]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    #[inline]
    pub fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }

    #[inline]
    pub fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }

    #[inline]
    pub fn mul(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }

    #[inline]
    pub fn dot(self, rhs: Self) -> f32 {
        self.x * rhs.x + self.y * rhs.y + self.z * rhs.z
    }

    #[inline]
    pub fn cross(self, rhs: Self) -> Self {
        Self::new(
            self.y * rhs.z - self.z * rhs.y,
            self.z * rhs.x - self.x * rhs.z,
            self.x * rhs.y - self.y * rhs.x,
        )
    }

    #[inline]
    pub fn length_sq(self) -> f32 {
        self.dot(self)
    }

    #[inline]
    pub fn length(self) -> f32 {
        self.length_sq().sqrt()
    }

    #[inline]
    pub fn length_2d_sq(self) -> f32 {
        self.x * self.x + self.y * self.y
    }

    #[inline]
    pub fn length_2d(self) -> f32 {
        self.length_2d_sq().sqrt()
    }

    #[inline]
    pub fn normalize_or_zero(self) -> Self {
        let len = self.length();
        if len > 1e-6 {
            self.mul(1.0 / len)
        } else {
            Self::ZERO
        }
    }

    #[inline]
    pub fn normalize_2d_or_zero(self) -> Self {
        let len = self.length_2d();
        if len > 1e-6 {
            Self::new(self.x / len, self.y / len, 0.0)
        } else {
            Self::ZERO
        }
    }

    #[inline]
    pub fn lerp(self, to: Self, t: f32) -> Self {
        self.add(to.sub(self).mul(t))
    }

    #[inline]
    pub fn min(self, rhs: Self) -> Self {
        Self::new(
            self.x.min(rhs.x),
            self.y.min(rhs.y),
            self.z.min(rhs.z),
        )
    }

    #[inline]
    pub fn max(self, rhs: Self) -> Self {
        Self::new(
            self.x.max(rhs.x),
            self.y.max(rhs.y),
            self.z.max(rhs.z),
        )
    }

    #[inline]
    pub fn component(self, axis: usize) -> f32 {
        match axis {
            0 => self.x,
            1 => self.y,
            _ => self.z,
        }
    }

    /// Quake III `SnapVector` integer truncation toward nearest integer.
    /// Useful when emulating exact legacy id Tech 3 network velocity quantization.
    #[inline]
    pub fn snap_q3(self) -> Self {
        Self::new(self.x.trunc(), self.y.trunc(), self.z.trunc())
    }
}

/// Axis-aligned bounding box in Quake Units.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    #[inline]
    pub const fn new(min: Vec3, max: Vec3) -> Self {
        Self { min, max }
    }

    #[inline]
    pub fn union(self, other: Self) -> Self {
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    #[inline]
    pub fn expand_by_swept_hull(start: Vec3, end: Vec3, hull_mins: Vec3, hull_maxs: Vec3) -> Self {
        let min_p = start.min(end).add(hull_mins);
        let max_p = start.max(end).add(hull_maxs);
        let pad = Vec3::new(1.0, 1.0, 1.0);
        Self::new(min_p.sub(pad), max_p.add(pad))
    }

    #[inline]
    pub fn intersects(self, other: Self) -> bool {
        self.min.x <= other.max.x
            && self.max.x >= other.min.x
            && self.min.y <= other.max.y
            && self.max.y >= other.min.y
            && self.min.z <= other.max.z
            && self.max.z >= other.min.z
    }

    #[inline]
    pub fn centroid(self) -> Vec3 {
        self.min.add(self.max).mul(0.5)
    }

    #[inline]
    pub fn size(self) -> Vec3 {
        self.max.sub(self.min)
    }
}

/// Computes orthonormal view vectors `(forward, right, up)` from `yaw` and `pitch` (radians).
/// - `yaw = 0` looks along `+X`, positive `yaw` turns counter-clockwise (left, toward `+Y`).
/// - `pitch > 0` looks UP (`+Z`), clamped cleanly away from gimbal poles by callers.
#[inline]
pub fn angle_vectors(yaw: f32, pitch: f32) -> (Vec3, Vec3, Vec3) {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();

    let forward = Vec3::new(cp * cy, cp * sy, sp);
    let right = Vec3::new(sy, -cy, 0.0);
    let up = right.cross(forward).normalize_or_zero();
    (forward, right, up)
}

/// Horizontal-plane basis `(forward_xy, right_xy)` for Quake III / UrT movement projection.
#[inline]
pub fn flat_angle_vectors(yaw: f32) -> (Vec3, Vec3) {
    let (sy, cy) = yaw.sin_cos();
    (Vec3::new(cy, sy, 0.0), Vec3::new(sy, -cy, 0.0))
}

/// Quake III `PM_ClipVelocity` — slides a velocity vector along a surface normal.
#[inline]
pub fn clip_velocity(vel: Vec3, normal: Vec3, overbounce: f32) -> Vec3 {
    let mut backoff = vel.dot(normal);
    if backoff < 0.0 {
        backoff *= overbounce;
    } else {
        backoff /= overbounce;
    }
    vel.sub(normal.mul(backoff))
}
