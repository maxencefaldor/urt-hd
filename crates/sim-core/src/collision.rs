use crate::math::{Aabb, Vec3};
use crate::state::surface_flags;
use serde::{Deserialize, Serialize};

/// Exact Quake III / Urban Terror `SURFACE_CLIP_EPSILON` (`1/8` QU).
pub const DIST_EPSILON: f32 = 0.125;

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

/// Output entry for authentic UrT bullet wallbang penetration through convex brushes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PenetrationHit {
    pub entry_pos: Vec3,
    pub exit_pos: Vec3,
    pub normal: Vec3,
    pub exit_normal: Vec3,
    pub distance: f32,
    pub thickness: f32,
    pub material_id: String,
    pub brush_id: Option<u32>,
    /// Damage multiplier remaining after exiting this brush (`0.0` if the round stopped inside).
    pub remaining_damage_mult: f32,
    /// `true` if the round pierced completely through this brush.
    pub penetrated: bool,
}

/// Material penetration resistance factor (wood = 1.0 baseline, concrete/metal = much harder).
pub fn material_penetration_hardness(material_id: &str) -> f32 {
    let lower = material_id.to_ascii_lowercase();
    if lower.starts_with("wood/") || lower.contains("crate") {
        1.0
    } else if lower.starts_with("ice/") || lower.starts_with("glass/") {
        0.6
    } else if lower.starts_with("brick/") {
        2.2
    } else if lower.starts_with("concrete/") || lower.starts_with("asphalt/") {
        3.0
    } else if lower.starts_with("metal/") || lower.starts_with("ladder/") || lower.starts_with("hazard/") {
        3.5
    } else {
        2.5
    }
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

/// Liquid volume classification extracted from Quake III / UrT BSP `CONTENTS_*` flags.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub enum LiquidKind {
    Water,
    Slime,
    Lava,
}

impl LiquidKind {
    /// Numeric water type code exposed to simulation & WASM snapshot (`1=water, 2=slime, 3=lava`).
    #[inline]
    pub const fn to_water_type(self) -> u8 {
        match self {
            LiquidKind::Water => 1,
            LiquidKind::Slime => 2,
            LiquidKind::Lava => 3,
        }
    }

    /// Priority rank when multiple liquid volumes overlap (`Lava > Slime > Water`).
    #[inline]
    pub const fn priority(self) -> u8 {
        self.to_water_type()
    }
}

/// Non-solid convex liquid volume (`CONTENTS_WATER` / `CONTENTS_SLIME` / `CONTENTS_LAVA`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiquidVolume {
    pub kind: LiquidKind,
    pub bounds: Aabb,
    pub planes: Vec<Plane>,
}

impl LiquidVolume {
    /// Creates an axis-aligned box liquid volume.
    pub fn from_box(kind: LiquidKind, min: Vec3, max: Vec3) -> Self {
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
            kind,
            bounds: Aabb::new(min, max),
            planes,
        }
    }

    /// Exact convex half-space containment test (fast-culled by tight AABB).
    #[inline]
    pub fn contains_point(&self, p: Vec3) -> bool {
        if p.x < self.bounds.min.x
            || p.x > self.bounds.max.x
            || p.y < self.bounds.min.y
            || p.y > self.bounds.max.y
            || p.z < self.bounds.min.z
            || p.z > self.bounds.max.z
        {
            return false;
        }
        if self.planes.is_empty() {
            return true;
        }
        self.planes
            .iter()
            .all(|pl| pl.normal.dot(p) <= pl.dist + 1e-3)
    }
}

/// Native Quake III / Urban Terror `trigger_push` ballistic jump-pad volume.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PushTrigger {
    pub bounds: Aabb,
    pub launch_vel: Vec3,
}

/// BVH-accelerated convex brush collision world shared identically by WASM client and server.
#[derive(Clone, Debug)]
pub struct CollisionWorld {
    brushes: Vec<ConvexBrush>,
    root: Option<BvhNode>,
    liquid_volumes: Vec<LiquidVolume>,
}

impl CollisionWorld {
    pub fn new(brushes: Vec<ConvexBrush>) -> Self {
        Self::with_liquids(brushes, Vec::new())
    }

    pub fn with_liquids(brushes: Vec<ConvexBrush>, liquid_volumes: Vec<LiquidVolume>) -> Self {
        let root = if brushes.is_empty() {
            None
        } else {
            let indices: Vec<usize> = (0..brushes.len()).collect();
            Some(BvhNode::build(&brushes, indices))
        };
        Self {
            brushes,
            root,
            liquid_volumes,
        }
    }

    pub fn brushes(&self) -> &[ConvexBrush] {
        &self.brushes
    }

    pub fn liquid_volumes(&self) -> &[LiquidVolume] {
        &self.liquid_volumes
    }

    pub fn set_liquid_volumes(&mut self, liquid_volumes: Vec<LiquidVolume>) {
        self.liquid_volumes = liquid_volumes;
    }

    /// Queries liquid contents at world point `p` against all convex `liquid_volumes`
    /// (AABB fast-culled, then exact half-space test). Returns `None` if dry.
    #[inline]
    pub fn point_contents(&self, p: Vec3) -> Option<LiquidKind> {
        if self.liquid_volumes.is_empty() {
            return None;
        }
        let mut best: Option<LiquidKind> = None;
        for vol in &self.liquid_volumes {
            if vol.contains_point(p) {
                match best {
                    None => best = Some(vol.kind),
                    Some(prev) if vol.kind.priority() > prev.priority() => best = Some(vol.kind),
                    _ => {}
                }
            }
        }
        best
    }

    /// Exact zero-extent ray trace against all convex brushes.
    #[inline]
    pub fn ray_trace(&self, start: Vec3, end: Vec3) -> TraceResult {
        self.box_trace(start, end, Vec3::ZERO, Vec3::ZERO)
    }

    /// Authentic UrT wallbang ray trace through wood crates and thin cover.
    /// Returns ordered surface hits along `(start, dir)` up to `max_dist`, computing
    /// exact thickness and remaining damage multiplier from `penetration_power` in `[0.0, 1.0]`.
    pub fn ray_trace_penetration(
        &self,
        start: Vec3,
        dir: Vec3,
        max_dist: f32,
        penetration_power: f32,
    ) -> Vec<PenetrationHit> {
        let dir_norm = dir.normalize_or_zero();
        if dir_norm.length_sq() < 0.5 || max_dist <= 0.0 {
            return Vec::new();
        }
        let Some(root) = &self.root else {
            return Vec::new();
        };

        let end = start.add(dir_norm.mul(max_dist));
        let query_bounds = Aabb::expand_by_swept_hull(start, end, Vec3::ZERO, Vec3::ZERO);

        let mut raw_hits: Vec<(f32, f32, Vec3, Vec3, usize)> = Vec::new();
        self.collect_ray_brush_hits(root, &query_bounds, start, dir_norm, max_dist, &mut raw_hits);
        raw_hits.sort_by(|a, b| a.0.total_cmp(&b.0));

        let max_budget = penetration_power.max(0.0) * 160.0;
        let mut remaining_budget = max_budget;
        let mut damage_mult = 1.0_f32;
        let mut cursor_t = 0.0_f32;
        let mut results = Vec::new();

        for (t_enter, t_exit, enter_normal, exit_normal, brush_idx) in raw_hits {
            if results.len() >= 8 {
                break;
            }
            if t_exit <= cursor_t + 1e-3 {
                continue;
            }
            let eff_enter = t_enter.max(cursor_t);
            let thickness = (t_exit - eff_enter).max(0.0);
            let brush = &self.brushes[brush_idx];
            let hardness = material_penetration_hardness(&brush.material_id);
            let cost = thickness * hardness + 2.0 * hardness;

            let can_penetrate = penetration_power > 0.0
                && cost < remaining_budget
                && t_exit < max_dist - 0.1;

            let entry_pos = start.add(dir_norm.mul(eff_enter));
            let exit_pos = start.add(dir_norm.mul(t_exit));

            if can_penetrate {
                remaining_budget -= cost;
                let loss = (cost / max_budget.max(1e-5)) * 0.65;
                damage_mult = (damage_mult * (1.0 - loss).clamp(0.15, 0.96)).max(0.10);
                results.push(PenetrationHit {
                    entry_pos,
                    exit_pos,
                    normal: enter_normal,
                    exit_normal,
                    distance: eff_enter,
                    thickness,
                    material_id: brush.material_id.clone(),
                    brush_id: Some(brush.id),
                    remaining_damage_mult: damage_mult,
                    penetrated: true,
                });
                cursor_t = t_exit;
            } else {
                results.push(PenetrationHit {
                    entry_pos,
                    exit_pos: entry_pos,
                    normal: enter_normal,
                    exit_normal,
                    distance: eff_enter,
                    thickness,
                    material_id: brush.material_id.clone(),
                    brush_id: Some(brush.id),
                    remaining_damage_mult: 0.0,
                    penetrated: false,
                });
                break;
            }
        }

        results
    }

    fn collect_ray_brush_hits(
        &self,
        node: &BvhNode,
        query_bounds: &Aabb,
        start: Vec3,
        dir: Vec3,
        max_dist: f32,
        out: &mut Vec<(f32, f32, Vec3, Vec3, usize)>,
    ) {
        if !node.bounds().intersects(*query_bounds) {
            return;
        }
        match node {
            BvhNode::Leaf { brush_indices, .. } => {
                for &idx in brush_indices {
                    let brush = &self.brushes[idx];
                    if brush.bounds.intersects(*query_bounds) {
                        if let Some((t_enter, t_exit, enter_n, exit_n)) =
                            ray_intersect_convex_brush(brush, start, dir, max_dist)
                        {
                            out.push((t_enter, t_exit, enter_n, exit_n, idx));
                        }
                    }
                }
            }
            BvhNode::Internal { left, right, .. } => {
                self.collect_ray_brush_hits(left, query_bounds, start, dir, max_dist, out);
                self.collect_ray_brush_hits(right, query_bounds, start, dir, max_dist, out);
            }
        }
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

/// Exact Cyrus-Beck ray-vs-convex-brush slab intersection returning `(t_enter, t_exit, enter_normal, exit_normal)`.
fn ray_intersect_convex_brush(
    brush: &ConvexBrush,
    start: Vec3,
    dir: Vec3,
    max_dist: f32,
) -> Option<(f32, f32, Vec3, Vec3)> {
    let mut t_enter = 0.0_f32;
    let mut t_exit = max_dist;
    let mut enter_normal = Vec3::ZERO;
    let mut exit_normal = Vec3::ZERO;
    let mut hit_enter = false;
    let mut hit_exit = false;

    for plane in &brush.planes {
        let n = plane.normal;
        let denom = n.dot(dir);
        let numer = plane.dist - n.dot(start);

        if denom.abs() < 1e-7 {
            if numer < -1e-4 {
                return None;
            }
            continue;
        }

        let t = numer / denom;
        if denom < 0.0 {
            if t > t_enter || (!hit_enter && t >= 0.0) {
                t_enter = t;
                enter_normal = n;
                hit_enter = true;
            }
        } else if t < t_exit || (!hit_exit && t <= max_dist) {
            t_exit = t;
            exit_normal = n;
            hit_exit = true;
        }

        if t_enter > t_exit {
            return None;
        }
    }

    if t_exit <= 1e-4 || t_enter > max_dist {
        return None;
    }
    if !hit_enter {
        enter_normal = dir.mul(-1.0);
    }
    if !hit_exit {
        exit_normal = dir;
    }
    Some((t_enter.max(0.0), t_exit.min(max_dist), enter_normal, exit_normal))
}
