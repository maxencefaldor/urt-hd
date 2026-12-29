use crate::parser::{parse_map, MapBrush, MapDocument, MapEntity, ParseError};
use serde::{Deserialize, Serialize};
use sim_core::{surface_flags, Aabb, ArenaDefinition, BrushRenderShape, ConvexBrush, Plane, Vec3};
use std::collections::HashMap;
use std::fmt;

const VERTEX_EPSILON: f64 = 1e-3;
const DET_EPSILON: f64 = 1e-7;
const MIN_BRUSH_EXTENT: f64 = 1e-2;

/// Error returned while parsing or compiling a `.map` into an `ArenaDefinition`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompileError {
    Parse(ParseError),
    NoValidBrushes,
    InvalidSpawnProperty(String),
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CompileError::Parse(err) => write!(f, "{err}"),
            CompileError::NoValidBrushes => {
                write!(f, "map contains no valid convex solid brushes")
            }
            CompileError::InvalidSpawnProperty(msg) => {
                write!(f, "invalid spawn property: {msg}")
            }
        }
    }
}

impl std::error::Error for CompileError {}

impl From<ParseError> for CompileError {
    fn from(err: ParseError) -> Self {
        CompileError::Parse(err)
    }
}

/// Extracted spawn point metadata from `.map` point entities.
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnPoint {
    pub classname: String,
    pub pos: Vec3,
    pub yaw_rad: f32,
}

/// Extracted point-light entity metadata from `.map` point entities (`urt_light`, `castle_light`, `light`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MapLight {
    pub pos: Vec3,
    pub color: String,
    pub intensity: f32,
    pub distance: f32,
    pub flicker: bool,
    pub kind: String,
}

/// Extracted architectural plaque / Easter Egg landmark metadata from `.map` point entities (`urt_landmark`, `info_landmark`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MapLandmark {
    pub pos: Vec3,
    pub title: String,
    pub subtitle: String,
    pub accent: String,
    pub yaw: f32,
    pub kind: String,
}

/// Serializable envelope flattening `sim_core::ArenaDefinition` with optional renderer metadata (`lights`, `landmarks`).
#[derive(Clone, Debug, Serialize)]
struct CompiledArenaExport<'a> {
    #[serde(flatten)]
    arena: &'a ArenaDefinition,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    lights: &'a Vec<MapLight>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    landmarks: &'a Vec<MapLandmark>,
}

/// Output of compiling a `.map` file: the `sim-core` `ArenaDefinition` plus compilation diagnostics and optional visual metadata.
#[derive(Clone, Debug)]
pub struct CompiledMap {
    pub arena: ArenaDefinition,
    pub spawns: Vec<SpawnPoint>,
    pub lights: Vec<MapLight>,
    pub landmarks: Vec<MapLandmark>,
    pub discarded_brushes: usize,
}

impl CompiledMap {
    /// Serializes the compiled arena (plus optional `lights` and `landmarks` metadata) into pretty JSON
    /// fully compatible with `sim_core::ArenaDefinition` deserialization.
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(&CompiledArenaExport {
            arena: &self.arena,
            lights: &self.lights,
            landmarks: &self.landmarks,
        })
    }
}

#[derive(Copy, Clone, Debug)]
struct DVec3 {
    x: f64,
    y: f64,
    z: f64,
}

impl DVec3 {
    fn from_arr(a: [f64; 3]) -> Self {
        Self {
            x: a[0],
            y: a[1],
            z: a[2],
        }
    }

    fn add(self, rhs: Self) -> Self {
        Self {
            x: self.x + rhs.x,
            y: self.y + rhs.y,
            z: self.z + rhs.z,
        }
    }

    fn sub(self, rhs: Self) -> Self {
        Self {
            x: self.x - rhs.x,
            y: self.y - rhs.y,
            z: self.z - rhs.z,
        }
    }

    fn mul(self, s: f64) -> Self {
        Self {
            x: self.x * s,
            y: self.y * s,
            z: self.z * s,
        }
    }

    fn dot(self, rhs: Self) -> f64 {
        self.x * rhs.x + self.y * rhs.y + self.z * rhs.z
    }

    fn cross(self, rhs: Self) -> Self {
        Self {
            x: self.y * rhs.z - self.z * rhs.y,
            y: self.z * rhs.x - self.x * rhs.z,
            z: self.x * rhs.y - self.y * rhs.x,
        }
    }

    fn length(self) -> f64 {
        self.dot(self).sqrt()
    }

    fn normalize(self) -> Option<Self> {
        let len = self.length();
        if len > 1e-8 {
            Some(self.mul(1.0 / len))
        } else {
            None
        }
    }

    fn to_vec3(self) -> Vec3 {
        Vec3::new(clean_f32(self.x), clean_f32(self.y), clean_f32(self.z))
    }
}

#[inline]
fn clean_f32(v: f64) -> f32 {
    let f = v as f32;
    if f.abs() < 1e-6 {
        0.0
    } else {
        f
    }
}

#[derive(Copy, Clone, Debug)]
struct DPlane {
    normal: DVec3,
    dist: f64,
}

impl DPlane {
    /// Computes outward-facing half-space plane from 3 Quake CW points (`n = (p0 - p1) x (p2 - p1)`).
    fn from_quake_points(pts: [[f64; 3]; 3]) -> Option<Self> {
        let p0 = DVec3::from_arr(pts[0]);
        let p1 = DVec3::from_arr(pts[1]);
        let p2 = DVec3::from_arr(pts[2]);
        let t1 = p0.sub(p1);
        let t2 = p2.sub(p1);
        let normal = t1.cross(t2).normalize()?;
        let dist = normal.dot(p0);
        Some(Self { normal, dist })
    }

    fn to_sim_plane(self) -> Plane {
        Plane {
            normal: self.normal.to_vec3(),
            dist: clean_f32(self.dist),
        }
    }
}

/// Returns `true` for Quake / TrenchBroom utility textures that should not determine visible brush materials.
fn is_tool_texture(tex_lower: &str) -> bool {
    let leaf = tex_lower.rsplit('/').next().unwrap_or(tex_lower);
    matches!(
        leaf,
        "caulk" | "skip" | "nodraw" | "hint" | "hintskip" | "origin" | "areaportal" | "null"
    )
}

/// Returns `true` when every face of a brush uses a non-solid trigger/hint/skip tool texture.
fn is_nonsolid_tool_texture(tex_lower: &str) -> bool {
    let leaf = tex_lower.rsplit('/').next().unwrap_or(tex_lower);
    matches!(
        leaf,
        "trigger" | "skip" | "hint" | "hintskip" | "areaportal" | "origin" | "nodraw"
    )
}

/// Maps a Quake / TrenchBroom texture name to a canonical `(SemanticMaterialId, surface_flags)` pair.
pub fn map_texture_to_material(texture: &str) -> (String, u32) {
    let lower = texture.trim().to_ascii_lowercase();
    let stripped = lower
        .strip_prefix("textures/")
        .unwrap_or(&lower)
        .strip_prefix("urt/")
        .unwrap_or_else(|| lower.strip_prefix("textures/").unwrap_or(&lower));

    // Preserve explicit canonical semantic IDs if authored directly in TrenchBroom.
    match stripped {
        "concrete/floor_grid" => return ("concrete/floor_grid".to_string(), surface_flags::NONE),
        "concrete/urban_wall" => return ("concrete/urban_wall".to_string(), surface_flags::NONE),
        "concrete/platform_clean" => {
            return ("concrete/platform_clean".to_string(), surface_flags::NONE)
        }
        "asphalt/slide_lane" => return ("asphalt/slide_lane".to_string(), surface_flags::NONE),
        "metal/walljump_panel" => {
            return ("metal/walljump_panel".to_string(), surface_flags::NONE)
        }
        "metal/trim_dark" => return ("metal/trim_dark".to_string(), surface_flags::NONE),
        "wood/crate_military" => return ("wood/crate_military".to_string(), surface_flags::NONE),
        "brick/industrial" => return ("brick/industrial".to_string(), surface_flags::NONE),
        "hazard/stripe" => return ("hazard/stripe".to_string(), surface_flags::NONE),
        "ice/slick_pad" => return ("ice/slick_pad".to_string(), surface_flags::SLICK),
        // Castle PBR Semantic Materials
        "castle/ashlar_limestone" => {
            return ("castle/ashlar_limestone".to_string(), surface_flags::NONE)
        }
        "castle/cobblestone" => return ("castle/cobblestone".to_string(), surface_flags::NONE),
        "castle/marble_tile" => return ("castle/marble_tile".to_string(), surface_flags::NONE),
        "castle/oak_timber" => return ("castle/oak_timber".to_string(), surface_flags::NONE),
        "castle/terracotta_roof" => {
            return ("castle/terracotta_roof".to_string(), surface_flags::NONE)
        }
        "castle/crimson_banner" => {
            return ("castle/crimson_banner".to_string(), surface_flags::NONE)
        }
        "castle/stained_glass" => {
            return ("castle/stained_glass".to_string(), surface_flags::NONE)
        }
        "castle/water_basin" => return ("castle/water_basin".to_string(), surface_flags::NONE),
        "castle/gold_relic" => return ("castle/gold_relic".to_string(), surface_flags::NONE),
        "castle/moss_stone" => return ("castle/moss_stone".to_string(), surface_flags::NONE),
        _ => {}
    }

    let mut flags = surface_flags::NONE;
    if stripped.contains("slick") || stripped.contains("ice") {
        flags |= surface_flags::SLICK;
    }
    if stripped.contains("ladder") {
        flags |= surface_flags::LADDER;
    }
    if stripped.contains("nowalljump")
        || stripped.contains("no_walljump")
        || stripped.contains("no_wj")
        || stripped.contains("truss")
    {
        flags |= surface_flags::NO_WALLJUMP;
    }
    if stripped.contains("nodamage") || stripped.contains("no_damage") {
        flags |= surface_flags::NO_DAMAGE;
    }

    let material_id = if stripped.contains("castle_ashlar") || stripped.contains("ashlar_limestone") {
        "castle/ashlar_limestone"
    } else if stripped.contains("castle_cobble") || stripped.contains("cobblestone") {
        "castle/cobblestone"
    } else if stripped.contains("castle_marble") || stripped.contains("marble_tile") {
        "castle/marble_tile"
    } else if stripped.contains("castle_oak") || stripped.contains("oak_timber") {
        "castle/oak_timber"
    } else if stripped.contains("castle_terracotta") || stripped.contains("terracotta_roof") {
        "castle/terracotta_roof"
    } else if stripped.contains("castle_banner") || stripped.contains("crimson_banner") {
        "castle/crimson_banner"
    } else if stripped.contains("castle_stained_glass") || stripped.contains("stained_glass") {
        "castle/stained_glass"
    } else if stripped.contains("castle_water") || stripped.contains("water_basin") {
        "castle/water_basin"
    } else if stripped.contains("castle_gold") || stripped.contains("gold_relic") {
        "castle/gold_relic"
    } else if stripped.contains("castle_moss") || stripped.contains("moss_stone") {
        "castle/moss_stone"
    } else if stripped.contains("slick") || stripped.contains("ice") {
        "ice/slick_pad"
    } else if stripped.contains("ladder") {
        "metal/trim_dark"
    } else if stripped.contains("walljump") || stripped.contains("steel") {
        "metal/walljump_panel"
    } else if stripped.contains("crate") || stripped.contains("wood") {
        "wood/crate_military"
    } else if stripped.contains("asphalt") || stripped.contains("slide") || stripped.contains("road")
    {
        "asphalt/slide_lane"
    } else if stripped.contains("hazard") || stripped.contains("stripe") || stripped.contains("warn")
    {
        "hazard/stripe"
    } else if stripped.contains("brick") {
        "brick/industrial"
    } else if stripped.contains("trim") || stripped.contains("metal") || stripped.contains("truss")
    {
        "metal/trim_dark"
    } else if stripped.contains("platform")
        || stripped.contains("catwalk")
        || stripped.contains("deck")
        || stripped.contains("step")
        || stripped.contains("stair")
    {
        "concrete/platform_clean"
    } else if stripped.contains("floor") || stripped.contains("ground") || stripped.contains("grid")
    {
        "concrete/floor_grid"
    } else {
        "concrete/urban_wall"
    };

    (material_id.to_string(), flags)
}

/// Solves triple-plane intersections to recover all valid convex vertices of a brush.
fn solve_brush_vertices(planes: &[DPlane]) -> Vec<DVec3> {
    let n = planes.len();
    let mut vertices: Vec<DVec3> = Vec::new();

    for i in 0..n {
        for j in (i + 1)..n {
            let n_j_cross_n_k_base = planes[i].normal;
            for k in (j + 1)..n {
                let n1 = n_j_cross_n_k_base;
                let n2 = planes[j].normal;
                let n3 = planes[k].normal;

                let n2_x_n3 = n2.cross(n3);
                let det = n1.dot(n2_x_n3);
                if det.abs() < DET_EPSILON {
                    continue;
                }

                let n3_x_n1 = n3.cross(n1);
                let n1_x_n2 = n1.cross(n2);

                let num = n2_x_n3
                    .mul(planes[i].dist)
                    .add(n3_x_n1.mul(planes[j].dist))
                    .add(n1_x_n2.mul(planes[k].dist));
                let p = num.mul(1.0 / det);

                if !p.x.is_finite() || !p.y.is_finite() || !p.z.is_finite() {
                    continue;
                }

                // Point must lie inside (or on the boundary of) every half-space plane.
                let inside = planes
                    .iter()
                    .all(|pl| pl.normal.dot(p) <= pl.dist + VERTEX_EPSILON);
                if !inside {
                    continue;
                }

                let duplicate = vertices.iter().any(|v| {
                    (v.x - p.x).abs() <= VERTEX_EPSILON
                        && (v.y - p.y).abs() <= VERTEX_EPSILON
                        && (v.z - p.z).abs() <= VERTEX_EPSILON
                });
                if !duplicate {
                    vertices.push(p);
                }
            }
        }
    }

    vertices
}

fn is_axial_plane(n: DVec3) -> bool {
    let ax = n.x.abs();
    let ay = n.y.abs();
    let az = n.z.abs();
    (ax > 0.9999 && ay < 1e-4 && az < 1e-4)
        || (ay > 0.9999 && ax < 1e-4 && az < 1e-4)
        || (az > 0.9999 && ax < 1e-4 && ay < 1e-4)
}

fn infer_render_shape(planes: &[DPlane], min: Vec3, max: Vec3) -> BrushRenderShape {
    let mut non_axial: Vec<DPlane> = planes
        .iter()
        .copied()
        .filter(|p| !is_axial_plane(p.normal))
        .collect();

    if non_axial.len() == 1 {
        let slope = non_axial.remove(0).normal;
        if slope.z > 0.05 {
            if slope.x.abs() > 0.05 && slope.y.abs() < 1e-3 {
                let climb_axis = if slope.x < 0.0 { "+x" } else { "-x" };
                return BrushRenderShape::Ramp {
                    min,
                    max,
                    climb_axis: climb_axis.to_string(),
                };
            }
            if slope.y.abs() > 0.05 && slope.x.abs() < 1e-3 {
                let climb_axis = if slope.y < 0.0 { "+y" } else { "-y" };
                return BrushRenderShape::Ramp {
                    min,
                    max,
                    climb_axis: climb_axis.to_string(),
                };
            }
        }
    }

    BrushRenderShape::Box { min, max }
}

/// Ensures exact Quake III axial bevel planes are present for swept-AABB edge clipping.
fn add_axial_bevel_planes(planes: &mut Vec<DPlane>, min: DVec3, max: DVec3) {
    let axial = [
        DPlane {
            normal: DVec3 { x: 1.0, y: 0.0, z: 0.0 },
            dist: max.x,
        },
        DPlane {
            normal: DVec3 { x: -1.0, y: 0.0, z: 0.0 },
            dist: -min.x,
        },
        DPlane {
            normal: DVec3 { x: 0.0, y: 1.0, z: 0.0 },
            dist: max.y,
        },
        DPlane {
            normal: DVec3 { x: 0.0, y: -1.0, z: 0.0 },
            dist: -min.y,
        },
        DPlane {
            normal: DVec3 { x: 0.0, y: 0.0, z: 1.0 },
            dist: max.z,
        },
        DPlane {
            normal: DVec3 { x: 0.0, y: 0.0, z: -1.0 },
            dist: -min.z,
        },
    ];

    for bevel in axial {
        let already_exists = planes
            .iter()
            .any(|p| p.normal.dot(bevel.normal) > 0.9999 && (p.dist - bevel.dist).abs() < 1e-2);
        if !already_exists {
            planes.push(bevel);
        }
    }
}

fn compile_brush(brush: &MapBrush, id: u32, label: Option<String>) -> Option<ConvexBrush> {
    if brush.faces.len() < 4 {
        return None;
    }

    // Skip purely non-solid tool volumes (triggers, hints, skips).
    let all_nonsolid_tool = brush
        .faces
        .iter()
        .all(|f| is_nonsolid_tool_texture(&f.texture.to_ascii_lowercase()));
    if all_nonsolid_tool {
        return None;
    }

    let mut planes = Vec::with_capacity(brush.faces.len());
    let mut material_counts: HashMap<String, usize> = HashMap::new();
    let mut combined_flags = surface_flags::NONE;
    let mut flagged_material: Option<String> = None;

    for face in &brush.faces {
        let Some(plane) = DPlane::from_quake_points(face.points) else {
            continue;
        };
        // Avoid adding duplicate identical planes.
        if !planes
            .iter()
            .any(|p: &DPlane| p.normal.dot(plane.normal) > 0.9999 && (p.dist - plane.dist).abs() < 1e-3)
        {
            planes.push(plane);
        }

        let tex_lower = face.texture.to_ascii_lowercase();
        if !is_tool_texture(&tex_lower) {
            let (mat, flags) = map_texture_to_material(&face.texture);
            combined_flags |= flags;
            if flags != surface_flags::NONE && flagged_material.is_none() {
                flagged_material = Some(mat.clone());
            }
            *material_counts.entry(mat).or_insert(0) += 1;
        }
    }

    if planes.len() < 4 {
        return None;
    }

    let vertices = solve_brush_vertices(&planes);
    if vertices.len() < 4 {
        return None;
    }

    let mut min_d = vertices[0];
    let mut max_d = vertices[0];
    for v in &vertices[1..] {
        min_d.x = min_d.x.min(v.x);
        min_d.y = min_d.y.min(v.y);
        min_d.z = min_d.z.min(v.z);
        max_d.x = max_d.x.max(v.x);
        max_d.y = max_d.y.max(v.y);
        max_d.z = max_d.z.max(v.z);
    }

    if (max_d.x - min_d.x) < MIN_BRUSH_EXTENT
        || (max_d.y - min_d.y) < MIN_BRUSH_EXTENT
        || (max_d.z - min_d.z) < MIN_BRUSH_EXTENT
    {
        return None;
    }

    let min = min_d.to_vec3();
    let max = max_d.to_vec3();
    let render_shape = infer_render_shape(&planes, min, max);
    add_axial_bevel_planes(&mut planes, min_d, max_d);

    let material_id = if let Some(mat) = flagged_material {
        mat
    } else {
        material_counts
            .into_iter()
            .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
            .map(|(mat, _)| mat)
            .unwrap_or_else(|| "concrete/urban_wall".to_string())
    };

    let sim_planes: Vec<Plane> = planes.into_iter().map(DPlane::to_sim_plane).collect();

    Some(ConvexBrush {
        id,
        bounds: Aabb::new(min, max),
        planes: sim_planes,
        material_id,
        surface_flags: combined_flags,
        render_shape,
        label,
    })
}

fn is_solid_brush_entity(classname: &str) -> bool {
    matches!(
        classname,
        "worldspawn" | "func_detail" | "func_group" | "func_wall" | "func_static" | "func_illusionary"
    ) && classname != "func_illusionary"
}

fn is_spawn_entity(classname: &str) -> bool {
    matches!(
        classname,
        "info_player_start"
            | "info_player_deathmatch"
            | "info_ut_spawn"
            | "team_CTF_redspawn"
            | "team_CTF_bluespawn"
    )
}

fn parse_vec3_property(raw: &str) -> Result<Vec3, CompileError> {
    let parts: Vec<&str> = raw.split_whitespace().collect();
    if parts.len() != 3 {
        return Err(CompileError::InvalidSpawnProperty(format!(
            "expected 3 coordinates in origin '{raw}'"
        )));
    }
    let x = parts[0]
        .parse::<f32>()
        .map_err(|_| CompileError::InvalidSpawnProperty(format!("invalid origin x in '{raw}'")))?;
    let y = parts[1]
        .parse::<f32>()
        .map_err(|_| CompileError::InvalidSpawnProperty(format!("invalid origin y in '{raw}'")))?;
    let z = parts[2]
        .parse::<f32>()
        .map_err(|_| CompileError::InvalidSpawnProperty(format!("invalid origin z in '{raw}'")))?;
    Ok(Vec3::new(x, y, z))
}

fn extract_spawn(entity: &MapEntity) -> Result<Option<SpawnPoint>, CompileError> {
    let Some(classname) = entity.classname() else {
        return Ok(None);
    };
    if !is_spawn_entity(classname) {
        return Ok(None);
    }
    let Some(origin_raw) = entity.get("origin") else {
        return Ok(None);
    };
    let pos = parse_vec3_property(origin_raw)?;
    let angle_deg = entity
        .get("angle")
        .map(|raw| {
            raw.trim().parse::<f32>().map_err(|_| {
                CompileError::InvalidSpawnProperty(format!("invalid angle '{raw}' on {classname}"))
            })
        })
        .transpose()?
        .unwrap_or(0.0);

    Ok(Some(SpawnPoint {
        classname: classname.to_string(),
        pos,
        yaw_rad: angle_deg.to_radians(),
    }))
}

fn is_light_entity(classname: &str) -> bool {
    matches!(classname, "urt_light" | "castle_light" | "light")
}

fn is_landmark_entity(classname: &str) -> bool {
    matches!(classname, "urt_landmark" | "info_landmark")
}

fn parse_bool_property(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

fn extract_light(entity: &MapEntity) -> Result<Option<MapLight>, CompileError> {
    let Some(classname) = entity.classname() else {
        return Ok(None);
    };
    if !is_light_entity(classname) {
        return Ok(None);
    }
    let Some(origin_raw) = entity.get("origin") else {
        return Ok(None);
    };
    let pos = parse_vec3_property(origin_raw)?;
    let color = entity
        .get("color")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "#ff9a42".to_string());
    let intensity = entity
        .get("intensity")
        .or_else(|| entity.get("light"))
        .map(|raw| {
            raw.trim().parse::<f32>().map_err(|_| {
                CompileError::InvalidSpawnProperty(format!(
                    "invalid intensity '{raw}' on {classname}"
                ))
            })
        })
        .transpose()?
        .unwrap_or(18.0);
    let distance = entity
        .get("distance")
        .map(|raw| {
            raw.trim().parse::<f32>().map_err(|_| {
                CompileError::InvalidSpawnProperty(format!(
                    "invalid distance '{raw}' on {classname}"
                ))
            })
        })
        .transpose()?
        .unwrap_or(480.0);
    let flicker = entity
        .get("flicker")
        .map(parse_bool_property)
        .unwrap_or(true);
    let kind = entity
        .get("kind")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "brazier".to_string());

    Ok(Some(MapLight {
        pos,
        color,
        intensity,
        distance,
        flicker,
        kind,
    }))
}

fn extract_landmark(entity: &MapEntity) -> Result<Option<MapLandmark>, CompileError> {
    let Some(classname) = entity.classname() else {
        return Ok(None);
    };
    if !is_landmark_entity(classname) {
        return Ok(None);
    }
    let Some(origin_raw) = entity.get("origin") else {
        return Ok(None);
    };
    let pos = parse_vec3_property(origin_raw)?;
    let title = entity
        .get("title")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "LANDMARK".to_string());
    let subtitle = entity
        .get("subtitle")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let accent = entity
        .get("accent")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "#e8b84b".to_string());
    let yaw = if let Some(raw_yaw) = entity.get("yaw") {
        raw_yaw.trim().parse::<f32>().map_err(|_| {
            CompileError::InvalidSpawnProperty(format!("invalid yaw '{raw_yaw}' on {classname}"))
        })?
    } else if let Some(raw_angle) = entity.get("angle") {
        raw_angle
            .trim()
            .parse::<f32>()
            .map_err(|_| {
                CompileError::InvalidSpawnProperty(format!(
                    "invalid angle '{raw_angle}' on {classname}"
                ))
            })?
            .to_radians()
    } else {
        0.0
    };
    let kind = entity
        .get("kind")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "plaque".to_string());

    Ok(Some(MapLandmark {
        pos,
        title,
        subtitle,
        accent,
        yaw,
        kind,
    }))
}

/// Compiles a parsed `MapDocument` into a `CompiledMap` containing a valid `sim_core::ArenaDefinition`.
pub fn compile_document(
    doc: &MapDocument,
    fallback_name: &str,
) -> Result<CompiledMap, CompileError> {
    let mut arena_name = fallback_name.to_string();
    let mut brushes = Vec::new();
    let mut spawns = Vec::new();
    let mut lights = Vec::new();
    let mut landmarks = Vec::new();
    let mut discarded_brushes = 0usize;
    let mut next_id = 1u32;

    for entity in &doc.entities {
        let classname = entity.classname().unwrap_or("");
        if classname == "worldspawn" {
            if let Some(msg) = entity.get("message").or_else(|| entity.get("_arena_name")) {
                let trimmed = msg.trim();
                if !trimmed.is_empty() {
                    arena_name = trimmed.to_string();
                }
            }
        }

        if let Some(spawn) = extract_spawn(entity)? {
            spawns.push(spawn);
        }
        if let Some(light) = extract_light(entity)? {
            lights.push(light);
        }
        if let Some(landmark) = extract_landmark(entity)? {
            landmarks.push(landmark);
        }

        if is_solid_brush_entity(classname) {
            let entity_label = entity
                .get("_label")
                .or_else(|| entity.get("targetname"))
                .map(str::to_string);
            for raw_brush in &entity.brushes {
                if let Some(compiled) = compile_brush(raw_brush, next_id, entity_label.clone()) {
                    brushes.push(compiled);
                    next_id += 1;
                } else {
                    discarded_brushes += 1;
                }
            }
        }
    }

    if brushes.is_empty() {
        return Err(CompileError::NoValidBrushes);
    }

    // Prefer `info_player_start`, then any other extracted spawn entity, else safe origin above Z=0.
    let primary_spawn = spawns
        .iter()
        .find(|s| s.classname == "info_player_start")
        .or_else(|| spawns.first());

    let (spawn_pos, spawn_yaw) = match primary_spawn {
        Some(s) => (s.pos, s.yaw_rad),
        None => (Vec3::new(0.0, 0.0, 28.0), 0.0),
    };

    let arena = ArenaDefinition {
        name: arena_name,
        spawn_pos,
        spawn_yaw,
        brushes,
    };

    Ok(CompiledMap {
        arena,
        spawns,
        lights,
        landmarks,
        discarded_brushes,
    })
}

/// Parses and compiles a `.map` source string into a `CompiledMap`.
pub fn compile_map_str(input: &str, fallback_name: &str) -> Result<CompiledMap, CompileError> {
    let doc = parse_map(input)?;
    compile_document(&doc, fallback_name)
}

/// Parses and compiles a `.map` source string directly into a `sim_core::ArenaDefinition`.
pub fn compile_map_to_arena(
    input: &str,
    fallback_name: &str,
) -> Result<ArenaDefinition, CompileError> {
    Ok(compile_map_str(input, fallback_name)?.arena)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim_core::{pmove_step, CollisionWorld, PhysicsConfig, PlayerInput, PlayerState};
    use std::path::PathBuf;

    fn make_box_brush_text(min: (f64, f64, f64), max: (f64, f64, f64), tex: &str) -> String {
        let (x0, y0, z0) = min;
        let (x1, y1, z1) = max;
        format!(
            "{{
  ( {x0} {y1} {z1} ) ( {x1} {y1} {z1} ) ( {x1} {y0} {z1} ) {tex} [ 1 0 0 0 ] [ 0 -1 0 0 ] 0 1 1
  ( {x0} {y0} {z0} ) ( {x1} {y0} {z0} ) ( {x1} {y1} {z0} ) {tex} [ 1 0 0 0 ] [ 0 -1 0 0 ] 0 1 1
  ( {x1} {y0} {z1} ) ( {x1} {y1} {z1} ) ( {x1} {y1} {z0} ) {tex} [ 0 1 0 0 ] [ 0 0 -1 0 ] 0 1 1
  ( {x0} {y1} {z1} ) ( {x0} {y0} {z1} ) ( {x0} {y0} {z0} ) {tex} [ 0 1 0 0 ] [ 0 0 -1 0 ] 0 1 1
  ( {x1} {y1} {z1} ) ( {x0} {y1} {z1} ) ( {x0} {y1} {z0} ) {tex} [ 1 0 0 0 ] [ 0 0 -1 0 ] 0 1 1
  ( {x0} {y0} {z1} ) ( {x1} {y0} {z1} ) ( {x1} {y0} {z0} ) {tex} [ 1 0 0 0 ] [ 0 0 -1 0 ] 0 1 1
}}"
        )
    }

    #[test]
    fn maps_quake_textures_to_semantic_materials_and_flags() {
        assert_eq!(
            map_texture_to_material("concrete_floor"),
            ("concrete/floor_grid".to_string(), surface_flags::NONE)
        );
        assert_eq!(
            map_texture_to_material("walljump_steel"),
            ("metal/walljump_panel".to_string(), surface_flags::NONE)
        );
        assert_eq!(
            map_texture_to_material("crate_wood"),
            ("wood/crate_military".to_string(), surface_flags::NONE)
        );
        assert_eq!(
            map_texture_to_material("slide_asphalt"),
            ("asphalt/slide_lane".to_string(), surface_flags::NONE)
        );
        assert_eq!(
            map_texture_to_material("hazard"),
            ("hazard/stripe".to_string(), surface_flags::NONE)
        );
        assert_eq!(
            map_texture_to_material("slick_ice"),
            ("ice/slick_pad".to_string(), surface_flags::SLICK)
        );
        assert_eq!(
            map_texture_to_material("ladder"),
            ("metal/trim_dark".to_string(), surface_flags::LADDER)
        );
        assert_eq!(
            map_texture_to_material("brick"),
            ("brick/industrial".to_string(), surface_flags::NONE)
        );
    }

    #[test]
    fn computes_exact_tight_aabb_and_discards_degenerate_brush() {
        let floor = make_box_brush_text((-128.0, -128.0, -32.0), (128.0, 128.0, 0.0), "concrete_floor");
        // Degenerate brush: opposing planes cross past each other (empty interior)
        let degenerate = r#"{
  ( 0 0 0 ) ( 0 1 0 ) ( 0 1 1 ) concrete_wall 0 0 0 1 1
  ( 10 0 0 ) ( 10 0 1 ) ( 10 1 1 ) concrete_wall 0 0 0 1 1
  ( 0 0 10 ) ( 10 0 10 ) ( 10 10 10 ) concrete_wall 0 0 0 1 1
  ( 0 0 0 ) ( 10 0 0 ) ( 10 10 0 ) concrete_wall 0 0 0 1 1
}"#;
        let map_src = format!(
            r#"{{
  "classname" "worldspawn"
  "message" "box_test"
  {floor}
  {degenerate}
}}
{{
  "classname" "info_player_start"
  "origin" "0 0 28"
  "angle" "90"
}}"#
        );

        let compiled = compile_map_str(&map_src, "fallback").expect("map should compile");
        assert_eq!(compiled.arena.name, "box_test");
        assert_eq!(compiled.arena.brushes.len(), 1);
        assert_eq!(compiled.discarded_brushes, 1);

        let b = &compiled.arena.brushes[0];
        assert_eq!(b.bounds.min, Vec3::new(-128.0, -128.0, -32.0));
        assert_eq!(b.bounds.max, Vec3::new(128.0, 128.0, 0.0));
        assert_eq!(b.material_id, "concrete/floor_grid");
        assert_eq!(compiled.arena.spawn_pos, Vec3::new(0.0, 0.0, 28.0));
        assert!((compiled.arena.spawn_yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
    }

    #[test]
    fn compiles_ramp_brush_with_walkable_slope() {
        // Wedge rising along +X from (0, 0, 0) to (128, 64, 64)
        let ramp_map = r#"{
  "classname" "worldspawn"
  "message" "ramp_test"
  {
    ( 0 0 0 ) ( 128 0 0 ) ( 128 64 0 ) slide_asphalt [ 1 0 0 0 ] [ 0 -1 0 0 ] 0 1 1
    ( 128 0 64 ) ( 128 64 64 ) ( 128 64 0 ) slide_asphalt [ 0 1 0 0 ] [ 0 0 -1 0 ] 0 1 1
    ( 128 64 64 ) ( 0 64 0 ) ( 128 64 0 ) slide_asphalt [ 1 0 0 0 ] [ 0 0 -1 0 ] 0 1 1
    ( 0 0 0 ) ( 128 0 64 ) ( 128 0 0 ) slide_asphalt [ 1 0 0 0 ] [ 0 0 -1 0 ] 0 1 1
    ( 0 64 0 ) ( 128 64 64 ) ( 128 0 64 ) slide_asphalt [ 1 0 0 0 ] [ 0 -1 0 0 ] 0 1 1
  }
}"#;
        let arena = compile_map_to_arena(ramp_map, "fallback").expect("ramp compiles");
        assert_eq!(arena.brushes.len(), 1);
        let brush = &arena.brushes[0];
        assert_eq!(brush.bounds.min, Vec3::new(0.0, 0.0, 0.0));
        assert_eq!(brush.bounds.max, Vec3::new(128.0, 64.0, 64.0));
        assert_eq!(
            brush.render_shape,
            BrushRenderShape::Ramp {
                min: Vec3::new(0.0, 0.0, 0.0),
                max: Vec3::new(128.0, 64.0, 64.0),
                climb_axis: "+x".to_string(),
            }
        );

        let world = CollisionWorld::new(arena.brushes);
        let trace = world.box_trace(
            Vec3::new(64.0, 32.0, 96.0),
            Vec3::new(64.0, 32.0, 0.0),
            Vec3::ZERO,
            Vec3::ZERO,
        );
        assert!(trace.fraction < 1.0, "ray from above should hit ramp surface");
        assert!(
            (trace.end_pos.z - 32.0).abs() < 0.2,
            "midpoint of 0..64 ramp should be at z=32, got {}",
            trace.end_pos.z
        );
        assert!(
            trace.plane_normal.z >= 0.7,
            "ramp normal.z ({}) must be walkable",
            trace.plane_normal.z
        );
    }

    #[test]
    fn compiles_ut_turnpike_mini_into_playable_collision_bvh() {
        let map_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/maps/ut_turnpike_mini.map");
        let raw = std::fs::read_to_string(&map_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", map_path.display()));

        let compiled = compile_map_str(&raw, "ut_turnpike_mini")
            .expect("ut_turnpike_mini.map must compile cleanly");
        assert_eq!(compiled.discarded_brushes, 0, "no degenerate brushes allowed");
        assert_eq!(compiled.arena.name, "ut_turnpike_mini");
        assert!(
            compiled.arena.brushes.len() >= 25,
            "expected rich UrT courtyard map, got {} brushes",
            compiled.arena.brushes.len()
        );
        assert!(
            compiled.spawns.len() >= 3,
            "expected primary + team spawns, got {}",
            compiled.spawns.len()
        );

        // Verify JSON round-trip compatibility with sim_core::ArenaDefinition
        let json = serde_json::to_string(&compiled.arena).expect("serialize ArenaDefinition");
        let roundtrip: ArenaDefinition =
            serde_json::from_str(&json).expect("deserialize ArenaDefinition");
        assert_eq!(roundtrip.brushes.len(), compiled.arena.brushes.len());

        // Verify semantic materials & surface flags are populated across the compiled map
        let materials: Vec<&str> = roundtrip
            .brushes
            .iter()
            .map(|b| b.material_id.as_str())
            .collect();
        assert!(materials.contains(&"concrete/floor_grid"));
        assert!(materials.contains(&"metal/walljump_panel"));
        assert!(materials.contains(&"wood/crate_military"));
        assert!(materials.contains(&"asphalt/slide_lane"));
        assert!(materials.contains(&"hazard/stripe"));
        assert!(materials.contains(&"ice/slick_pad"));
        assert!(materials.contains(&"brick/industrial"));
        assert!(
            roundtrip
                .brushes
                .iter()
                .any(|b| (b.surface_flags & surface_flags::SLICK) != 0),
            "slick ice pad must carry SLICK surface flag"
        );
        assert!(
            roundtrip
                .brushes
                .iter()
                .any(|b| (b.surface_flags & surface_flags::LADDER) != 0),
            "catwalk ladder must carry LADDER surface flag"
        );
        assert!(
            roundtrip
                .brushes
                .iter()
                .any(|b| matches!(b.render_shape, BrushRenderShape::Ramp { .. })),
            "catwalk ramp must compile as BrushRenderShape::Ramp"
        );

        // Build exact sim-core CollisionWorld BVH and run live 125Hz physics checks!
        let cfg = PhysicsConfig::urt_authentic();
        let world = CollisionWorld::new(roundtrip.brushes);

        // 1. Spawn trace must not be stuck in solid geometry
        let spawn_trace = world.box_trace(
            roundtrip.spawn_pos,
            roundtrip.spawn_pos,
            cfg.hull_mins,
            cfg.stand_hull_maxs,
        );
        assert!(
            !spawn_trace.start_solid && !spawn_trace.all_solid,
            "spawn point {:?} must be clear of solids",
            roundtrip.spawn_pos
        );

        // 2. Player settles onto walkable floor and walks forward across courtyard
        let mut player = PlayerState::spawn(roundtrip.spawn_pos, roundtrip.spawn_yaw, &cfg);
        for tick in 1..=80u32 {
            let input = PlayerInput {
                tick,
                forward: 1.0,
                right: 0.0,
                yaw: roundtrip.spawn_yaw,
                pitch: 0.0,
                buttons: 0,
            };
            pmove_step(&mut player, &input, &world, &cfg);
        }
        assert!(
            player.on_ground,
            "player must stand solidly on walkable floor after 60 ticks"
        );
        assert!(
            (player.pos.z - 24.0).abs() < 0.5,
            "standing hull center on z=0 floor should be z=24, got {}",
            player.pos.z
        );
        assert_eq!(player.ground_material_id, "concrete/floor_grid");
        assert!(
            player.pos.x > roundtrip.spawn_pos.x + 60.0,
            "player should move freely forward from spawn ({} -> {})",
            roundtrip.spawn_pos.x,
            player.pos.x
        );

        // 3. Perimeter walls must block outward rays cleanly
        let west_wall = world.box_trace(
            Vec3::new(-900.0, 0.0, 64.0),
            Vec3::new(-1200.0, 0.0, 64.0),
            Vec3::ZERO,
            Vec3::ZERO,
        );
        assert!(west_wall.fraction < 1.0, "west perimeter wall must be solid");
        assert!(
            west_wall.plane_normal.x > 0.99,
            "west perimeter inner face normal should point +X, got {:?}",
            west_wall.plane_normal
        );

        // 4. Sniper catwalk floor at Z=128 must be solid & walkable
        let catwalk = world.box_trace(
            Vec3::new(560.0, 128.0, 220.0),
            Vec3::new(560.0, 128.0, 64.0),
            Vec3::ZERO,
            Vec3::ZERO,
        );
        assert!(catwalk.fraction < 1.0, "sniper catwalk deck must be solid");
        assert!(
            (catwalk.end_pos.z - 128.0).abs() < 0.2,
            "sniper catwalk top should be at Z=128, got {}",
            catwalk.end_pos.z
        );
        assert!(catwalk.plane_normal.z > 0.99);

        // 5. All 4 spawn points must be clear of solid brushes
        for sp in &compiled.spawns {
            let tr = world.box_trace(sp.pos, sp.pos, cfg.hull_mins, cfg.stand_hull_maxs);
            assert!(
                !tr.start_solid && !tr.all_solid,
                "spawn {} at {:?} must be unobstructed",
                sp.classname,
                sp.pos
            );
        }

        // 6. South alley powerslide underpass gate (Z=46..144 over Z=2 lane -> 44 QU clearance)
        //    blocks standing hull (56 QU) but lets crouched/sliding hull (40 QU) glide cleanly under
        let standing_under = world.box_trace(
            Vec3::new(-256.0, -576.0, 26.25),
            Vec3::new(0.0, -576.0, 26.25),
            cfg.hull_mins,
            cfg.stand_hull_maxs,
        );
        assert!(
            standing_under.fraction < 1.0 && !standing_under.start_solid,
            "standing hull (top Z=58.25) must hit 46 QU powerslide gate"
        );
        let crouch_under = world.box_trace(
            Vec3::new(-256.0, -576.0, 26.25),
            Vec3::new(0.0, -576.0, 26.25),
            cfg.hull_mins,
            cfg.crouch_hull_maxs,
        );
        assert_eq!(
            crouch_under.fraction, 1.0,
            "crouched/sliding hull (top Z=42.25) must pass cleanly under 46 QU gate"
        );

        // 7. Sniper catwalk ramp climbs smoothly from Z=0 to Z=128 along +X
        let ramp_mid = world.box_trace(
            Vec3::new(192.0, -192.0, 160.0),
            Vec3::new(192.0, -192.0, 0.0),
            Vec3::ZERO,
            Vec3::ZERO,
        );
        assert!(ramp_mid.fraction < 1.0);
        assert!((ramp_mid.end_pos.z - 64.0).abs() < 0.25);
        assert!(ramp_mid.plane_normal.z >= cfg.min_walk_normal);
    }

    #[test]
    fn ignores_caulk_faces_when_selecting_visible_brush_material() {
        let map = r#"{
  "classname" "worldspawn"
  "message" "caulk_test"
  {
    ( 0 64 64 ) ( 64 64 64 ) ( 64 0 64 ) walljump_steel 0 0 0 1 1
    ( 0 0 0 ) ( 64 0 0 ) ( 64 64 0 ) common/caulk 0 0 0 1 1
    ( 64 0 64 ) ( 64 64 64 ) ( 64 64 0 ) common/caulk 0 0 0 1 1
    ( 0 64 64 ) ( 0 0 64 ) ( 0 0 0 ) common/caulk 0 0 0 1 1
    ( 64 64 64 ) ( 0 64 64 ) ( 0 64 0 ) common/caulk 0 0 0 1 1
    ( 0 0 64 ) ( 64 0 64 ) ( 64 0 0 ) common/caulk 0 0 0 1 1
  }
}"#;
        let arena = compile_map_to_arena(map, "fallback").expect("caulked brush compiles");
        assert_eq!(arena.brushes.len(), 1);
        assert_eq!(arena.brushes[0].material_id, "metal/walljump_panel");
    }

    #[test]
    fn maps_all_ten_castle_pbr_textures_cleanly() {
        let cases = [
            ("castle_ashlar", "castle/ashlar_limestone"),
            ("castle_cobble", "castle/cobblestone"),
            ("castle_marble", "castle/marble_tile"),
            ("castle_oak", "castle/oak_timber"),
            ("castle_terracotta", "castle/terracotta_roof"),
            ("castle_banner", "castle/crimson_banner"),
            ("castle_stained_glass", "castle/stained_glass"),
            ("castle_water", "castle/water_basin"),
            ("castle_gold", "castle/gold_relic"),
            ("castle_moss", "castle/moss_stone"),
            ("castle/ashlar_limestone", "castle/ashlar_limestone"),
            ("castle/gold_relic", "castle/gold_relic"),
        ];
        for (raw, expected) in cases {
            let (mat, flags) = map_texture_to_material(raw);
            assert_eq!(mat, expected, "texture '{raw}' should map to '{expected}'");
            assert_eq!(flags, surface_flags::NONE);
        }
    }

    #[test]
    fn compiles_ut_citadel_with_enterable_keep_and_three_easter_eggs() {
        let map_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/maps/ut_citadel.map");
        let raw = std::fs::read_to_string(&map_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", map_path.display()));

        let compiled =
            compile_map_str(&raw, "ut_citadel").expect("ut_citadel.map must compile cleanly");
        assert_eq!(compiled.discarded_brushes, 0, "no degenerate brushes allowed");
        assert_eq!(compiled.arena.name, "ut_citadel");
        assert!(
            (140..=250).contains(&compiled.arena.brushes.len()),
            "expected 140..250 crisp architectural brushes, got {}",
            compiled.arena.brushes.len()
        );
        assert!(
            compiled.lights.len() >= 10,
            "expected >=10 atmospheric castle lights, got {}",
            compiled.lights.len()
        );
        assert!(
            compiled.landmarks.len() >= 7,
            "expected >=7 castle plaques & easter egg landmarks, got {}",
            compiled.landmarks.len()
        );

        // Verify JSON export keeps ArenaDefinition 100% deserializable AND includes lights + landmarks
        let json = compiled.to_json_pretty().expect("serialize ut_citadel JSON");
        let roundtrip: ArenaDefinition =
            serde_json::from_str(&json).expect("sim_core::ArenaDefinition must deserialize JSON");
        assert_eq!(roundtrip.brushes.len(), compiled.arena.brushes.len());
        let json_val: serde_json::Value = serde_json::from_str(&json).expect("valid JSON value");
        assert_eq!(
            json_val["lights"].as_array().map(Vec::len),
            Some(compiled.lights.len())
        );
        assert_eq!(
            json_val["landmarks"].as_array().map(Vec::len),
            Some(compiled.landmarks.len())
        );

        // Verify all 10 Castle PBR semantic materials + gameplay materials/flags are used
        let materials: Vec<&str> = roundtrip
            .brushes
            .iter()
            .map(|b| b.material_id.as_str())
            .collect();
        for required in [
            "castle/ashlar_limestone",
            "castle/cobblestone",
            "castle/marble_tile",
            "castle/oak_timber",
            "castle/terracotta_roof",
            "castle/crimson_banner",
            "castle/stained_glass",
            "castle/water_basin",
            "castle/gold_relic",
            "castle/moss_stone",
            "metal/walljump_panel",
            "wood/crate_military",
            "asphalt/slide_lane",
        ] {
            assert!(
                materials.contains(&required),
                "ut_citadel must include material '{required}'"
            );
        }
        assert!(roundtrip
            .brushes
            .iter()
            .any(|b| (b.surface_flags & surface_flags::LADDER) != 0));
        assert!(roundtrip
            .brushes
            .iter()
            .any(|b| matches!(b.render_shape, BrushRenderShape::Ramp { .. })));

        // Build authoritative 125Hz CollisionWorld BVH
        let cfg = PhysicsConfig::urt_authentic();
        let world = CollisionWorld::new(roundtrip.brushes);

        // 1. Primary spawn (-360, 0, 28) & all team/DM spawns must be unobstructed
        for sp in &compiled.spawns {
            let tr = world.box_trace(sp.pos, sp.pos, cfg.hull_mins, cfg.stand_hull_maxs);
            assert!(
                !tr.start_solid && !tr.all_solid,
                "spawn {} at {:?} must be unobstructed",
                sp.classname,
                sp.pos
            );
        }

        // 2. Player spawns on solid cobblestone ground without start_solid
        let mut player = PlayerState::spawn(roundtrip.spawn_pos, roundtrip.spawn_yaw, &cfg);
        for tick in 1..=30u32 {
            let input = PlayerInput {
                tick,
                forward: 0.0,
                right: 0.0,
                yaw: roundtrip.spawn_yaw,
                pitch: 0.0,
                buttons: 0,
            };
            pmove_step(&mut player, &input, &world, &cfg);
        }
        assert!(player.on_ground, "player must stand solidly on courtyard floor");
        assert!((player.pos.z - 24.0).abs() < 0.5);
        assert_eq!(player.ground_material_id, "castle/cobblestone");

        // 3. Player can walk straight through the Monumental Great Hall Arched Gateway into the marble interior
        let gateway_walk = world.box_trace(
            Vec3::new(340.0, 0.0, 24.25),
            Vec3::new(760.0, 0.0, 24.25),
            cfg.hull_mins,
            cfg.stand_hull_maxs,
        );
        assert!(
            !gateway_walk.start_solid && gateway_walk.fraction == 1.0,
            "standing player must walk freely through Great Hall Gateway (fraction={})",
            gateway_walk.fraction
        );
        // Live 125Hz pmove walk directly from courtyard threshold into Great Hall marble nave
        let mut walker = PlayerState::spawn(Vec3::new(380.0, 0.0, 26.0), 0.0, &cfg);
        for tick in 1..=180u32 {
            let input = PlayerInput {
                tick,
                forward: 1.0,
                right: 0.0,
                yaw: 0.0,
                pitch: 0.0,
                buttons: 0,
            };
            pmove_step(&mut walker, &input, &world, &cfg);
        }
        assert!(
            walker.on_ground && walker.pos.x > 600.0,
            "player must walk live via pmove straight through Great Hall Gateway onto marble interior (pos={:?})",
            walker.pos
        );
        assert_eq!(walker.ground_material_id, "castle/marble_tile");

        // Live 125Hz pmove climb up South Grand Stone Staircase (9 x 16 QU smooth steps -> Z=144 Upper Gallery)
        let mut climber = PlayerState::spawn(Vec3::new(1200.0, -392.0, 26.0), std::f32::consts::PI, &cfg);
        for tick in 1..=220u32 {
            let input = PlayerInput {
                tick,
                forward: 1.0,
                right: 0.0,
                yaw: std::f32::consts::PI,
                pitch: 0.0,
                buttons: 0,
            };
            pmove_step(&mut climber, &input, &world, &cfg);
        }
        assert!(
            climber.on_ground && climber.pos.z > 160.0 && climber.pos.x < 960.0,
            "player must smoothly run up 16 QU Grand Stone Staircase onto Z=144 Upper Gallery (pos={:?})",
            climber.pos
        );

        // 4. Player enters West Watchtower through East archway & climbs interior ramp cleanly
        let watchtower_entry = world.box_trace(
            Vec3::new(-780.0, 0.0, 24.25),
            Vec3::new(-1024.0, 0.0, 24.25),
            cfg.hull_mins,
            cfg.stand_hull_maxs,
        );
        assert!(
            !watchtower_entry.start_solid && watchtower_entry.fraction == 1.0,
            "player must walk cleanly into West Watchtower interior"
        );

        // 5. North Crypt 44 QU Powerslide Stone Arch blocks standing hull, lets crouched/sliding hull glide under
        let crypt_stand = world.box_trace(
            Vec3::new(-40.0, 688.0, -101.75),
            Vec3::new(260.0, 688.0, -101.75),
            cfg.hull_mins,
            cfg.stand_hull_maxs,
        );
        assert!(
            crypt_stand.fraction < 1.0 && !crypt_stand.start_solid,
            "standing hull must hit Crypt 44 QU arch"
        );
        let crypt_slide = world.box_trace(
            Vec3::new(-40.0, 688.0, -101.75),
            Vec3::new(260.0, 688.0, -101.75),
            cfg.hull_mins,
            cfg.crouch_hull_maxs,
        );
        assert_eq!(
            crypt_slide.fraction, 1.0,
            "crouched/powersliding hull must glide cleanly under Crypt 44 QU arch"
        );

        // 6. EASTER EGG #1 — Secret Golden Reliquary (Z=240 walkable marble floor + unobstructed Great Hall arrow-slit!)
        let reliquary_floor = world.box_trace(
            Vec3::new(320.0, -864.0, 280.0),
            Vec3::new(320.0, -864.0, 200.0),
            Vec3::ZERO,
            Vec3::ZERO,
        );
        assert!(
            reliquary_floor.fraction < 1.0 && (reliquary_floor.end_pos.z - 240.0).abs() < 0.25,
            "Easter Egg #1 Reliquary must have walkable marble floor at Z=240, got {:?}",
            reliquary_floor.end_pos
        );
        assert_eq!(reliquary_floor.material_id, "castle/marble_tile");
        let reliquary_stand = world.box_trace(
            Vec3::new(320.0, -864.0, 264.25),
            Vec3::new(320.0, -864.0, 264.25),
            cfg.hull_mins,
            cfg.stand_hull_maxs,
        );
        assert!(!reliquary_stand.start_solid && !reliquary_stand.all_solid);
        let arrow_slit_sightline = world.box_trace(
            Vec3::new(568.0, -496.0, 298.0),
            Vec3::new(680.0, 0.0, 160.0),
            Vec3::ZERO,
            Vec3::ZERO,
        );
        assert_eq!(
            arrow_slit_sightline.fraction, 1.0,
            "Easter Egg #1 arrow-slit must have unobstructed sightline directly into Great Hall"
        );

        // 7. EASTER EGG #2 — Watchtower 'Leap of Faith' Spire (Z=288 walkable deck + clear 292 QU open-sky gap)
        let spire_floor = world.box_trace(
            Vec3::new(-968.0, -540.0, 340.0),
            Vec3::new(-968.0, -540.0, 250.0),
            Vec3::ZERO,
            Vec3::ZERO,
        );
        assert!(
            spire_floor.fraction < 1.0 && (spire_floor.end_pos.z - 288.0).abs() < 0.25,
            "Easter Egg #2 SW Bell Spire must have walkable deck at Z=288, got {:?}",
            spire_floor.end_pos
        );
        let leap_sky_gap = world.box_trace(
            Vec3::new(-968.0, -190.0, 316.0),
            Vec3::new(-968.0, -510.0, 316.0),
            cfg.hull_mins,
            cfg.stand_hull_maxs,
        );
        assert!(
            !leap_sky_gap.start_solid && leap_sky_gap.fraction == 1.0,
            "Easter Egg #2 292 QU circle-jump sky lane must be completely unobstructed"
        );

        // 8. EASTER EGG #3 — Courtyard Fountain Under-Crypt Catacomb (42 QU slide arch + Z=-128 walkable floor + Throne tunnel)
        let catacomb_stand_arch = world.box_trace(
            Vec3::new(-272.0, 360.0, 24.25),
            Vec3::new(-272.0, 432.0, 24.25),
            cfg.hull_mins,
            cfg.stand_hull_maxs,
        );
        assert!(
            catacomb_stand_arch.fraction < 1.0 && !catacomb_stand_arch.start_solid,
            "standing hull must hit Easter Egg #3 42 QU mossy arch"
        );
        let catacomb_crouch_arch = world.box_trace(
            Vec3::new(-272.0, 360.0, 24.25),
            Vec3::new(-272.0, 432.0, 24.25),
            cfg.hull_mins,
            cfg.crouch_hull_maxs,
        );
        assert_eq!(
            catacomb_crouch_arch.fraction, 1.0,
            "crouching/sliding hull must enter Easter Egg #3 42 QU mossy arch cleanly"
        );
        let under_fountain_floor = world.box_trace(
            Vec3::new(0.0, -12.0, -80.0),
            Vec3::new(0.0, -12.0, -150.0),
            Vec3::ZERO,
            Vec3::ZERO,
        );
        assert!(
            under_fountain_floor.fraction < 1.0
                && (under_fountain_floor.end_pos.z - (-128.0)).abs() < 0.25,
            "Easter Egg #3 must have walkable moss-stone floor directly under Fountain at Z=-128"
        );
        let catacomb_run = world.box_trace(
            Vec3::new(-240.0, -12.0, -103.75),
            Vec3::new(1152.0, -12.0, -103.75),
            cfg.hull_mins,
            cfg.stand_hull_maxs,
        );
        assert!(
            !catacomb_run.start_solid && catacomb_run.fraction == 1.0,
            "player must sprint unobstructed under Fountain all the way to Throne exit ladder"
        );
    }
}
