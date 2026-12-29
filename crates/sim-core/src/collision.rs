use crate::math::{Aabb, Vec3};
use crate::state::surface_flags;
use serde::{Deserialize, Serialize};

/// Exact Quake III trace standoff epsilon (`1/32` QU).
pub const DIST_EPSILON: f32 = 0.03125;

/// Half-space plane `normal · p <= dist`.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plane {
    pub normal: Vec3,
    pub dist: f32,
}

impl Plane {
    #[inline]
    pub fn from_normal_point(normal: Vec3, point: Vec3) -> Self {
        let n = normal.normalize_or_zero();
        Self {
            normal: n,
            dist: n.dot(point),
        }
    }
}

/// Shape descriptor exported to the renderer so visuals match collision to the bit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum BrushRenderShape {
    Box {
        min: Vec3,
        max: Vec3,
    },
    /// Right-triangular prism ramp rising from `low_z` to `high_z` along a cardinal axis.
    Ramp {
        min: Vec3,
        max: Vec3,
        /// Direction the ramp climbs toward: "+x", "-x", "+y", or "-y".
        climb_axis: String,
    },
}

/// A convex solid brush defined by outward-facing half-space planes + semantic material ID.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConvexBrush {
    pub id: u32,
    pub bounds: Aabb,
    pub planes: Vec<Plane>,
    pub material_id: String,
    pub surface_flags: u32,
    pub render_shape: BrushRenderShape,
    pub label: Option<String>,
}

impl ConvexBrush {
    /// Creates an axis-aligned solid box brush.
    pub fn from_box(
        id: u32,
        min: Vec3,
        max: Vec3,
        material_id: impl Into<String>,
        flags: u32,
        label: Option<&str>,
    ) -> Self {
        let planes = vec![
            Plane {
                normal: Vec3::new(1.0, 0.0, 0.0),
                dist: max.x,
            },
            Plane {
                normal: Vec3::new(-1.0, 0.0, 0.0),
                dist: -min.x,
            },
            Plane {
                normal: Vec3::new(0.0, 1.0, 0.0),
                dist: max.y,
            },
            Plane {
                normal: Vec3::new(0.0, -1.0, 0.0),
                dist: -min.y,
            },
            Plane {
                normal: Vec3::new(0.0, 0.0, 1.0),
                dist: max.z,
            },
            Plane {
                normal: Vec3::new(0.0, 0.0, -1.0),
                dist: -min.z,
            },
        ];
        Self {
            id,
            bounds: Aabb::new(min, max),
            planes,
            material_id: material_id.into(),
            surface_flags: flags,
            render_shape: BrushRenderShape::Box { min, max },
            label: label.map(str::to_string),
        }
    }

    /// Creates a beveled wedge ramp brush rising from `min.z` to `max.z` along `climb_axis`.
    /// Includes all 6 axial bevel planes for exact Quake III swept-AABB edge clipping.
    pub fn from_ramp(
        id: u32,
        min: Vec3,
        max: Vec3,
        climb_axis: &str,
        material_id: impl Into<String>,
        flags: u32,
        label: Option<&str>,
    ) -> Self {
        let dx = max.x - min.x;
        let dy = max.y - min.y;
        let dz = max.z - min.z;

        let (slope_normal, slope_point) = match climb_axis {
            "+x" => (Vec3::new(-dz, 0.0, dx).normalize_or_zero(), Vec3::new(min.x, min.y, min.z)),
            "-x" => (Vec3::new(dz, 0.0, dx).normalize_or_zero(), Vec3::new(max.x, min.y, min.z)),
            "+y" => (Vec3::new(0.0, -dz, dy).normalize_or_zero(), Vec3::new(min.x, min.y, min.z)),
            "-y" => (Vec3::new(0.0, dz, dy).normalize_or_zero(), Vec3::new(min.x, max.y, min.z)),
            _ => (Vec3::new(-dz, 0.0, dx).normalize_or_zero(), Vec3::new(min.x, min.y, min.z)),
        };

        let planes = vec![
            // Axial bevel planes
            Plane {
                normal: Vec3::new(1.0, 0.0, 0.0),
                dist: max.x,
            },
            Plane {
                normal: Vec3::new(-1.0, 0.0, 0.0),
                dist: -min.x,
            },
            Plane {
                normal: Vec3::new(0.0, 1.0, 0.0),
                dist: max.y,
            },
            Plane {
                normal: Vec3::new(0.0, -1.0, 0.0),
                dist: -min.y,
            },
            Plane {
                normal: Vec3::new(0.0, 0.0, 1.0),
                dist: max.z,
            },
            Plane {
                normal: Vec3::new(0.0, 0.0, -1.0),
                dist: -min.z,
            },
            // Diagonal ramp slope plane
            Plane::from_normal_point(slope_normal, slope_point),
        ];

        Self {
            id,
            bounds: Aabb::new(min, max),
            planes,
            material_id: material_id.into(),
            surface_flags: flags,
            render_shape: BrushRenderShape::Ramp {
                min,
                max,
                climb_axis: climb_axis.to_string(),
            },
            label: label.map(str::to_string),
        }
    }
}

/// Output of an exact swept-AABB trace (`CM_BoxTrace`).
#[derive(Clone, Debug)]
pub struct TraceResult {
    pub fraction: f32,
    pub end_pos: Vec3,
    pub plane_normal: Vec3,
    pub start_solid: bool,
    pub all_solid: bool,
    pub surface_flags: u32,
    pub material_id: String,
    pub brush_id: Option<u32>,
}

impl TraceResult {
    fn miss(end: Vec3) -> Self {
        Self {
            fraction: 1.0,
            end_pos: end,
            plane_normal: Vec3::ZERO,
            start_solid: false,
            all_solid: false,
            surface_flags: surface_flags::NONE,
            material_id: String::new(),
            brush_id: None,
        }
    }
}

#[derive(Clone, Debug)]
enum BvhNode {
    Leaf {
        bounds: Aabb,
        brush_indices: Vec<usize>,
    },
    Internal {
        bounds: Aabb,
        left: Box<BvhNode>,
        right: Box<BvhNode>,
    },
}

impl BvhNode {
    fn build(brushes: &[ConvexBrush], mut indices: Vec<usize>) -> Self {
        let mut bounds = brushes[indices[0]].bounds;
        for &idx in &indices[1..] {
            bounds = bounds.union(brushes[idx].bounds);
        }

        if indices.len() <= 4 {
            return BvhNode::Leaf {
                bounds,
                brush_indices: indices,
            };
        }

        let size = bounds.size();
        let axis = if size.x >= size.y && size.x >= size.z {
            0
        } else if size.y >= size.z {
            1
        } else {
            2
        };

        indices.sort_by(|&a, &b| {
            let ca = brushes[a].bounds.centroid().component(axis);
            let cb = brushes[b].bounds.centroid().component(axis);
            ca.total_cmp(&cb)
        });

        let mid = indices.len() / 2;
        let right_indices = indices.split_off(mid);
        let left = Box::new(Self::build(brushes, indices));
        let right = Box::new(Self::build(brushes, right_indices));
        BvhNode::Internal {
            bounds,
            left,
            right,
        }
    }

    fn bounds(&self) -> Aabb {
        match self {
            BvhNode::Leaf { bounds, .. } => *bounds,
            BvhNode::Internal { bounds, .. } => *bounds,
        }
    }
}

/// BVH-accelerated convex brush collision world shared identically by WASM client and server.
#[derive(Clone, Debug)]
pub struct CollisionWorld {
    brushes: Vec<ConvexBrush>,
    root: Option<BvhNode>,
}

impl CollisionWorld {
    pub fn new(brushes: Vec<ConvexBrush>) -> Self {
        let root = if brushes.is_empty() {
            None
        } else {
            let indices: Vec<usize> = (0..brushes.len()).collect();
            Some(BvhNode::build(&brushes, indices))
        };
        Self { brushes, root }
    }

    pub fn brushes(&self) -> &[ConvexBrush] {
        &self.brushes
    }

    /// Exact Quake III `CM_BoxTrace` swept-AABB test against all convex brushes.
    pub fn box_trace(&self, start: Vec3, end: Vec3, mins: Vec3, maxs: Vec3) -> TraceResult {
        let mut best = TraceResult::miss(end);
        let Some(root) = &self.root else {
            return best;
        };

        let query_bounds = Aabb::expand_by_swept_hull(start, end, mins, maxs);
        self.trace_node(root, &query_bounds, start, end, mins, maxs, &mut best);

        if best.fraction < 1.0 {
            best.end_pos = start.lerp(end, best.fraction);
        } else {
            best.end_pos = end;
        }
        best
    }

    fn trace_node(
        &self,
        node: &BvhNode,
        query_bounds: &Aabb,
        start: Vec3,
        end: Vec3,
        mins: Vec3,
        maxs: Vec3,
        best: &mut TraceResult,
    ) {
        if !node.bounds().intersects(*query_bounds) {
            return;
        }
        match node {
            BvhNode::Leaf { brush_indices, .. } => {
                for &idx in brush_indices {
                    let brush = &self.brushes[idx];
                    if brush.bounds.intersects(*query_bounds) {
                        trace_through_brush(brush, start, end, mins, maxs, best);
                    }
                }
            }
            BvhNode::Internal { left, right, .. } => {
                self.trace_node(left, query_bounds, start, end, mins, maxs, best);
                self.trace_node(right, query_bounds, start, end, mins, maxs, best);
            }
        }
    }
}

/// Exact Quake III `CM_TraceThroughBrush` half-space slab intersection with asymmetric hull offsets.
fn trace_through_brush(
    brush: &ConvexBrush,
    start: Vec3,
    end: Vec3,
    mins: Vec3,
    maxs: Vec3,
    best: &mut TraceResult,
) {
    let mut enter_frac = -1.0_f32;
    let mut leave_frac = 1.0_f32;
    let mut clip_normal = Vec3::ZERO;
    let mut starts_out = false;
    let mut gets_out = false;

    for plane in &brush.planes {
        let n = plane.normal;
        // Pick hull corner closest to plane along outward normal
        let offset = Vec3::new(
            if n.x < 0.0 { maxs.x } else { mins.x },
            if n.y < 0.0 { maxs.y } else { mins.y },
            if n.z < 0.0 { maxs.z } else { mins.z },
        );
        let dist = plane.dist - n.dot(offset);

        let d1 = start.dot(n) - dist;
        let d2 = end.dot(n) - dist;

        if d2 > 0.0 {
            gets_out = true;
        }
        if d1 > 0.0 {
            starts_out = true;
        }

        // Completely in front of this plane -> misses brush entirely
        if d1 > 0.0 && (d2 >= DIST_EPSILON || d2 >= d1) {
            return;
        }

        // Completely behind this plane -> does not constrain interval
        if d1 <= 0.0 && d2 <= 0.0 {
            continue;
        }

        if d1 > d2 {
            // Entering brush
            let mut f = (d1 - DIST_EPSILON) / (d1 - d2);
            if f < 0.0 {
                f = 0.0;
            }
            if f > enter_frac {
                enter_frac = f;
                clip_normal = n;
            }
        } else {
            // Leaving brush
            let mut f = (d1 + DIST_EPSILON) / (d1 - d2);
            if f > 1.0 {
                f = 1.0;
            }
            if f < leave_frac {
                leave_frac = f;
            }
        }
    }

    if !starts_out {
        best.start_solid = true;
        if !gets_out {
            best.all_solid = true;
            best.fraction = 0.0;
        }
        return;
    }

    if enter_frac < leave_frac && enter_frac > -1.0 && enter_frac < best.fraction {
        best.fraction = enter_frac.max(0.0);
        best.plane_normal = clip_normal;
        best.surface_flags = brush.surface_flags;
        best.material_id = brush.material_id.clone();
        best.brush_id = Some(brush.id);
    }
}
