pub mod ibsp;
pub mod lightmap;
pub mod material;
pub mod pk3;

pub use ibsp::{
    parse_entities, q3_contents, q3_surface, BspBrush, BspBrushSide, BspEntity, BspError, BspFace,
    BspLiquidVolume, BspLoadOptions, BspLoadStats, BspMaterialMesh, BspModel, BspPlane,
    BspPushTrigger, BspShader, BspSpawnPoint, BspTeleporter, BspTriggerHurt, BspVertex, IbspFile,
    LoadedBspMap, LumpDirEntry, DEFAULT_PATCH_SUBDIV, FACE_TYPE_FLARE, FACE_TYPE_MESH,
    FACE_TYPE_PATCH, FACE_TYPE_POLYGON, HEADER_LUMPS, HEADER_SIZE, IBSP_MAGIC, IBSP_VERSION,
    LIGHTMAP_BYTES, LUMP_BRUSHES, LUMP_BRUSHSIDES, LUMP_ENTITIES, LUMP_FACES, LUMP_FOGS,
    LUMP_LEAFBRUSHES, LUMP_LEAFS, LUMP_LEAFSURFACES, LUMP_LIGHTGRID, LUMP_LIGHTMAPS,
    LUMP_MESHVERTS, LUMP_MODELS, LUMP_NODES, LUMP_PLANES, LUMP_SHADERS, LUMP_VERTEXES,
    LUMP_VISIBILITY, Q3_UV_TO_METERS, QU_TO_METERS,
};
pub use sim_core::LiquidKind;
pub use lightmap::{
    color_shift_lighting_rgb, decode_base64, encode_base64, encode_rgb_png, PackedLightmapAtlas,
    HALF_TEXEL_INSET, LIGHTMAP_OVERBRIGHT_SHIFT, LIGHTMAP_PAGE_BYTES, LIGHTMAP_TILE_SIZE,
};
pub use material::{
    is_invisible_render_shader, is_tool_shader, map_shader_to_semantic_material,
    q3_flags_to_sim_flags,
};
pub use pk3::{extract_bsp_from_pk3, list_pk3_maps, load_pk3_bytes, load_pk3_file};

use sim_core::ArenaDefinition;
use std::fs;
use std::path::Path;

impl LoadedBspMap {
    /// Converts this loaded BSP map into a `sim_core::ArenaDefinition` for direct use
    /// with `sim_core::CollisionWorld` and `sim_core::GameWorld`.
    pub fn to_arena_definition(&self) -> ArenaDefinition {
        ArenaDefinition {
            name: self.map_name.clone(),
            spawn_pos: self.spawn_pos,
            spawn_yaw: self.spawn_yaw,
            brushes: self.collision_brushes.clone(),
        }
    }
}

/// Parses and compiles a raw IBSP v46 `.bsp` byte slice directly from memory.
pub fn load_bsp_bytes(bsp_bytes: &[u8], map_name: &str) -> Result<LoadedBspMap, BspError> {
    load_bsp_bytes_with_options(bsp_bytes, map_name, BspLoadOptions::default())
}

/// Parses and compiles a raw IBSP v46 `.bsp` byte slice with custom tessellation options.
pub fn load_bsp_bytes_with_options(
    bsp_bytes: &[u8],
    map_name: &str,
    options: BspLoadOptions,
) -> Result<LoadedBspMap, BspError> {
    let ibsp = IbspFile::parse(bsp_bytes)?;
    ibsp.compile(map_name, options)
}

/// Auto-detects `.bsp` (`"IBSP"`) vs `.pk3` (`"PK\x03\x04"` / ZIP) from an in-memory buffer
/// and compiles the map. Ideal for WASM browser drag-and-drop.
pub fn load_map_bytes(
    bytes: &[u8],
    fallback_name: &str,
    map_filter: Option<&str>,
) -> Result<LoadedBspMap, BspError> {
    load_map_bytes_with_options(bytes, fallback_name, map_filter, BspLoadOptions::default())
}

/// Auto-detects `.bsp` vs `.pk3` from an in-memory buffer with custom options.
pub fn load_map_bytes_with_options(
    bytes: &[u8],
    fallback_name: &str,
    map_filter: Option<&str>,
    options: BspLoadOptions,
) -> Result<LoadedBspMap, BspError> {
    if bytes.len() >= 4 && bytes[0..4] == IBSP_MAGIC {
        return load_bsp_bytes_with_options(bytes, fallback_name, options);
    }
    if bytes.len() >= 4 && bytes[0..2] == *b"PK" {
        return load_pk3_bytes(bytes, map_filter, options);
    }
    // Fallback to IBSP parser to produce an explicit magic/version error.
    load_bsp_bytes_with_options(bytes, fallback_name, options)
}

/// Loads either a `.bsp` or `.pk3` file from disk, auto-detecting format by header magic.
pub fn load_map_file(path: &Path, map_filter: Option<&str>) -> Result<LoadedBspMap, BspError> {
    load_map_file_with_options(path, map_filter, BspLoadOptions::default())
}

/// Loads either a `.bsp` or `.pk3` file from disk with custom options.
pub fn load_map_file_with_options(
    path: &Path,
    map_filter: Option<&str>,
    options: BspLoadOptions,
) -> Result<LoadedBspMap, BspError> {
    let bytes = fs::read(path).map_err(|e| BspError::Io(e.to_string()))?;
    let fallback_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("bsp_map");
    load_map_bytes_with_options(&bytes, fallback_name, map_filter, options)
}
