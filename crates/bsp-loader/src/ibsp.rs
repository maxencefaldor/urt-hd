use crate::lightmap::PackedLightmapAtlas;
use crate::material::{
    is_invisible_render_shader, is_tool_shader, map_shader_to_semantic_material,
    q3_flags_to_sim_flags,
};
use serde::{Deserialize, Serialize};
use sim_core::{
    surface_flags, Aabb, BrushRenderShape, CollisionWorld, ConvexBrush, LiquidKind, PhysicsConfig,
    Plane, Vec3,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

/// Little-endian magic bytes `"IBSP"` (`0x50534249`).
pub const IBSP_MAGIC: [u8; 4] = *b"IBSP";
/// Quake III / Urban Terror IBSP binary format version.
pub const IBSP_VERSION: i32 = 46;
/// Number of directory lumps in an IBSP v46 header.
pub const HEADER_LUMPS: usize = 17;
/// Size of the fixed IBSP v46 header in bytes (`4 + 4 + 17 * 8`).
pub const HEADER_SIZE: usize = 8 + HEADER_LUMPS * 8;
/// Size of a single RGB lightmap page (`128 * 128 * 3`).
pub const LIGHTMAP_BYTES: usize = 128 * 128 * 3;
/// Exact scale bridge matching `@urt-hd/renderer/src/coords.ts` (`32 QU = 1.0 meter`).
pub const QU_TO_METERS: f32 = 1.0 / 32.0;
/// Metric UV scale factor (`1.0 UV unit = 1.0 physical meter`).
pub const Q3_UV_TO_METERS: f32 = 1.0;
/// Authentic Quake III / UrT gravity constant used for `trigger_push` ballistic launch calculation.
const Q3_GRAVITY_QU: f32 = 800.0;
/// Default quadratic Bezier patch tessellation level (`5×5` quads per 3×3 control sub-patch).
pub const DEFAULT_PATCH_SUBDIV: usize = 5;

pub const LUMP_ENTITIES: usize = 0;
pub const LUMP_SHADERS: usize = 1;
pub const LUMP_PLANES: usize = 2;
pub const LUMP_NODES: usize = 3;
pub const LUMP_LEAFS: usize = 4;
pub const LUMP_LEAFSURFACES: usize = 5;
pub const LUMP_LEAFBRUSHES: usize = 6;
pub const LUMP_MODELS: usize = 7;
pub const LUMP_BRUSHES: usize = 8;
pub const LUMP_BRUSHSIDES: usize = 9;
pub const LUMP_VERTEXES: usize = 10;
pub const LUMP_MESHVERTS: usize = 11;
pub const LUMP_FOGS: usize = 12;
pub const LUMP_FACES: usize = 13;
pub const LUMP_LIGHTMAPS: usize = 14;
pub const LUMP_LIGHTGRID: usize = 15;
pub const LUMP_VISIBILITY: usize = 16;

pub const FACE_TYPE_POLYGON: i32 = 1;
pub const FACE_TYPE_PATCH: i32 = 2;
pub const FACE_TYPE_MESH: i32 = 3;
pub const FACE_TYPE_FLARE: i32 = 4;

/// Official Quake III / Urban Terror `contentFlags` bitmask constants (`surfaceflags.h`).
pub mod q3_contents {
    pub const CONTENTS_SOLID: u32 = 0x1;
    pub const CONTENTS_LAVA: u32 = 0x8;
    pub const CONTENTS_SLIME: u32 = 0x10;
    pub const CONTENTS_WATER: u32 = 0x20;
    pub const CONTENTS_FOG: u32 = 0x40;
    pub const CONTENTS_AREAPORTAL: u32 = 0x8000;
    pub const CONTENTS_PLAYERCLIP: u32 = 0x10000;
    pub const CONTENTS_MONSTERCLIP: u32 = 0x20000;
    pub const CONTENTS_TELEPORTER: u32 = 0x40000;
    pub const CONTENTS_JUMPPAD: u32 = 0x80000;
    pub const CONTENTS_CLUSTERPORTAL: u32 = 0x100000;
    pub const CONTENTS_DONOTENTER: u32 = 0x200000;
    pub const CONTENTS_BOTCLIP: u32 = 0x400000;
    pub const CONTENTS_MOVER: u32 = 0x800000;
    pub const CONTENTS_ORIGIN: u32 = 0x1000000;
    pub const CONTENTS_BODY: u32 = 0x2000000;
    pub const CONTENTS_CORPSE: u32 = 0x4000000;
    pub const CONTENTS_DETAIL: u32 = 0x8000000;
    pub const CONTENTS_STRUCTURAL: u32 = 0x10000000;
    pub const CONTENTS_TRANSLUCENT: u32 = 0x20000000;
    pub const CONTENTS_TRIGGER: u32 = 0x40000000;
    pub const CONTENTS_NODROP: u32 = 0x80000000;
}

/// Official Quake III / Urban Terror `surfaceFlags` bitmask constants (`surfaceflags.h`).
pub mod q3_surface {
    pub const SURF_NODAMAGE: u32 = 0x1;
    pub const SURF_SLICK: u32 = 0x2;
    pub const SURF_SKY: u32 = 0x4;
    pub const SURF_LADDER: u32 = 0x8;
    pub const SURF_NOIMPACT: u32 = 0x10;
    pub const SURF_NOMARKS: u32 = 0x20;
    pub const SURF_FLESH: u32 = 0x40;
    pub const SURF_NODRAW: u32 = 0x80;
    pub const SURF_HINT: u32 = 0x100;
    pub const SURF_SKIP: u32 = 0x200;
    pub const SURF_NOLIGHTMAP: u32 = 0x400;
    pub const SURF_POINTLIGHT: u32 = 0x800;
    pub const SURF_METALSTEPS: u32 = 0x1000;
    pub const SURF_NOSTEPS: u32 = 0x2000;
    pub const SURF_NONSOLID: u32 = 0x4000;
    pub const SURF_LIGHTFILTER: u32 = 0x8000;
    pub const SURF_ALPHASHADOW: u32 = 0x10000;
    pub const SURF_NODLIGHT: u32 = 0x20000;
    pub const SURF_DUST: u32 = 0x40000;
}

const VERTEX_EPSILON: f64 = 1e-3;
const DET_EPSILON: f64 = 1e-7;
const MIN_BRUSH_EXTENT: f64 = 1e-2;
const MAX_TRIPLE_INTERSECTION_PLANES: usize = 24;

/// Error returned when parsing or loading an IBSP v46 `.bsp` or `.pk3` archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BspError {
    Truncated { expected: usize, actual: usize },
    InvalidMagic([u8; 4]),
    UnsupportedVersion(i32),
    InvalidLumpRange { lump: usize, offset: i32, length: i32 },
    UnalignedLump { lump: usize, length: usize, elem_size: usize },
    InvalidEntitySyntax(String),
    IndexOutOfBounds { context: &'static str, index: i32, len: usize },
    NoModels,
    Pk3Error(String),
    NoBspInPk3,
    MapNotFoundInPk3(String),
    Io(String),
}

impl fmt::Display for BspError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BspError::Truncated { expected, actual } => {
                write!(f, "truncated BSP buffer: expected at least {expected} bytes, got {actual}")
            }
            BspError::InvalidMagic(m) => {
                write!(f, "invalid BSP magic bytes: {:?} (expected b\"IBSP\")", m)
            }
            BspError::UnsupportedVersion(v) => {
                write!(f, "unsupported IBSP version {v} (expected 46)")
            }
            BspError::InvalidLumpRange { lump, offset, length } => {
                write!(f, "lump {lump} range out of bounds: offset={offset}, length={length}")
            }
            BspError::UnalignedLump { lump, length, elem_size } => {
                write!(
                    f,
                    "lump {lump} byte length {length} is not divisible by element size {elem_size}"
                )
            }
            BspError::InvalidEntitySyntax(msg) => write!(f, "entity lump syntax error: {msg}"),
            BspError::IndexOutOfBounds { context, index, len } => {
                write!(f, "{context} index {index} out of bounds (len={len})")
            }
            BspError::NoModels => write!(f, "BSP contains no models (expected at least model *0)"),
            BspError::Pk3Error(msg) => write!(f, "PK3 archive error: {msg}"),
            BspError::NoBspInPk3 => write!(f, "PK3 archive contains no maps/*.bsp files"),
            BspError::MapNotFoundInPk3(name) => {
                write!(f, "map '{name}' not found inside PK3 archive")
            }
            BspError::Io(msg) => write!(f, "I/O error: {msg}"),
        }
    }
}

impl std::error::Error for BspError {}

/// Single directory entry in the IBSP header.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LumpDirEntry {
    pub offset: usize,
    pub length: usize,
}

/// Parsed key-value entity from Lump 0 (`LUMP_ENTITIES`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BspEntity {
    pub properties: Vec<(String, String)>,
}

impl BspEntity {
    /// Case-insensitive key lookup (Quake mappers occasionally vary casing).
    pub fn get(&self, key: &str) -> Option<&str> {
        self.properties
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }

    pub fn classname(&self) -> Option<&str> {
        self.get("classname")
    }
}

/// Raw shader entry from Lump 1 (`dshader_t`, 72 bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BspShader {
    pub name: String,
    pub surface_flags: u32,
    pub content_flags: u32,
}

/// Raw plane entry from Lump 2 (`dplane_t`, 16 bytes).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BspPlane {
    pub normal: [f32; 3],
    pub dist: f32,
}

/// Raw submodel entry from Lump 7 (`dmodel_t`, 40 bytes).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BspModel {
    pub mins: [f32; 3],
    pub maxs: [f32; 3],
    pub first_surface: i32,
    pub num_surfaces: i32,
    pub first_brush: i32,
    pub num_brushes: i32,
}

/// Raw brush entry from Lump 8 (`dbrush_t`, 12 bytes).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BspBrush {
    pub first_side: i32,
    pub num_sides: i32,
    pub shader_num: i32,
}

/// Raw brush side entry from Lump 9 (`dbrushside_t`, 8 bytes).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BspBrushSide {
    pub plane_num: i32,
    pub shader_num: i32,
}

/// Raw draw vertex entry from Lump 10 (`drawVert_t`, 44 bytes).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BspVertex {
    pub xyz: [f32; 3],
    pub st: [f32; 2],
    pub lightmap: [f32; 2],
    pub normal: [f32; 3],
    pub color: [u8; 4],
}

/// Raw draw surface/face entry from Lump 13 (`dsurface_t`, 104 bytes).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BspFace {
    pub shader_num: i32,
    pub fog_num: i32,
    pub surface_type: i32,
    pub first_vert: i32,
    pub num_verts: i32,
    pub first_index: i32,
    pub num_indexes: i32,
    pub lightmap_num: i32,
    pub lightmap_x: i32,
    pub lightmap_y: i32,
    pub lightmap_width: i32,
    pub lightmap_height: i32,
    pub lightmap_origin: [f32; 3],
    pub lightmap_vecs: [[f32; 3]; 3],
    pub patch_width: i32,
    pub patch_height: i32,
}

/// Complete parsed low-level IBSP v46 binary structure.
#[derive(Clone, Debug)]
pub struct IbspFile {
    pub lumps: [LumpDirEntry; HEADER_LUMPS],
    pub entities_raw: String,
    pub entities: Vec<BspEntity>,
    pub shaders: Vec<BspShader>,
    pub planes: Vec<BspPlane>,
    pub models: Vec<BspModel>,
    pub brushes: Vec<BspBrush>,
    pub brush_sides: Vec<BspBrushSide>,
    pub vertices: Vec<BspVertex>,
    pub meshverts: Vec<i32>,
    pub faces: Vec<BspFace>,
    pub lightmaps: Vec<u8>,
    pub lightmap_count: usize,
    pub lightmaps_byte_len: usize,
}

/// Extracted player spawn point in Quake III Z-up coordinates (`yaw` in radians).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BspSpawnPoint {
    pub classname: String,
    pub pos: Vec3,
    pub yaw: f32,
}

/// Extracted `trigger_teleport` volume paired with its resolved destination (`target_position` / `misc_teleporter_dest`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BspTeleporter {
    pub target: String,
    pub model_index: usize,
    pub bounds: Aabb,
    pub dest_pos: Vec3,
    pub dest_yaw: f32,
}

/// Extracted `trigger_hurt` volume in Quake III Z-up coordinates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BspTriggerHurt {
    pub model_index: usize,
    pub bounds: Aabb,
    pub damage: i32,
}

/// Extracted convex non-solid liquid brush (`CONTENTS_WATER`, `CONTENTS_SLIME`, or `CONTENTS_LAVA`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BspLiquidVolume {
    pub kind: LiquidKind,
    pub contents: u32,
    pub shader_name: String,
    pub bounds: Aabb,
    pub planes: Vec<Plane>,
}

/// Extracted `trigger_push` jump-pad volume paired with its Q3 `AimAtTarget` ballistic launch velocity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BspPushTrigger {
    pub target: String,
    pub model_index: usize,
    pub bounds: Aabb,
    pub launch_vel: Vec3,
}

/// Batched static render geometry for a `(semantic_material_id, shader_name)` pair.
///
/// Positions and normals are pre-converted using the exact orientation-preserving
/// right-handed transform from Quake Z-up QU to Three.js Y-up meters (`x/32, z/32, -y/32`),
/// with counter-clockwise (CCW) front-facing indices ready for zero-copy `BufferGeometry` upload.
/// `lightmap_uvs` provides secondary `uv1` coordinates mapped directly into `LoadedBspMap`'s
/// packed lightmap PNG atlas (Three.js `flipY = true` convention, `0.5px` inset clamped).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BspMaterialMesh {
    pub semantic_material_id: String,
    pub shader_name: String,
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub uvs: Vec<f32>,
    #[serde(default)]
    pub lightmap_uvs: Vec<f32>,
    pub indices: Vec<u32>,
}

/// Diagnostic summary emitted alongside `LoadedBspMap`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BspLoadStats {
    pub entity_count: usize,
    pub shader_count: usize,
    pub plane_count: usize,
    pub submodel_count: usize,
    pub world_raw_brushes: usize,
    pub collision_brushes: usize,
    pub discarded_brushes: usize,
    pub faces_total: usize,
    pub polygon_faces: usize,
    pub patch_faces: usize,
    pub mesh_faces: usize,
    pub skipped_utility_faces: usize,
    pub render_mesh_batches: usize,
    pub total_vertices: usize,
    pub total_triangles: usize,
    pub lightmap_count: usize,
    #[serde(default)]
    pub lightmap_used_pages: usize,
    pub spawn_count: usize,
    pub teleporter_count: usize,
    pub hurt_trigger_count: usize,
    #[serde(default)]
    pub liquid_volume_count: usize,
    #[serde(default)]
    pub push_trigger_count: usize,
}

/// High-level loaded BSP map DTO ready for `sim_core::CollisionWorld` and Three.js WebGPU.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoadedBspMap {
    pub map_name: String,
    pub spawn_pos: Vec3,
    pub spawn_yaw: f32,
    pub spawns: Vec<BspSpawnPoint>,
    pub collision_brushes: Vec<ConvexBrush>,
    #[serde(default)]
    pub liquid_volumes: Vec<BspLiquidVolume>,
    #[serde(default)]
    pub push_triggers: Vec<BspPushTrigger>,
    pub render_meshes: Vec<BspMaterialMesh>,
    #[serde(default)]
    pub shader_names: Vec<String>,
    #[serde(default)]
    pub lightmap_atlas_png_b64: String,
    #[serde(default)]
    pub lightmap_atlas_width: u32,
    #[serde(default)]
    pub lightmap_atlas_height: u32,
    pub teleporters: Vec<BspTeleporter>,
    pub hurt_triggers: Vec<BspTriggerHurt>,
    pub worldspawn: BTreeMap<String, String>,
    pub stats: BspLoadStats,
}

/// Options controlling BSP compilation (e.g. Bezier patch tessellation density).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BspLoadOptions {
    /// Number of subdivisions per 3×3 quadratic Bezier sub-patch along both U and V (default `5`).
    pub patch_subdivisions: usize,
}

impl Default for BspLoadOptions {
    fn default() -> Self {
        Self {
            patch_subdivisions: DEFAULT_PATCH_SUBDIV,
        }
    }
}

// ============================================================================
// Little-Endian Binary Readers (bounds-checked, zero panics on corrupt input)
// ============================================================================

#[inline]
fn read_i32_le(buf: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes([
        buf[offset],
        buf[offset + 1],
        buf[offset + 2],
        buf[offset + 3],
    ])
}

#[inline]
fn read_u32_le(buf: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        buf[offset],
        buf[offset + 1],
        buf[offset + 2],
        buf[offset + 3],
    ])
}

#[inline]
fn read_f32_le(buf: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes([
        buf[offset],
        buf[offset + 1],
        buf[offset + 2],
        buf[offset + 3],
    ])
}

fn lump_slice<'a>(
    data: &'a [u8],
    lumps: &[LumpDirEntry; HEADER_LUMPS],
    lump_idx: usize,
) -> &'a [u8] {
    let entry = lumps[lump_idx];
    &data[entry.offset..entry.offset + entry.length]
}

fn checked_elem_count(lump: usize, byte_len: usize, elem_size: usize) -> Result<usize, BspError> {
    if !byte_len.is_multiple_of(elem_size) {
        return Err(BspError::UnalignedLump {
            lump,
            length: byte_len,
            elem_size,
        });
    }
    Ok(byte_len / elem_size)
}

fn parse_c_str_64(raw: &[u8]) -> String {
    let nul_pos = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    String::from_utf8_lossy(&raw[..nul_pos]).trim().to_string()
}

// ============================================================================
// Lump 0 Entity String Parser
// ============================================================================

/// Parses Quake III Lump 0 (`LUMP_ENTITIES`) entity key-value blocks.
pub fn parse_entities(text: &str) -> Result<Vec<BspEntity>, BspError> {
    let trimmed = text.trim_end_matches('\0');
    let bytes = trimmed.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut entities = Vec::new();

    let skip_ws_and_comments = |idx: &mut usize| {
        while *idx < len {
            let b = bytes[*idx];
            if b.is_ascii_whitespace() || b == 0 {
                *idx += 1;
            } else if b == b'/' && *idx + 1 < len && bytes[*idx + 1] == b'/' {
                *idx += 2;
                while *idx < len && bytes[*idx] != b'\n' {
                    *idx += 1;
                }
            } else {
                break;
            }
        }
    };

    let read_quoted = |idx: &mut usize| -> Result<String, BspError> {
        if *idx >= len || bytes[*idx] != b'"' {
            return Err(BspError::InvalidEntitySyntax(format!(
                "expected '\"' at byte offset {}",
                *idx
            )));
        }
        *idx += 1;
        let start = *idx;
        let mut out = String::new();
        let mut chunk_start = start;
        while *idx < len {
            let b = bytes[*idx];
            if b == b'"' {
                out.push_str(&trimmed[chunk_start..*idx]);
                *idx += 1;
                return Ok(out);
            }
            // Support escaped quote `\"` if ever emitted inside an entity string.
            if b == b'\\' && *idx + 1 < len && bytes[*idx + 1] == b'"' {
                out.push_str(&trimmed[chunk_start..*idx]);
                out.push('"');
                *idx += 2;
                chunk_start = *idx;
                continue;
            }
            *idx += 1;
        }
        Err(BspError::InvalidEntitySyntax(
            "unterminated quoted string in entity lump".to_string(),
        ))
    };

    loop {
        skip_ws_and_comments(&mut i);
        if i >= len {
            break;
        }
        if bytes[i] != b'{' {
            return Err(BspError::InvalidEntitySyntax(format!(
                "expected '{{' at byte offset {i}, found '{}'",
                bytes[i] as char
            )));
        }
        i += 1;

        let mut properties = Vec::new();
        loop {
            skip_ws_and_comments(&mut i);
            if i >= len {
                return Err(BspError::InvalidEntitySyntax(
                    "unexpected EOF inside entity block (missing '}')".to_string(),
                ));
            }
            if bytes[i] == b'}' {
                i += 1;
                break;
            }
            let key = read_quoted(&mut i)?;
            skip_ws_and_comments(&mut i);
            let value = read_quoted(&mut i)?;
            properties.push((key, value));
        }
        entities.push(BspEntity { properties });
    }

    Ok(entities)
}

// ============================================================================
// Exact IBSP v46 Binary Parser
// ============================================================================

impl IbspFile {
    /// Parses a raw Quake III / Urban Terror IBSP v46 binary buffer into structured lumps.
    pub fn parse(data: &[u8]) -> Result<Self, BspError> {
        if data.len() < HEADER_SIZE {
            return Err(BspError::Truncated {
                expected: HEADER_SIZE,
                actual: data.len(),
            });
        }

        let magic = [data[0], data[1], data[2], data[3]];
        if magic != IBSP_MAGIC {
            return Err(BspError::InvalidMagic(magic));
        }

        let version = read_i32_le(data, 4);
        if version != IBSP_VERSION {
            return Err(BspError::UnsupportedVersion(version));
        }

        let mut lumps = [LumpDirEntry {
            offset: 0,
            length: 0,
        }; HEADER_LUMPS];

        for (idx, slot) in lumps.iter_mut().enumerate() {
            let base = 8 + idx * 8;
            let raw_offset = read_i32_le(data, base);
            let raw_length = read_i32_le(data, base + 4);
            if raw_offset < 0 || raw_length < 0 {
                return Err(BspError::InvalidLumpRange {
                    lump: idx,
                    offset: raw_offset,
                    length: raw_length,
                });
            }
            let offset = raw_offset as usize;
            let length = raw_length as usize;
            let end = offset
                .checked_add(length)
                .ok_or(BspError::InvalidLumpRange {
                    lump: idx,
                    offset: raw_offset,
                    length: raw_length,
                })?;
            if end > data.len() {
                return Err(BspError::InvalidLumpRange {
                    lump: idx,
                    offset: raw_offset,
                    length: raw_length,
                });
            }
            *slot = LumpDirEntry { offset, length };
        }

        // Lump 0: Entities
        let ent_bytes = lump_slice(data, &lumps, LUMP_ENTITIES);
        let entities_raw = String::from_utf8_lossy(ent_bytes)
            .trim_end_matches('\0')
            .to_string();
        let entities = parse_entities(&entities_raw)?;

        // Lump 1: Shaders / Textures (72 bytes each)
        let shader_bytes = lump_slice(data, &lumps, LUMP_SHADERS);
        let shader_count = checked_elem_count(LUMP_SHADERS, shader_bytes.len(), 72)?;
        let mut shaders = Vec::with_capacity(shader_count);
        for i in 0..shader_count {
            let o = i * 72;
            shaders.push(BspShader {
                name: parse_c_str_64(&shader_bytes[o..o + 64]),
                surface_flags: read_u32_le(shader_bytes, o + 64),
                content_flags: read_u32_le(shader_bytes, o + 68),
            });
        }

        // Lump 2: Planes (16 bytes each)
        let plane_bytes = lump_slice(data, &lumps, LUMP_PLANES);
        let plane_count = checked_elem_count(LUMP_PLANES, plane_bytes.len(), 16)?;
        let mut planes = Vec::with_capacity(plane_count);
        for i in 0..plane_count {
            let o = i * 16;
            planes.push(BspPlane {
                normal: [
                    read_f32_le(plane_bytes, o),
                    read_f32_le(plane_bytes, o + 4),
                    read_f32_le(plane_bytes, o + 8),
                ],
                dist: read_f32_le(plane_bytes, o + 12),
            });
        }

        // Lump 7: Models (40 bytes each)
        let model_bytes = lump_slice(data, &lumps, LUMP_MODELS);
        let model_count = checked_elem_count(LUMP_MODELS, model_bytes.len(), 40)?;
        if model_count == 0 {
            return Err(BspError::NoModels);
        }
        let mut models = Vec::with_capacity(model_count);
        for i in 0..model_count {
            let o = i * 40;
            models.push(BspModel {
                mins: [
                    read_f32_le(model_bytes, o),
                    read_f32_le(model_bytes, o + 4),
                    read_f32_le(model_bytes, o + 8),
                ],
                maxs: [
                    read_f32_le(model_bytes, o + 12),
                    read_f32_le(model_bytes, o + 16),
                    read_f32_le(model_bytes, o + 20),
                ],
                first_surface: read_i32_le(model_bytes, o + 24),
                num_surfaces: read_i32_le(model_bytes, o + 28),
                first_brush: read_i32_le(model_bytes, o + 32),
                num_brushes: read_i32_le(model_bytes, o + 36),
            });
        }

        // Lump 8: Brushes (12 bytes each)
        let brush_bytes = lump_slice(data, &lumps, LUMP_BRUSHES);
        let brush_count = checked_elem_count(LUMP_BRUSHES, brush_bytes.len(), 12)?;
        let mut brushes = Vec::with_capacity(brush_count);
        for i in 0..brush_count {
            let o = i * 12;
            brushes.push(BspBrush {
                first_side: read_i32_le(brush_bytes, o),
                num_sides: read_i32_le(brush_bytes, o + 4),
                shader_num: read_i32_le(brush_bytes, o + 8),
            });
        }

        // Lump 9: BrushSides (8 bytes each)
        let side_bytes = lump_slice(data, &lumps, LUMP_BRUSHSIDES);
        let side_count = checked_elem_count(LUMP_BRUSHSIDES, side_bytes.len(), 8)?;
        let mut brush_sides = Vec::with_capacity(side_count);
        for i in 0..side_count {
            let o = i * 8;
            brush_sides.push(BspBrushSide {
                plane_num: read_i32_le(side_bytes, o),
                shader_num: read_i32_le(side_bytes, o + 4),
            });
        }

        // Lump 10: Vertexes (44 bytes each)
        let vert_bytes = lump_slice(data, &lumps, LUMP_VERTEXES);
        let vert_count = checked_elem_count(LUMP_VERTEXES, vert_bytes.len(), 44)?;
        let mut vertices = Vec::with_capacity(vert_count);
        for i in 0..vert_count {
            let o = i * 44;
            vertices.push(BspVertex {
                xyz: [
                    read_f32_le(vert_bytes, o),
                    read_f32_le(vert_bytes, o + 4),
                    read_f32_le(vert_bytes, o + 8),
                ],
                st: [read_f32_le(vert_bytes, o + 12), read_f32_le(vert_bytes, o + 16)],
                lightmap: [read_f32_le(vert_bytes, o + 20), read_f32_le(vert_bytes, o + 24)],
                normal: [
                    read_f32_le(vert_bytes, o + 28),
                    read_f32_le(vert_bytes, o + 32),
                    read_f32_le(vert_bytes, o + 36),
                ],
                color: [
                    vert_bytes[o + 40],
                    vert_bytes[o + 41],
                    vert_bytes[o + 42],
                    vert_bytes[o + 43],
                ],
            });
        }

        // Lump 11: MeshVerts (4 bytes each)
        let mv_bytes = lump_slice(data, &lumps, LUMP_MESHVERTS);
        let mv_count = checked_elem_count(LUMP_MESHVERTS, mv_bytes.len(), 4)?;
        let mut meshverts = Vec::with_capacity(mv_count);
        for i in 0..mv_count {
            meshverts.push(read_i32_le(mv_bytes, i * 4));
        }

        // Lump 13: Faces (104 bytes each)
        let face_bytes = lump_slice(data, &lumps, LUMP_FACES);
        let face_count = checked_elem_count(LUMP_FACES, face_bytes.len(), 104)?;
        let mut faces = Vec::with_capacity(face_count);
        for i in 0..face_count {
            let o = i * 104;
            faces.push(BspFace {
                shader_num: read_i32_le(face_bytes, o),
                fog_num: read_i32_le(face_bytes, o + 4),
                surface_type: read_i32_le(face_bytes, o + 8),
                first_vert: read_i32_le(face_bytes, o + 12),
                num_verts: read_i32_le(face_bytes, o + 16),
                first_index: read_i32_le(face_bytes, o + 20),
                num_indexes: read_i32_le(face_bytes, o + 24),
                lightmap_num: read_i32_le(face_bytes, o + 28),
                lightmap_x: read_i32_le(face_bytes, o + 32),
                lightmap_y: read_i32_le(face_bytes, o + 36),
                lightmap_width: read_i32_le(face_bytes, o + 40),
                lightmap_height: read_i32_le(face_bytes, o + 44),
                lightmap_origin: [
                    read_f32_le(face_bytes, o + 48),
                    read_f32_le(face_bytes, o + 52),
                    read_f32_le(face_bytes, o + 56),
                ],
                lightmap_vecs: [
                    [
                        read_f32_le(face_bytes, o + 60),
                        read_f32_le(face_bytes, o + 64),
                        read_f32_le(face_bytes, o + 68),
                    ],
                    [
                        read_f32_le(face_bytes, o + 72),
                        read_f32_le(face_bytes, o + 76),
                        read_f32_le(face_bytes, o + 80),
                    ],
                    [
                        read_f32_le(face_bytes, o + 84),
                        read_f32_le(face_bytes, o + 88),
                        read_f32_le(face_bytes, o + 92),
                    ],
                ],
                patch_width: read_i32_le(face_bytes, o + 96),
                patch_height: read_i32_le(face_bytes, o + 100),
            });
        }

        // Lump 14: Lightmaps (128x128x3 RGB pages)
        let lm_slice = lump_slice(data, &lumps, LUMP_LIGHTMAPS);
        let lm_len = lm_slice.len();
        let lightmap_count = checked_elem_count(LUMP_LIGHTMAPS, lm_len, LIGHTMAP_BYTES)?;
        let lightmaps = lm_slice.to_vec();

        Ok(Self {
            lumps,
            entities_raw,
            entities,
            shaders,
            planes,
            models,
            brushes,
            brush_sides,
            vertices,
            meshverts,
            faces,
            lightmaps,
            lightmap_count,
            lightmaps_byte_len: lm_len,
        })
    }

    /// Compiles this parsed IBSP v46 file into a high-level `LoadedBspMap` ready for
    /// `sim_core::CollisionWorld` and Three.js WebGPU rendering.
    pub fn compile(
        &self,
        fallback_name: &str,
        options: BspLoadOptions,
    ) -> Result<LoadedBspMap, BspError> {
        let mut stats = BspLoadStats {
            entity_count: self.entities.len(),
            shader_count: self.shaders.len(),
            plane_count: self.planes.len(),
            submodel_count: self.models.len(),
            lightmap_count: self.lightmap_count,
            ..BspLoadStats::default()
        };

        // 1. Extract worldspawn metadata, spawn points, teleporter/push destinations, and triggers.
        let mut worldspawn = BTreeMap::new();
        let mut spawns = Vec::new();
        let mut destinations: HashMap<String, (Vec3, f32)> = HashMap::new();
        let mut push_targets: HashMap<String, Vec3> = HashMap::new();

        for ent in &self.entities {
            let Some(classname) = ent.classname() else {
                continue;
            };
            if classname.eq_ignore_ascii_case("worldspawn") {
                for (k, v) in &ent.properties {
                    worldspawn.insert(k.clone(), v.clone());
                }
            }

            if is_spawn_classname(classname) {
                if let Some(pos) = ent.get("origin").and_then(parse_vec3_str) {
                    let yaw = parse_entity_yaw_rad(ent);
                    spawns.push(BspSpawnPoint {
                        classname: classname.to_string(),
                        pos,
                        yaw,
                    });
                }
            }

            if is_teleport_dest_classname(classname) {
                if let (Some(targetname), Some(pos)) = (
                    ent.get("targetname"),
                    ent.get("origin").and_then(parse_vec3_str),
                ) {
                    let key = targetname.trim().to_ascii_lowercase();
                    if !key.is_empty() {
                        destinations.entry(key.clone()).or_insert((pos, parse_entity_yaw_rad(ent)));
                        push_targets.entry(key).or_insert(pos);
                    }
                }
            } else if classname.eq_ignore_ascii_case("target_push") {
                if let (Some(targetname), Some(pos)) = (
                    ent.get("targetname"),
                    ent.get("origin").and_then(parse_vec3_str),
                ) {
                    let key = targetname.trim().to_ascii_lowercase();
                    if !key.is_empty() {
                        push_targets.entry(key).or_insert(pos);
                    }
                }
            }
        }

        // Resolve trigger_teleport, trigger_push, and trigger_hurt volumes from inline submodels (`*1..*N`).
        let mut teleporters = Vec::new();
        let mut push_triggers = Vec::new();
        let mut hurt_triggers = Vec::new();

        for ent in &self.entities {
            let Some(classname) = ent.classname() else {
                continue;
            };
            if classname.eq_ignore_ascii_case("trigger_teleport") {
                let Some(model_idx) = ent.get("model").and_then(parse_inline_model_index) else {
                    continue;
                };
                if model_idx >= self.models.len() {
                    continue;
                }
                let Some(target_raw) = ent.get("target") else {
                    continue;
                };
                let target_key = target_raw.trim().to_ascii_lowercase();
                if let Some(&(dest_pos, dest_yaw)) = destinations.get(&target_key) {
                    let offset = ent
                        .get("origin")
                        .and_then(parse_vec3_str)
                        .unwrap_or(Vec3::ZERO);
                    let bounds = self.submodel_bounds(model_idx, offset);
                    teleporters.push(BspTeleporter {
                        target: target_raw.trim().to_string(),
                        model_index: model_idx,
                        bounds,
                        dest_pos,
                        dest_yaw,
                    });
                }
            } else if classname.eq_ignore_ascii_case("trigger_push") {
                let Some(model_idx) = ent.get("model").and_then(parse_inline_model_index) else {
                    continue;
                };
                if model_idx >= self.models.len() {
                    continue;
                }
                let Some(target_raw) = ent.get("target") else {
                    continue;
                };
                let target_key = target_raw.trim().to_ascii_lowercase();
                if let Some(&dest_pos) = push_targets.get(&target_key) {
                    let offset = ent
                        .get("origin")
                        .and_then(parse_vec3_str)
                        .unwrap_or(Vec3::ZERO);
                    let bounds = self.submodel_bounds(model_idx, offset);
                    let launch_vel = compute_q3_push_velocity(bounds, dest_pos, Q3_GRAVITY_QU);
                    push_triggers.push(BspPushTrigger {
                        target: target_raw.trim().to_string(),
                        model_index: model_idx,
                        bounds,
                        launch_vel,
                    });
                }
            } else if classname.eq_ignore_ascii_case("trigger_hurt") {
                let Some(model_idx) = ent.get("model").and_then(parse_inline_model_index) else {
                    continue;
                };
                if model_idx >= self.models.len() {
                    continue;
                }
                let offset = ent
                    .get("origin")
                    .and_then(parse_vec3_str)
                    .unwrap_or(Vec3::ZERO);
                let bounds = self.submodel_bounds(model_idx, offset);
                let damage = ent
                    .get("dmg")
                    .and_then(|s| s.trim().parse::<i32>().ok())
                    .unwrap_or(5);
                hurt_triggers.push(BspTriggerHurt {
                    model_index: model_idx,
                    bounds,
                    damage,
                });
            }
        }

        // 2. Build exact sim_core::ConvexBrush collision geometry & liquid volumes for Model *0 (worldspawn).
        let model0 = self.models[0];
        let (brush_start, brush_end) = checked_range(
            "model0.brushes",
            model0.first_brush,
            model0.num_brushes,
            self.brushes.len(),
        )?;
        stats.world_raw_brushes = brush_end - brush_start;

        let mut collision_brushes = Vec::with_capacity(stats.world_raw_brushes);
        let mut liquid_volumes = Vec::new();
        let mut next_brush_id = 1u32;

        for brush_idx in brush_start..brush_end {
            let b = self.brushes[brush_idx];
            let mut kept = false;
            if let Some(cb) = self.compile_collision_brush(b, next_brush_id)? {
                collision_brushes.push(cb);
                next_brush_id += 1;
                kept = true;
            }
            if let Some(lv) = self.compile_liquid_volume(b)? {
                liquid_volumes.push(lv);
                kept = true;
            }
            if !kept {
                stats.discarded_brushes += 1;
            }
        }
        stats.collision_brushes = collision_brushes.len();
        stats.liquid_volume_count = liquid_volumes.len();
        stats.push_trigger_count = push_triggers.len();

        // 3. Collect used Lump 14 lightmap pages from visible Model *0 faces and pack a single
        //    overbright-scaled PNG atlas (with a dedicated white [255,255,255] tile for lm_num < 0).
        let (surf_start, surf_end) = checked_range(
            "model0.surfaces",
            model0.first_surface,
            model0.num_surfaces,
            self.faces.len(),
        )?;
        stats.faces_total = surf_end - surf_start;

        let mut referenced_lm_nums = Vec::with_capacity(stats.faces_total);
        for face_idx in surf_start..surf_end {
            let face = self.faces[face_idx];
            let shader = self.get_shader(face.shader_num)?;
            if is_invisible_render_shader(&shader.name, shader.surface_flags) {
                continue;
            }
            if matches!(
                face.surface_type,
                FACE_TYPE_POLYGON | FACE_TYPE_MESH | FACE_TYPE_PATCH
            ) {
                referenced_lm_nums.push(face.lightmap_num);
            }
        }
        let lightmap_atlas = PackedLightmapAtlas::build(&self.lightmaps, referenced_lm_nums);
        stats.lightmap_used_pages = lightmap_atlas.used_page_count;

        // 4. Extract renderable static triangle meshes grouped by `(semantic_material_id, shader_name)`.
        let mut mesh_builders: BTreeMap<(String, String), MeshBuilder> = BTreeMap::new();
        let patch_subdiv = options.patch_subdivisions.max(1);

        for face_idx in surf_start..surf_end {
            let face = self.faces[face_idx];
            let shader = self.get_shader(face.shader_num)?;

            if is_invisible_render_shader(&shader.name, shader.surface_flags) {
                stats.skipped_utility_faces += 1;
                continue;
            }

            let (semantic_id, _) =
                map_shader_to_semantic_material(&shader.name, shader.surface_flags);
            let key = (semantic_id, shader.name.clone());

            match face.surface_type {
                FACE_TYPE_POLYGON => {
                    let builder = mesh_builders.entry(key).or_default();
                    self.emit_indexed_face(face, &lightmap_atlas, builder)?;
                    stats.polygon_faces += 1;
                }
                FACE_TYPE_MESH => {
                    let builder = mesh_builders.entry(key).or_default();
                    self.emit_indexed_face(face, &lightmap_atlas, builder)?;
                    stats.mesh_faces += 1;
                }
                FACE_TYPE_PATCH => {
                    let builder = mesh_builders.entry(key).or_default();
                    self.emit_bezier_patch(face, patch_subdiv, &lightmap_atlas, builder)?;
                    stats.patch_faces += 1;
                }
                FACE_TYPE_FLARE => {
                    stats.skipped_utility_faces += 1;
                }
                _ => {
                    stats.skipped_utility_faces += 1;
                }
            }
        }

        let mut render_meshes = Vec::with_capacity(mesh_builders.len());
        let mut shader_name_set = BTreeSet::new();
        for ((semantic_material_id, shader_name), builder) in mesh_builders {
            if builder.indices.is_empty() {
                continue;
            }
            stats.total_vertices += builder.positions.len() / 3;
            stats.total_triangles += builder.indices.len() / 3;
            shader_name_set.insert(shader_name.clone());
            render_meshes.push(BspMaterialMesh {
                semantic_material_id,
                shader_name,
                positions: builder.positions,
                normals: builder.normals,
                uvs: builder.uvs,
                lightmap_uvs: builder.lightmap_uvs,
                indices: builder.indices,
            });
        }
        let shader_names: Vec<String> = shader_name_set.into_iter().collect();
        stats.render_mesh_batches = render_meshes.len();
        stats.spawn_count = spawns.len();
        stats.teleporter_count = teleporters.len();
        stats.hurt_trigger_count = hurt_triggers.len();

        // Pick primary spawn: prioritize `info_player_start` -> `info_player_deathmatch` -> any spawn,
        // preferring a spawn verified non-solid with walkable floor beneath it in CollisionWorld.
        let (spawn_pos, spawn_yaw) = select_primary_spawn(&spawns, &collision_brushes);

        let map_name = fallback_name.to_string();

        Ok(LoadedBspMap {
            map_name,
            spawn_pos,
            spawn_yaw,
            spawns,
            collision_brushes,
            liquid_volumes,
            push_triggers,
            render_meshes,
            shader_names,
            lightmap_atlas_png_b64: lightmap_atlas.png_b64,
            lightmap_atlas_width: lightmap_atlas.width,
            lightmap_atlas_height: lightmap_atlas.height,
            teleporters,
            hurt_triggers,
            worldspawn,
            stats,
        })
    }

    fn get_shader(&self, idx: i32) -> Result<&BspShader, BspError> {
        if idx < 0 || (idx as usize) >= self.shaders.len() {
            return Err(BspError::IndexOutOfBounds {
                context: "shader",
                index: idx,
                len: self.shaders.len(),
            });
        }
        Ok(&self.shaders[idx as usize])
    }

    fn get_plane(&self, idx: i32) -> Result<BspPlane, BspError> {
        if idx < 0 || (idx as usize) >= self.planes.len() {
            return Err(BspError::IndexOutOfBounds {
                context: "plane",
                index: idx,
                len: self.planes.len(),
            });
        }
        Ok(self.planes[idx as usize])
    }

    fn submodel_bounds(&self, model_idx: usize, offset: Vec3) -> Aabb {
        let m = self.models[model_idx];
        let min = Vec3::new(
            m.mins[0] + offset.x,
            m.mins[1] + offset.y,
            m.mins[2] + offset.z,
        );
        let max = Vec3::new(
            m.maxs[0] + offset.x,
            m.maxs[1] + offset.y,
            m.maxs[2] + offset.z,
        );
        Aabb::new(min.min(max), min.max(max))
    }

    fn compile_collision_brush(
        &self,
        brush: BspBrush,
        brush_id: u32,
    ) -> Result<Option<ConvexBrush>, BspError> {
        if brush.num_sides < 4 {
            return Ok(None);
        }

        let brush_shader = self.get_shader(brush.shader_num)?;
        let (side_start, side_end) = checked_range(
            "brush.sides",
            brush.first_side,
            brush.num_sides,
            self.brush_sides.len(),
        )?;

        let mut combined_flags =
            q3_flags_to_sim_flags(&brush_shader.name, brush_shader.surface_flags);
        let mut has_ladder_side = (brush_shader.surface_flags & q3_surface::SURF_LADDER) != 0;

        let mut planes: Vec<DPlane> = Vec::with_capacity(side_end - side_start);
        let mut material_counts: HashMap<String, usize> = HashMap::new();
        let mut flagged_material: Option<String> = None;

        for side_idx in side_start..side_end {
            let side = self.brush_sides[side_idx];
            let raw_plane = self.get_plane(side.plane_num)?;
            let side_shader = self.get_shader(side.shader_num)?;

            if (side_shader.surface_flags & q3_surface::SURF_LADDER) != 0 {
                has_ladder_side = true;
            }

            let (side_mat, side_flags) =
                map_shader_to_semantic_material(&side_shader.name, side_shader.surface_flags);
            combined_flags |= side_flags;
            if (side_flags & (surface_flags::LADDER | surface_flags::SLICK)) != 0 {
                flagged_material = Some(side_mat.clone());
            }

            if !is_tool_shader(&side_shader.name, side_shader.surface_flags) {
                *material_counts.entry(side_mat).or_insert(0) += 1;
            }

            if let Some(dplane) = DPlane::from_bsp_plane(raw_plane) {
                if !planes.iter().any(|p| {
                    p.normal.dot(dplane.normal) > 0.9999 && (p.dist - dplane.dist).abs() < 1e-3
                }) {
                    planes.push(dplane);
                }
            }
        }

        // Include every brush with CONTENTS_SOLID, CONTENTS_PLAYERCLIP, or explicit SURF_LADDER.
        let is_solid_or_clip = (brush_shader.content_flags
            & (q3_contents::CONTENTS_SOLID | q3_contents::CONTENTS_PLAYERCLIP))
            != 0
            || has_ladder_side;
        if !is_solid_or_clip || planes.len() < 4 {
            return Ok(None);
        }

        // Compute exact tight AABB from triple-plane intersections (matching CM_LoadBrushes).
        let (min_d, max_d) = match compute_brush_bounds(&planes) {
            Some(bounds) => bounds,
            None => return Ok(None),
        };

        if (max_d.x - min_d.x) < MIN_BRUSH_EXTENT
            || (max_d.y - min_d.y) < MIN_BRUSH_EXTENT
            || (max_d.z - min_d.z) < MIN_BRUSH_EXTENT
        {
            return Ok(None);
        }

        let min = min_d.to_vec3();
        let max = max_d.to_vec3();
        let render_shape = infer_render_shape(&planes, min, max);
        add_axial_bevel_planes(&mut planes, min_d, max_d);

        let material_id = if (combined_flags & surface_flags::LADDER) != 0 {
            "ladder/steel_rung".to_string()
        } else if (combined_flags & surface_flags::SLICK) != 0 {
            "ice/slick_pad".to_string()
        } else if let Some(mat) = flagged_material {
            mat
        } else {
            material_counts
                .into_iter()
                .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
                .map(|(mat, _)| mat)
                .unwrap_or_else(|| {
                    map_shader_to_semantic_material(&brush_shader.name, brush_shader.surface_flags)
                        .0
                })
        };

        let sim_planes: Vec<Plane> = planes.into_iter().map(DPlane::to_sim_plane).collect();

        Ok(Some(ConvexBrush {
            id: brush_id,
            bounds: Aabb::new(min, max),
            planes: sim_planes,
            material_id,
            surface_flags: combined_flags,
            render_shape,
            label: None,
        }))
    }

    fn compile_liquid_volume(&self, brush: BspBrush) -> Result<Option<BspLiquidVolume>, BspError> {
        if brush.num_sides < 4 {
            return Ok(None);
        }

        let brush_shader = self.get_shader(brush.shader_num)?;
        let contents = brush_shader.content_flags;
        let kind = if (contents & q3_contents::CONTENTS_LAVA) != 0 {
            LiquidKind::Lava
        } else if (contents & q3_contents::CONTENTS_SLIME) != 0 {
            LiquidKind::Slime
        } else if (contents & q3_contents::CONTENTS_WATER) != 0 {
            LiquidKind::Water
        } else {
            return Ok(None);
        };

        let (side_start, side_end) = checked_range(
            "liquid_brush.sides",
            brush.first_side,
            brush.num_sides,
            self.brush_sides.len(),
        )?;

        let mut planes: Vec<DPlane> = Vec::with_capacity(side_end - side_start);
        for side_idx in side_start..side_end {
            let side = self.brush_sides[side_idx];
            let raw_plane = self.get_plane(side.plane_num)?;
            if let Some(dplane) = DPlane::from_bsp_plane(raw_plane) {
                if !planes.iter().any(|p| {
                    p.normal.dot(dplane.normal) > 0.9999 && (p.dist - dplane.dist).abs() < 1e-3
                }) {
                    planes.push(dplane);
                }
            }
        }

        if planes.len() < 4 {
            return Ok(None);
        }

        let Some((min_d, max_d)) = compute_brush_bounds(&planes) else {
            return Ok(None);
        };
        if (max_d.x - min_d.x) < MIN_BRUSH_EXTENT
            || (max_d.y - min_d.y) < MIN_BRUSH_EXTENT
            || (max_d.z - min_d.z) < MIN_BRUSH_EXTENT
        {
            return Ok(None);
        }

        let min = min_d.to_vec3();
        let max = max_d.to_vec3();
        add_axial_bevel_planes(&mut planes, min_d, max_d);
        let sim_planes: Vec<Plane> = planes.into_iter().map(DPlane::to_sim_plane).collect();

        Ok(Some(BspLiquidVolume {
            kind,
            contents,
            shader_name: brush_shader.name.clone(),
            bounds: Aabb::new(min, max),
            planes: sim_planes,
        }))
    }

    fn emit_indexed_face(
        &self,
        face: BspFace,
        lightmap_atlas: &PackedLightmapAtlas,
        out: &mut MeshBuilder,
    ) -> Result<(), BspError> {
        if face.num_verts <= 0 || face.num_indexes < 3 {
            return Ok(());
        }
        let (v_start, v_end) = checked_range(
            "face.verts",
            face.first_vert,
            face.num_verts,
            self.vertices.len(),
        )?;
        let (i_start, i_end) = checked_range(
            "face.indexes",
            face.first_index,
            face.num_indexes,
            self.meshverts.len(),
        )?;

        let verts = &self.vertices[v_start..v_end];
        let slice = &self.meshverts[i_start..i_end];
        let num_verts = verts.len();
        let base_vertex = out.vertex_count() as u32;

        // Compute fallback planar normal from face lightmapVecs[2] if vertex normal is zero.
        let face_normal_fallback = sanitize_normal(face.lightmap_vecs[2], [0.0, 0.0, 1.0]);

        if face.surface_type == FACE_TYPE_POLYGON {
            // World brush planar polygon: compute true 1:1 world-space physical metric UVs
            // (`1.0 UV = 1.0 meter`) using a consistent orthonormal tangent/bitangent basis
            // derived from the face normal so bricks/stones/planks run horizontally & right-side up.
            let q3_face_n = resolve_polygon_face_normal(face, verts, slice, face_normal_fallback);
            let three_face_n = q3_normal_to_three(q3_face_n);
            let (tangent, bitangent) = metric_uv_basis_from_three_normal(three_face_n);

            for v in verts {
                let p_three = q3_pos_to_three_meters(v.xyz);
                let n_three = q3_normal_to_three(sanitize_normal(v.normal, q3_face_n));
                let u = dot3(p_three, tangent);
                let v_coord = dot3(p_three, bitangent);
                let lm_uv = lightmap_atlas.map_uv(face.lightmap_num, v.lightmap);
                out.push_metric_vertex(p_three, n_three, [u, v_coord], lm_uv);
            }
        } else {
            // Mapobject / triangle-soup mesh (`FACE_TYPE_MESH`): rescale `v.st` using the
            // edge-length-weighted average physical `meters / dST` ratio so props, trees, and
            // rock arches stay at true physical 1:1 meter scale (falling back to planar metric
            // projection if ST coordinates are degenerate).
            let metric_st_scale = compute_mesh_metric_st_scale(verts, slice);

            for v in verts {
                let p_three = q3_pos_to_three_meters(v.xyz);
                let n_three = q3_normal_to_three(sanitize_normal(v.normal, face_normal_fallback));
                let uv = if let Some(scale) = metric_st_scale {
                    [sanitize_f32(v.st[0]) * scale, -sanitize_f32(v.st[1]) * scale]
                } else {
                    let (tangent, bitangent) = metric_uv_basis_from_three_normal(n_three);
                    [dot3(p_three, tangent), dot3(p_three, bitangent)]
                };
                let lm_uv = lightmap_atlas.map_uv(face.lightmap_num, v.lightmap);
                out.push_metric_vertex(p_three, n_three, uv, lm_uv);
            }
        }

        // Convert Quake III CW meshverts triangles `(i0, i1, i2)` to Three.js CCW `(i0, i2, i1)`.
        for &[a, b, c] in slice.as_chunks::<3>().0 {
            if a < 0
                || b < 0
                || c < 0
                || (a as usize) >= num_verts
                || (b as usize) >= num_verts
                || (c as usize) >= num_verts
            {
                return Err(BspError::IndexOutOfBounds {
                    context: "meshvert",
                    index: a.max(b).max(c),
                    len: num_verts,
                });
            }
            if a == b || b == c || a == c {
                continue;
            }
            out.push_triangle(
                base_vertex + a as u32,
                base_vertex + c as u32,
                base_vertex + b as u32,
            );
        }

        Ok(())
    }

    fn emit_bezier_patch(
        &self,
        face: BspFace,
        subdiv: usize,
        lightmap_atlas: &PackedLightmapAtlas,
        out: &mut MeshBuilder,
    ) -> Result<(), BspError> {
        if face.patch_width < 3 || face.patch_height < 3 {
            return Ok(());
        }
        let w = face.patch_width as usize;
        let h = face.patch_height as usize;
        if w.is_multiple_of(2) || h.is_multiple_of(2) {
            return Ok(());
        }
        let expected_verts = w.saturating_mul(h);
        if (face.num_verts as usize) < expected_verts {
            return Err(BspError::IndexOutOfBounds {
                context: "patch.verts",
                index: expected_verts as i32,
                len: face.num_verts.max(0) as usize,
            });
        }
        let (v_start, _) = checked_range(
            "patch.first_vert",
            face.first_vert,
            expected_verts as i32,
            self.vertices.len(),
        )?;
        let ctrl = &self.vertices[v_start..v_start + expected_verts];

        let patches_x = (w - 1) / 2;
        let patches_y = (h - 1) / 2;
        let grid_cols = patches_x * subdiv + 1;
        let grid_rows = patches_y * subdiv + 1;
        let grid_len = grid_rows * grid_cols;

        let base_vertex = out.vertex_count() as u32;

        // 1. Evaluate welded grid across all adjacent 3×3 quadratic Bezier sub-patches
        //    in Three.js Y-up meters (zero seam cracks or duplicate border vertices).
        let mut grid_pos = Vec::with_capacity(grid_len);
        let mut grid_norm = Vec::with_capacity(grid_len);
        let mut grid_lm = Vec::with_capacity(grid_len);

        for gy in 0..grid_rows {
            let py = if gy == grid_rows - 1 {
                patches_y - 1
            } else {
                gy / subdiv
            };
            let local_y = gy - py * subdiv;
            let v = (local_y as f32) / (subdiv as f32);

            for gx in 0..grid_cols {
                let px = if gx == grid_cols - 1 {
                    patches_x - 1
                } else {
                    gx / subdiv
                };
                let local_x = gx - px * subdiv;
                let u = (local_x as f32) / (subdiv as f32);

                let (pos_q3, normal_q3, _st, lm) = eval_biquadratic_patch(ctrl, w, px, py, u, v);
                grid_pos.push(q3_pos_to_three_meters(pos_q3));
                grid_norm.push(q3_normal_to_three(normal_q3));
                grid_lm.push(lightmap_atlas.map_uv(face.lightmap_num, lm));
            }
        }

        // 2. Compute true physical arc-length metric UVs `(cum_dist_u_meters, cum_dist_v_meters)`
        //    along the tessellated grid so arches, pillars, domes & vaults wrap seamlessly at 1:1
        //    meter scale with bricks/stone courses oriented horizontally and right-side up.
        let mut cum_u = vec![0.0_f32; grid_len];
        let mut cum_v = vec![0.0_f32; grid_len];
        let mut sum_len_u = 0.0_f32;
        let mut sum_dy_u = 0.0_f32;
        let mut sum_abs_dy_u = 0.0_f32;
        let mut sum_len_v = 0.0_f32;
        let mut sum_dy_v = 0.0_f32;
        let mut sum_abs_dy_v = 0.0_f32;

        for gy in 0..grid_rows {
            for gx in 1..grid_cols {
                let idx = gy * grid_cols + gx;
                let prev = idx - 1;
                let p0 = grid_pos[prev];
                let p1 = grid_pos[idx];
                let dx = p1[0] - p0[0];
                let dy = p1[1] - p0[1];
                let dz = p1[2] - p0[2];
                let d = (dx * dx + dy * dy + dz * dz).sqrt();
                cum_u[idx] = cum_u[prev] + d;
                sum_len_u += d;
                sum_dy_u += dy;
                sum_abs_dy_u += dy.abs();
            }
        }

        for gx in 0..grid_cols {
            for gy in 1..grid_rows {
                let idx = gy * grid_cols + gx;
                let prev = (gy - 1) * grid_cols + gx;
                let p0 = grid_pos[prev];
                let p1 = grid_pos[idx];
                let dx = p1[0] - p0[0];
                let dy = p1[1] - p0[1];
                let dz = p1[2] - p0[2];
                let d = (dx * dx + dy * dy + dz * dz).sqrt();
                cum_v[idx] = cum_v[prev] + d;
                sum_len_v += d;
                sum_dy_v += dy;
                sum_abs_dy_v += dy.abs();
            }
        }

        let frac_y_u = if sum_len_u > 1e-5 {
            sum_abs_dy_u / sum_len_u
        } else {
            0.0
        };
        let frac_y_v = if sum_len_v > 1e-5 {
            sum_abs_dy_v / sum_len_v
        } else {
            0.0
        };
        let swap_uv = frac_y_u > frac_y_v + 0.15;
        let flip_v = if swap_uv {
            sum_dy_u < 0.0
        } else {
            frac_y_v > 0.3 && sum_dy_v < 0.0
        };

        for idx in 0..grid_len {
            let (u_m, mut v_m) = if swap_uv {
                (cum_v[idx], cum_u[idx])
            } else {
                (cum_u[idx], cum_v[idx])
            };
            if flip_v {
                v_m = -v_m;
            }
            out.push_metric_vertex(grid_pos[idx], grid_norm[idx], [u_m, v_m], grid_lm[idx]);
        }

        // Emit CCW front-facing triangles (flipped from Q3 `RB_SurfaceGrid` CW winding),
        // skipping degenerate zero-area triangles on pinched Bezier apex caps.
        let mut emit_if_non_degenerate = |i0: u32, i1: u32, i2: u32| {
            let p0 = out.position_at(i0);
            let p1 = out.position_at(i1);
            let p2 = out.position_at(i2);
            let ax = p1[0] - p0[0];
            let ay = p1[1] - p0[1];
            let az = p1[2] - p0[2];
            let bx = p2[0] - p0[0];
            let by = p2[1] - p0[1];
            let bz = p2[2] - p0[2];
            let cx = ay * bz - az * by;
            let cy = az * bx - ax * bz;
            let cz = ax * by - ay * bx;
            if cx * cx + cy * cy + cz * cz > 1e-12 {
                out.push_triangle(i0, i1, i2);
            }
        };

        for row in 0..(grid_rows - 1) {
            for col in 0..(grid_cols - 1) {
                let v00 = base_vertex + (row * grid_cols + col) as u32;
                let v10 = v00 + 1;
                let v01 = v00 + grid_cols as u32;
                let v11 = v01 + 1;

                // Q3 CW was (v00, v01, v10) and (v10, v01, v11);
                // Flipping to CCW front-facing gives (v00, v10, v01) and (v10, v11, v01).
                emit_if_non_degenerate(v00, v10, v01);
                emit_if_non_degenerate(v10, v11, v01);
            }
        }

        Ok(())
    }
}

// ============================================================================
// Biquadratic 3×3 Bezier Patch Evaluation
// ============================================================================

#[inline]
fn bernstein_quad(t: f32) -> [f32; 3] {
    let omt = 1.0 - t;
    [omt * omt, 2.0 * omt * t, t * t]
}

#[inline]
fn bernstein_quad_deriv(t: f32) -> [f32; 3] {
    [-2.0 * (1.0 - t), 2.0 * (1.0 - 2.0 * t), 2.0 * t]
}

fn eval_biquadratic_patch(
    ctrl: &[BspVertex],
    stride_w: usize,
    px: usize,
    py: usize,
    u: f32,
    v: f32,
) -> ([f32; 3], [f32; 3], [f32; 2], [f32; 2]) {
    let bu = bernstein_quad(u);
    let bv = bernstein_quad(v);
    let dbu = bernstein_quad_deriv(u);
    let dbv = bernstein_quad_deriv(v);

    let mut pos = [0.0f32; 3];
    let mut norm = [0.0f32; 3];
    let mut st = [0.0f32; 2];
    let mut lm = [0.0f32; 2];
    let mut dp_du = [0.0f32; 3];
    let mut dp_dv = [0.0f32; 3];

    for b in 0..3 {
        let row_idx = (py * 2 + b) * stride_w + px * 2;
        for a in 0..3 {
            let cp = &ctrl[row_idx + a];
            let w = bu[a] * bv[b];
            let wu = dbu[a] * bv[b];
            let wv = bu[a] * dbv[b];

            for k in 0..3 {
                pos[k] += w * cp.xyz[k];
                norm[k] += w * cp.normal[k];
                dp_du[k] += wu * cp.xyz[k];
                dp_dv[k] += wv * cp.xyz[k];
            }
            st[0] += w * cp.st[0];
            st[1] += w * cp.st[1];
            lm[0] += w * cp.lightmap[0];
            lm[1] += w * cp.lightmap[1];
        }
    }

    // Use the exact analytic surface normal `dP/du × dP/dv` (which matches CCW front-face
    // winding `(v00, v10, v01)`) whenever the patch tangents are non-degenerate, falling back
    // to normalized interpolated control-point normals at pinched poles.
    let analytic = [
        dp_du[1] * dp_dv[2] - dp_du[2] * dp_dv[1],
        dp_du[2] * dp_dv[0] - dp_du[0] * dp_dv[2],
        dp_du[0] * dp_dv[1] - dp_du[1] * dp_dv[0],
    ];
    let analytic_len_sq =
        analytic[0] * analytic[0] + analytic[1] * analytic[1] + analytic[2] * analytic[2];
    let interp_len_sq = norm[0] * norm[0] + norm[1] * norm[1] + norm[2] * norm[2];

    let final_normal = if analytic_len_sq > 1e-8 {
        let inv = 1.0 / analytic_len_sq.sqrt();
        [analytic[0] * inv, analytic[1] * inv, analytic[2] * inv]
    } else if interp_len_sq > 1e-6 {
        let inv = 1.0 / interp_len_sq.sqrt();
        [norm[0] * inv, norm[1] * inv, norm[2] * inv]
    } else {
        [0.0, 0.0, 1.0]
    };

    (pos, final_normal, st, lm)
}

// ============================================================================
// Mesh Accumulation & Coordinate Transform (Quake Z-up QU -> Three.js Y-up m)
// ============================================================================

#[derive(Default)]
struct MeshBuilder {
    positions: Vec<f32>,
    normals: Vec<f32>,
    uvs: Vec<f32>,
    lightmap_uvs: Vec<f32>,
    indices: Vec<u32>,
}

impl MeshBuilder {
    #[inline]
    fn vertex_count(&self) -> usize {
        self.positions.len() / 3
    }

    #[inline]
    fn position_at(&self, vertex_idx: u32) -> [f32; 3] {
        let o = (vertex_idx as usize) * 3;
        [self.positions[o], self.positions[o + 1], self.positions[o + 2]]
    }

    #[inline]
    fn push_metric_vertex(
        &mut self,
        pos_three: [f32; 3],
        normal_three: [f32; 3],
        uv_meters: [f32; 2],
        lightmap_uv: [f32; 2],
    ) {
        self.positions.extend_from_slice(&[
            sanitize_f32(pos_three[0]),
            sanitize_f32(pos_three[1]),
            sanitize_f32(pos_three[2]),
        ]);
        self.normals.extend_from_slice(&[
            sanitize_f32(normal_three[0]),
            sanitize_f32(normal_three[1]),
            sanitize_f32(normal_three[2]),
        ]);
        self.uvs
            .extend_from_slice(&[sanitize_f32(uv_meters[0]), sanitize_f32(uv_meters[1])]);
        self.lightmap_uvs.extend_from_slice(&[
            sanitize_f32(lightmap_uv[0]),
            sanitize_f32(lightmap_uv[1]),
        ]);
    }

    #[inline]
    fn push_triangle(&mut self, i0: u32, i1: u32, i2: u32) {
        self.indices.extend_from_slice(&[i0, i1, i2]);
    }
}

/// Exact orientation-preserving right-handed transform matching `coords.ts` (`det = +1`):
/// Sim (+X fwd, +Y left, +Z up, QU) -> Three (+X fwd, +Y up, -Z left, meters), `32 QU = 1.0 m`.
#[inline]
fn q3_pos_to_three_meters(xyz: [f32; 3]) -> [f32; 3] {
    [
        sanitize_f32(xyz[0]) * QU_TO_METERS,
        sanitize_f32(xyz[2]) * QU_TO_METERS,
        -sanitize_f32(xyz[1]) * QU_TO_METERS,
    ]
}

#[inline]
fn q3_normal_to_three(normal: [f32; 3]) -> [f32; 3] {
    [
        sanitize_f32(normal[0]),
        sanitize_f32(normal[2]),
        -sanitize_f32(normal[1]),
    ]
}

#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Derives a right-handed orthonormal metric UV basis `(tangent, bitangent)` in Three.js Y-up
/// meters (`1.0 UV = 1.0 meter`) from a unit surface normal:
/// - Flat floors/ceilings (`|ny| > 0.9995`): aligned to world X/Z meters (`T × B = +n`).
/// - Walls, 45° diagonals, ramps & pitched roofs: `T` is purely horizontal (`T.y = 0`) and
///   `B = n × T` always points right-side up (`B.y > 0`) so masonry/plank/tile courses never tilt.
fn metric_uv_basis_from_three_normal(n: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let nx = sanitize_f32(n[0]);
    let ny = sanitize_f32(n[1]);
    let nz = sanitize_f32(n[2]);
    let len_sq = nx * nx + ny * ny + nz * nz;
    let (nx, ny, nz) = if len_sq > 1e-6 {
        let inv = 1.0 / len_sq.sqrt();
        (nx * inv, ny * inv, nz * inv)
    } else {
        (0.0, 1.0, 0.0)
    };

    let horiz_sq = nx * nx + nz * nz;
    if horiz_sq < 1e-3 {
        let tangent = [1.0, 0.0, 0.0];
        let bitangent = if ny >= 0.0 {
            [0.0, 0.0, -1.0]
        } else {
            [0.0, 0.0, 1.0]
        };
        (tangent, bitangent)
    } else {
        let inv_h = 1.0 / horiz_sq.sqrt();
        // Horizontal tangent `T = normalize((0,1,0) × n)`
        let tx = nz * inv_h;
        let tz = -nx * inv_h;
        // Right-side-up bitangent `B = n × T` (`B.y = sqrt(nx^2 + nz^2) > 0`, `T × B = +n`)
        let bx = -nx * ny * inv_h;
        let by = horiz_sq * inv_h;
        let bz = -ny * nz * inv_h;
        ([tx, 0.0, tz], [bx, by, bz])
    }
}

/// Resolves a single consistent planar normal in Q3 Z-up space for a `FACE_TYPE_POLYGON` face.
fn resolve_polygon_face_normal(
    face: BspFace,
    verts: &[BspVertex],
    meshverts: &[i32],
    fallback: [f32; 3],
) -> [f32; 3] {
    let lv = face.lightmap_vecs[2];
    let lv_sq = lv[0] * lv[0] + lv[1] * lv[1] + lv[2] * lv[2];
    if lv_sq > 1e-4 && lv[0].is_finite() && lv[1].is_finite() && lv[2].is_finite() {
        return sanitize_normal(lv, fallback);
    }

    // Derive exact geometric normal from the face's triangles (Q3 CW winding -> `(pc - pa) × (pb - pa)`).
    let mut sum = [0.0_f32; 3];
    let n_verts = verts.len();
    for &[a, b, c] in meshverts.as_chunks::<3>().0 {
        if a >= 0
            && b >= 0
            && c >= 0
            && (a as usize) < n_verts
            && (b as usize) < n_verts
            && (c as usize) < n_verts
        {
            let pa = verts[a as usize].xyz;
            let pb = verts[b as usize].xyz;
            let pc = verts[c as usize].xyz;
            let e1 = [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]];
            let e2 = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
            sum[0] += e1[1] * e2[2] - e1[2] * e2[1];
            sum[1] += e1[2] * e2[0] - e1[0] * e2[2];
            sum[2] += e1[0] * e2[1] - e1[1] * e2[0];
        }
    }
    let sum_sq = sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2];
    if sum_sq > 1e-6 {
        return sanitize_normal(sum, fallback);
    }

    verts
        .first()
        .map(|v| sanitize_normal(v.normal, fallback))
        .unwrap_or(fallback)
}

/// Computes edge-length-weighted physical `meters / dST` ratio for a `FACE_TYPE_MESH` prop face.
fn compute_mesh_metric_st_scale(verts: &[BspVertex], meshverts: &[i32]) -> Option<f32> {
    let n_verts = verts.len();
    let mut sum_meters = 0.0_f64;
    let mut sum_dst = 0.0_f64;

    for &[a, b, c] in meshverts.as_chunks::<3>().0 {
        if a < 0
            || b < 0
            || c < 0
            || (a as usize) >= n_verts
            || (b as usize) >= n_verts
            || (c as usize) >= n_verts
        {
            continue;
        }
        let va = &verts[a as usize];
        let vb = &verts[b as usize];
        let vc = &verts[c as usize];
        for (u_v, w_v) in [(va, vb), (vb, vc), (vc, va)] {
            let dx = (w_v.xyz[0] - u_v.xyz[0]) as f64 * (QU_TO_METERS as f64);
            let dy = (w_v.xyz[1] - u_v.xyz[1]) as f64 * (QU_TO_METERS as f64);
            let dz = (w_v.xyz[2] - u_v.xyz[2]) as f64 * (QU_TO_METERS as f64);
            let dm = (dx * dx + dy * dy + dz * dz).sqrt();
            let ds = (w_v.st[0] - u_v.st[0]) as f64;
            let dt = (w_v.st[1] - u_v.st[1]) as f64;
            let dst = (ds * ds + dt * dt).sqrt();
            if dm > 1e-4 && dst > 1e-4 && dm.is_finite() && dst.is_finite() {
                sum_meters += dm;
                sum_dst += dst;
            }
        }
    }

    if sum_dst > 1e-5 && sum_meters > 1e-4 {
        Some((sum_meters / sum_dst).clamp(0.25, 8.0) as f32)
    } else {
        None
    }
}

/// Computes authentic Quake III `AimAtTarget` ballistic launch velocity for a `trigger_push` pad.
fn compute_q3_push_velocity(bounds: Aabb, dest: Vec3, gravity: f32) -> Vec3 {
    let origin = bounds.centroid();
    let height = dest.z - origin.z;
    let dx = dest.x - origin.x;
    let dy = dest.y - origin.y;
    if height > 1.0 {
        let time = (height / (0.5 * gravity)).sqrt();
        Vec3::new(dx / time, dy / time, time * gravity)
    } else {
        let horiz_dist = (dx * dx + dy * dy).sqrt();
        let time = (horiz_dist / 800.0).clamp(0.25, 1.5);
        let vz = ((height + 0.5 * gravity * time * time) / time).max(200.0);
        Vec3::new(dx / time, dy / time, vz)
    }
}

#[inline]
fn sanitize_f32(v: f32) -> f32 {
    if v.is_finite() {
        if v.abs() < 1e-7 {
            0.0
        } else {
            v
        }
    } else {
        0.0
    }
}

#[inline]
fn sanitize_normal(n: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    let x = sanitize_f32(n[0]);
    let y = sanitize_f32(n[1]);
    let z = sanitize_f32(n[2]);
    let len_sq = x * x + y * y + z * z;
    if len_sq > 1e-6 {
        let inv = 1.0 / len_sq.sqrt();
        [x * inv, y * inv, z * inv]
    } else {
        fallback
    }
}

// ============================================================================
// Exact Double-Precision Triple-Plane Intersection for ConvexBrush Bounds
// ============================================================================

#[derive(Copy, Clone, Debug)]
struct DVec3 {
    x: f64,
    y: f64,
    z: f64,
}

impl DVec3 {
    #[inline]
    fn add(self, rhs: Self) -> Self {
        Self {
            x: self.x + rhs.x,
            y: self.y + rhs.y,
            z: self.z + rhs.z,
        }
    }

    #[inline]
    fn mul(self, s: f64) -> Self {
        Self {
            x: self.x * s,
            y: self.y * s,
            z: self.z * s,
        }
    }

    #[inline]
    fn dot(self, rhs: Self) -> f64 {
        self.x * rhs.x + self.y * rhs.y + self.z * rhs.z
    }

    #[inline]
    fn cross(self, rhs: Self) -> Self {
        Self {
            x: self.y * rhs.z - self.z * rhs.y,
            y: self.z * rhs.x - self.x * rhs.z,
            z: self.x * rhs.y - self.y * rhs.x,
        }
    }

    #[inline]
    fn length(self) -> f64 {
        self.dot(self).sqrt()
    }

    #[inline]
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
    fn from_bsp_plane(p: BspPlane) -> Option<Self> {
        let nx = p.normal[0] as f64;
        let ny = p.normal[1] as f64;
        let nz = p.normal[2] as f64;
        let dist = p.dist as f64;
        if !nx.is_finite() || !ny.is_finite() || !nz.is_finite() || !dist.is_finite() {
            return None;
        }
        let n = DVec3 {
            x: nx,
            y: ny,
            z: nz,
        };
        let len = n.length();
        if len < 1e-6 {
            return None;
        }
        Some(Self {
            normal: n.mul(1.0 / len),
            dist: dist / len,
        })
    }

    fn to_sim_plane(self) -> Plane {
        Plane {
            normal: self.normal.to_vec3(),
            dist: clean_f32(self.dist),
        }
    }
}

/// Attempts to recover tight axial bounds directly from canonical Q3 axial bevel planes.
fn extract_axial_plane_bounds(planes: &[DPlane]) -> Option<(DVec3, DVec3)> {
    let mut min_x: Option<f64> = None;
    let mut max_x: Option<f64> = None;
    let mut min_y: Option<f64> = None;
    let mut max_y: Option<f64> = None;
    let mut min_z: Option<f64> = None;
    let mut max_z: Option<f64> = None;

    for p in planes {
        let n = p.normal;
        if n.x < -0.9999 && n.y.abs() < 1e-4 && n.z.abs() < 1e-4 {
            let v = -p.dist;
            min_x = Some(min_x.map_or(v, |cur| cur.max(v)));
        } else if n.x > 0.9999 && n.y.abs() < 1e-4 && n.z.abs() < 1e-4 {
            let v = p.dist;
            max_x = Some(max_x.map_or(v, |cur| cur.min(v)));
        } else if n.y < -0.9999 && n.x.abs() < 1e-4 && n.z.abs() < 1e-4 {
            let v = -p.dist;
            min_y = Some(min_y.map_or(v, |cur| cur.max(v)));
        } else if n.y > 0.9999 && n.x.abs() < 1e-4 && n.z.abs() < 1e-4 {
            let v = p.dist;
            max_y = Some(max_y.map_or(v, |cur| cur.min(v)));
        } else if n.z < -0.9999 && n.x.abs() < 1e-4 && n.y.abs() < 1e-4 {
            let v = -p.dist;
            min_z = Some(min_z.map_or(v, |cur| cur.max(v)));
        } else if n.z > 0.9999 && n.x.abs() < 1e-4 && n.y.abs() < 1e-4 {
            let v = p.dist;
            max_z = Some(max_z.map_or(v, |cur| cur.min(v)));
        }
    }

    let (x0, x1, y0, y1, z0, z1) = (min_x?, max_x?, min_y?, max_y?, min_z?, max_z?);
    if x1 > x0 && y1 > y0 && z1 > z0 {
        Some((
            DVec3 {
                x: x0,
                y: y0,
                z: z0,
            },
            DVec3 {
                x: x1,
                y: y1,
                z: z1,
            },
        ))
    } else {
        None
    }
}

/// Computes exact tight AABB of a convex brush via triple-plane intersections (Cramer's rule).
fn compute_brush_bounds(planes: &[DPlane]) -> Option<(DVec3, DVec3)> {
    // For very high-face-count convex brushes (>24 planes), use exact Q3 axial bevel bounds
    // (`CM_BoundBrush`) when all 6 axial planes are present to stay O(N).
    if planes.len() > MAX_TRIPLE_INTERSECTION_PLANES {
        if let Some(axial) = extract_axial_plane_bounds(planes) {
            return Some(axial);
        }
    }

    let vertices = solve_brush_vertices(planes);
    if vertices.len() >= 4 {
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
        return Some((min_d, max_d));
    }

    // Fallback to Q3 `CM_BoundBrush` axial bounding planes for numerically thin/sliver brushes.
    extract_axial_plane_bounds(planes)
}

fn solve_brush_vertices(planes: &[DPlane]) -> Vec<DVec3> {
    let n = planes.len();
    let mut vertices: Vec<DVec3> = Vec::new();

    for i in 0..n {
        let n1 = planes[i].normal;
        let d1 = planes[i].dist;
        for j in (i + 1)..n {
            let n2 = planes[j].normal;
            let d2 = planes[j].dist;
            for k in (j + 1)..n {
                let n3 = planes[k].normal;
                let d3 = planes[k].dist;

                let n2_x_n3 = n2.cross(n3);
                let det = n1.dot(n2_x_n3);
                if det.abs() < DET_EPSILON {
                    continue;
                }

                let n3_x_n1 = n3.cross(n1);
                let n1_x_n2 = n1.cross(n2);
                let p = n2_x_n3
                    .mul(d1)
                    .add(n3_x_n1.mul(d2))
                    .add(n1_x_n2.mul(d3))
                    .mul(1.0 / det);

                if !p.x.is_finite() || !p.y.is_finite() || !p.z.is_finite() {
                    continue;
                }

                if !planes
                    .iter()
                    .all(|pl| pl.normal.dot(p) <= pl.dist + VERTEX_EPSILON)
                {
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
    let non_axial: Vec<DPlane> = planes
        .iter()
        .copied()
        .filter(|p| !is_axial_plane(p.normal))
        .collect();

    if non_axial.len() == 1 {
        let slope = non_axial[0].normal;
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

fn add_axial_bevel_planes(planes: &mut Vec<DPlane>, min: DVec3, max: DVec3) {
    let axial = [
        DPlane {
            normal: DVec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            dist: max.x,
        },
        DPlane {
            normal: DVec3 {
                x: -1.0,
                y: 0.0,
                z: 0.0,
            },
            dist: -min.x,
        },
        DPlane {
            normal: DVec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            dist: max.y,
        },
        DPlane {
            normal: DVec3 {
                x: 0.0,
                y: -1.0,
                z: 0.0,
            },
            dist: -min.y,
        },
        DPlane {
            normal: DVec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            dist: max.z,
        },
        DPlane {
            normal: DVec3 {
                x: 0.0,
                y: 0.0,
                z: -1.0,
            },
            dist: -min.z,
        },
    ];

    for bevel in axial {
        let exists = planes.iter().any(|p| {
            p.normal.dot(bevel.normal) > 0.9999 && (p.dist - bevel.dist).abs() < 1e-2
        });
        if !exists {
            planes.push(bevel);
        }
    }
}

// ============================================================================
// Entity Property Helpers
// ============================================================================

fn checked_range(
    context: &'static str,
    first: i32,
    count: i32,
    len: usize,
) -> Result<(usize, usize), BspError> {
    if count == 0 {
        return Ok((0, 0));
    }
    if first < 0 || count < 0 {
        return Err(BspError::IndexOutOfBounds {
            context,
            index: first.min(count),
            len,
        });
    }
    let start = first as usize;
    let end = start
        .checked_add(count as usize)
        .ok_or(BspError::IndexOutOfBounds {
            context,
            index: first,
            len,
        })?;
    if end > len {
        return Err(BspError::IndexOutOfBounds {
            context,
            index: end as i32,
            len,
        });
    }
    Ok((start, end))
}

fn select_primary_spawn(
    spawns: &[BspSpawnPoint],
    collision_brushes: &[ConvexBrush],
) -> (Vec3, f32) {
    if spawns.is_empty() {
        return (Vec3::new(0.0, 0.0, 28.0), 0.0);
    }

    // Order candidates by UrT preference: info_player_start -> info_player_deathmatch -> other spawns.
    let mut ordered: Vec<&BspSpawnPoint> = Vec::with_capacity(spawns.len());
    for s in spawns
        .iter()
        .filter(|s| s.classname.eq_ignore_ascii_case("info_player_start"))
    {
        ordered.push(s);
    }
    for s in spawns
        .iter()
        .filter(|s| s.classname.eq_ignore_ascii_case("info_player_deathmatch"))
    {
        ordered.push(s);
    }
    for s in spawns.iter().filter(|s| {
        !s.classname.eq_ignore_ascii_case("info_player_start")
            && !s.classname.eq_ignore_ascii_case("info_player_deathmatch")
    }) {
        ordered.push(s);
    }

    if !collision_brushes.is_empty() {
        let world = CollisionWorld::new(collision_brushes.to_vec());
        let cfg = PhysicsConfig::urt_authentic();

        // First pass: exact spawn origin is clear (!start_solid) with walkable floor below.
        for s in &ordered {
            let tr = world.box_trace(
                s.pos,
                Vec3::new(s.pos.x, s.pos.y, s.pos.z - 256.0),
                cfg.hull_mins,
                cfg.stand_hull_maxs,
            );
            if !tr.start_solid && tr.fraction < 1.0 && tr.plane_normal.z >= cfg.min_walk_normal {
                return (s.pos, s.yaw);
            }
        }

        // Second pass (Quake III G_SelectSpawnPoint nudge): try raising spawn by +9 QU in case
        // mapper placed entity origin flush with the floor plane.
        for s in &ordered {
            let lifted = Vec3::new(s.pos.x, s.pos.y, s.pos.z + 9.0);
            let tr = world.box_trace(
                lifted,
                Vec3::new(lifted.x, lifted.y, lifted.z - 256.0),
                cfg.hull_mins,
                cfg.stand_hull_maxs,
            );
            if !tr.start_solid && tr.fraction < 1.0 && tr.plane_normal.z >= cfg.min_walk_normal {
                return (lifted, s.yaw);
            }
        }
    }

    (ordered[0].pos, ordered[0].yaw)
}

fn is_spawn_classname(classname: &str) -> bool {
    classname.eq_ignore_ascii_case("info_player_start")
        || classname.eq_ignore_ascii_case("info_player_deathmatch")
        || classname.eq_ignore_ascii_case("team_CTF_redspawn")
        || classname.eq_ignore_ascii_case("team_CTF_bluespawn")
        || classname.eq_ignore_ascii_case("team_CTF_redplayer")
        || classname.eq_ignore_ascii_case("team_CTF_blueplayer")
        || classname.eq_ignore_ascii_case("info_ut_spawn")
}

fn is_teleport_dest_classname(classname: &str) -> bool {
    classname.eq_ignore_ascii_case("target_position")
        || classname.eq_ignore_ascii_case("misc_teleporter_dest")
        || classname.eq_ignore_ascii_case("info_notnull")
}

fn parse_vec3_str(raw: &str) -> Option<Vec3> {
    let mut parts = raw.split_whitespace();
    let x = parts.next()?.parse::<f32>().ok()?;
    let y = parts.next()?.parse::<f32>().ok()?;
    let z = parts.next()?.parse::<f32>().ok()?;
    if x.is_finite() && y.is_finite() && z.is_finite() {
        Some(Vec3::new(x, y, z))
    } else {
        None
    }
}

fn parse_entity_yaw_rad(ent: &BspEntity) -> f32 {
    if let Some(angles_raw) = ent.get("angles") {
        let mut parts = angles_raw.split_whitespace();
        let _pitch = parts.next();
        if let Some(yaw_deg) = parts.next().and_then(|s| s.parse::<f32>().ok()) {
            if yaw_deg.is_finite() {
                return yaw_deg.to_radians();
            }
        }
    }
    if let Some(angle_deg) = ent.get("angle").and_then(|s| s.trim().parse::<f32>().ok()) {
        if angle_deg.is_finite() && angle_deg != -1.0 && angle_deg != -2.0 {
            return angle_deg.to_radians();
        }
    }
    0.0
}

fn parse_inline_model_index(model_str: &str) -> Option<usize> {
    let trimmed = model_str.trim();
    let num = trimmed.strip_prefix('*')?;
    num.parse::<usize>().ok()
}
