use bsp_loader::{
    color_shift_lighting_rgb, decode_base64, extract_bsp_from_pk3, list_pk3_maps, load_bsp_bytes,
    load_map_bytes, load_map_file, load_pk3_bytes, load_pk3_file, map_shader_to_semantic_material,
    q3_contents, q3_surface, BspBrush, BspBrushSide, BspError, BspFace, BspLoadOptions, BspModel,
    BspPlane, BspVertex, IbspFile, LiquidKind, LoadedBspMap, PackedLightmapAtlas,
    DEFAULT_PATCH_SUBDIV, FACE_TYPE_MESH, FACE_TYPE_PATCH, FACE_TYPE_POLYGON, HALF_TEXEL_INSET,
    HEADER_LUMPS, IBSP_MAGIC, IBSP_VERSION, LIGHTMAP_BYTES, LIGHTMAP_OVERBRIGHT_SHIFT,
    LIGHTMAP_TILE_SIZE, LUMP_BRUSHES, LUMP_BRUSHSIDES, LUMP_ENTITIES, LUMP_FACES, LUMP_LIGHTMAPS,
    LUMP_MESHVERTS, LUMP_MODELS, LUMP_PLANES, LUMP_SHADERS, LUMP_VERTEXES, QU_TO_METERS,
};
use sim_core::{
    buttons, pmove_step, surface_flags, BrushRenderShape, CollisionWorld, LiquidVolume,
    PhysicsConfig, PlayerInput, PlayerState, Vec3,
};
use std::io::{Cursor, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::CompressionMethod;

/// Helper to construct a 100% valid in-memory Quake III IBSP v46 binary for deterministic tests.
#[derive(Default)]
struct SyntheticBspBuilder {
    entities: String,
    shaders: Vec<(String, u32, u32)>,
    planes: Vec<BspPlane>,
    models: Vec<BspModel>,
    brushes: Vec<BspBrush>,
    brush_sides: Vec<BspBrushSide>,
    vertices: Vec<BspVertex>,
    meshverts: Vec<i32>,
    faces: Vec<BspFace>,
    lightmap_pages: usize,
}

impl SyntheticBspBuilder {
    fn add_shader(&mut self, name: &str, surface_flags: u32, content_flags: u32) -> i32 {
        let idx = self.shaders.len() as i32;
        self.shaders
            .push((name.to_string(), surface_flags, content_flags));
        idx
    }

    fn add_plane(&mut self, normal: [f32; 3], dist: f32) -> i32 {
        let idx = self.planes.len() as i32;
        self.planes.push(BspPlane { normal, dist });
        idx
    }

    fn add_box_brush(&mut self, min: [f32; 3], max: [f32; 3], shader_num: i32) -> i32 {
        let first_side = self.brush_sides.len() as i32;
        let axial = [
            ([-1.0, 0.0, 0.0], -min[0]),
            ([1.0, 0.0, 0.0], max[0]),
            ([0.0, -1.0, 0.0], -min[1]),
            ([0.0, 1.0, 0.0], max[1]),
            ([0.0, 0.0, -1.0], -min[2]),
            ([0.0, 0.0, 1.0], max[2]),
        ];
        for (n, d) in axial {
            let p = self.add_plane(n, d);
            self.brush_sides.push(BspBrushSide {
                plane_num: p,
                shader_num,
            });
        }
        let idx = self.brushes.len() as i32;
        self.brushes.push(BspBrush {
            first_side,
            num_sides: 6,
            shader_num,
        });
        idx
    }

    /// Adds a 5-sided wedge ramp rising from `min[2]` at `min[0]` to `max[2]` at `max[0]` (+X climb)
    /// intentionally WITHOUT the top `+Z` bevel plane so triple-plane intersection is tested!
    fn add_wedge_ramp_plus_x(&mut self, min: [f32; 3], max: [f32; 3], shader_num: i32) -> i32 {
        let dx = max[0] - min[0];
        let dz = max[2] - min[2];
        let len = (dx * dx + dz * dz).sqrt();
        let sn = [-dz / len, 0.0, dx / len];
        let sd = sn[0] * min[0] + sn[2] * min[2];

        let first_side = self.brush_sides.len() as i32;
        let side_planes = [
            ([1.0, 0.0, 0.0], max[0]),  // high +X back wall
            ([0.0, -1.0, 0.0], -min[1]), // -Y side
            ([0.0, 1.0, 0.0], max[1]),   // +Y side
            ([0.0, 0.0, -1.0], -min[2]), // bottom -Z
            (sn, sd),                    // diagonal slope face
        ];
        for (n, d) in side_planes {
            let p = self.add_plane(n, d);
            self.brush_sides.push(BspBrushSide {
                plane_num: p,
                shader_num,
            });
        }
        let idx = self.brushes.len() as i32;
        self.brushes.push(BspBrush {
            first_side,
            num_sides: 5,
            shader_num,
        });
        idx
    }

    /// Adds a face of type `FACE_TYPE_POLYGON` or `FACE_TYPE_MESH` with Quake III CW quad winding.
    fn add_quad_face(
        &mut self,
        surface_type: i32,
        shader_num: i32,
        corners: [[f32; 3]; 4],
        normal: [f32; 3],
    ) {
        let first_vert = self.vertices.len() as i32;
        let pts = [
            (corners[0], [0.0, 0.0]),
            (corners[1], [1.0, 0.0]),
            (corners[2], [1.0, 1.0]),
            (corners[3], [0.0, 1.0]),
        ];
        for (xyz, st) in pts {
            self.vertices.push(BspVertex {
                xyz,
                st,
                lightmap: [0.0, 0.0],
                normal,
                color: [255, 255, 255, 255],
            });
        }
        let first_index = self.meshverts.len() as i32;
        // Quake III stores CW triangles: (0, 2, 1) and (0, 3, 2) for CCW quad (p0,p1,p2,p3).
        self.meshverts.extend_from_slice(&[0, 2, 1, 0, 3, 2]);

        self.faces.push(BspFace {
            shader_num,
            fog_num: -1,
            surface_type,
            first_vert,
            num_verts: 4,
            first_index,
            num_indexes: 6,
            lightmap_num: 0,
            lightmap_x: 0,
            lightmap_y: 0,
            lightmap_width: 0,
            lightmap_height: 0,
            lightmap_origin: [0.0; 3],
            lightmap_vecs: [[0.0; 3], [0.0; 3], normal],
            patch_width: 0,
            patch_height: 0,
        });
    }

    /// Adds a quadratic Bezier patch (`FACE_TYPE_PATCH`) of dimensions `(width, height)`.
    fn add_patch_face(
        &mut self,
        shader_num: i32,
        width: i32,
        height: i32,
        ctrl_verts: &[BspVertex],
    ) {
        assert_eq!(ctrl_verts.len(), (width * height) as usize);
        let first_vert = self.vertices.len() as i32;
        self.vertices.extend_from_slice(ctrl_verts);

        self.faces.push(BspFace {
            shader_num,
            fog_num: -1,
            surface_type: FACE_TYPE_PATCH,
            first_vert,
            num_verts: ctrl_verts.len() as i32,
            first_index: 0,
            num_indexes: 0,
            lightmap_num: -1,
            lightmap_x: 0,
            lightmap_y: 0,
            lightmap_width: 0,
            lightmap_height: 0,
            lightmap_origin: [0.0; 3],
            lightmap_vecs: [[0.0; 3]; 3],
            patch_width: width,
            patch_height: height,
        });
    }

    fn build(&self) -> Vec<u8> {
        let mut lump_payloads: [Vec<u8>; HEADER_LUMPS] = Default::default();

        // Lump 0: Entities (NUL-terminated)
        let mut ent = self.entities.as_bytes().to_vec();
        ent.push(0);
        lump_payloads[LUMP_ENTITIES] = ent;

        // Lump 1: Shaders (72 bytes each)
        for (name, sf, cf) in &self.shaders {
            let mut name_buf = [0u8; 64];
            let bytes = name.as_bytes();
            let copy_len = bytes.len().min(63);
            name_buf[..copy_len].copy_from_slice(&bytes[..copy_len]);
            lump_payloads[LUMP_SHADERS].extend_from_slice(&name_buf);
            lump_payloads[LUMP_SHADERS].extend_from_slice(&sf.to_le_bytes());
            lump_payloads[LUMP_SHADERS].extend_from_slice(&cf.to_le_bytes());
        }

        // Lump 2: Planes (16 bytes each)
        for p in &self.planes {
            for c in p.normal {
                lump_payloads[LUMP_PLANES].extend_from_slice(&c.to_le_bytes());
            }
            lump_payloads[LUMP_PLANES].extend_from_slice(&p.dist.to_le_bytes());
        }

        // Lump 7: Models (40 bytes each)
        for m in &self.models {
            for c in m.mins {
                lump_payloads[LUMP_MODELS].extend_from_slice(&c.to_le_bytes());
            }
            for c in m.maxs {
                lump_payloads[LUMP_MODELS].extend_from_slice(&c.to_le_bytes());
            }
            lump_payloads[LUMP_MODELS].extend_from_slice(&m.first_surface.to_le_bytes());
            lump_payloads[LUMP_MODELS].extend_from_slice(&m.num_surfaces.to_le_bytes());
            lump_payloads[LUMP_MODELS].extend_from_slice(&m.first_brush.to_le_bytes());
            lump_payloads[LUMP_MODELS].extend_from_slice(&m.num_brushes.to_le_bytes());
        }

        // Lump 8: Brushes (12 bytes each)
        for b in &self.brushes {
            lump_payloads[LUMP_BRUSHES].extend_from_slice(&b.first_side.to_le_bytes());
            lump_payloads[LUMP_BRUSHES].extend_from_slice(&b.num_sides.to_le_bytes());
            lump_payloads[LUMP_BRUSHES].extend_from_slice(&b.shader_num.to_le_bytes());
        }

        // Lump 9: BrushSides (8 bytes each)
        for s in &self.brush_sides {
            lump_payloads[LUMP_BRUSHSIDES].extend_from_slice(&s.plane_num.to_le_bytes());
            lump_payloads[LUMP_BRUSHSIDES].extend_from_slice(&s.shader_num.to_le_bytes());
        }

        // Lump 10: Vertexes (44 bytes each)
        for v in &self.vertices {
            for c in v.xyz {
                lump_payloads[LUMP_VERTEXES].extend_from_slice(&c.to_le_bytes());
            }
            for c in v.st {
                lump_payloads[LUMP_VERTEXES].extend_from_slice(&c.to_le_bytes());
            }
            for c in v.lightmap {
                lump_payloads[LUMP_VERTEXES].extend_from_slice(&c.to_le_bytes());
            }
            for c in v.normal {
                lump_payloads[LUMP_VERTEXES].extend_from_slice(&c.to_le_bytes());
            }
            lump_payloads[LUMP_VERTEXES].extend_from_slice(&v.color);
        }

        // Lump 11: MeshVerts (4 bytes each)
        for &mv in &self.meshverts {
            lump_payloads[LUMP_MESHVERTS].extend_from_slice(&mv.to_le_bytes());
        }

        // Lump 13: Faces (104 bytes each)
        for f in &self.faces {
            let ints = [
                f.shader_num,
                f.fog_num,
                f.surface_type,
                f.first_vert,
                f.num_verts,
                f.first_index,
                f.num_indexes,
                f.lightmap_num,
                f.lightmap_x,
                f.lightmap_y,
                f.lightmap_width,
                f.lightmap_height,
            ];
            for v in ints {
                lump_payloads[LUMP_FACES].extend_from_slice(&v.to_le_bytes());
            }
            for c in f.lightmap_origin {
                lump_payloads[LUMP_FACES].extend_from_slice(&c.to_le_bytes());
            }
            for row in f.lightmap_vecs {
                for c in row {
                    lump_payloads[LUMP_FACES].extend_from_slice(&c.to_le_bytes());
                }
            }
            lump_payloads[LUMP_FACES].extend_from_slice(&f.patch_width.to_le_bytes());
            lump_payloads[LUMP_FACES].extend_from_slice(&f.patch_height.to_le_bytes());
        }

        // Lump 14: Lightmaps
        lump_payloads[LUMP_LIGHTMAPS] = vec![128u8; self.lightmap_pages * LIGHTMAP_BYTES];

        // Assemble header + 4-byte aligned lumps.
        let mut out = Vec::new();
        out.extend_from_slice(&IBSP_MAGIC);
        out.extend_from_slice(&IBSP_VERSION.to_le_bytes());
        let dir_start = out.len();
        out.resize(dir_start + HEADER_LUMPS * 8, 0);

        for (i, payload) in lump_payloads.iter().enumerate() {
            while out.len() % 4 != 0 {
                out.push(0);
            }
            let offset = out.len() as i32;
            let length = payload.len() as i32;
            let entry_pos = dir_start + i * 8;
            out[entry_pos..entry_pos + 4].copy_from_slice(&offset.to_le_bytes());
            out[entry_pos + 4..entry_pos + 8].copy_from_slice(&length.to_le_bytes());
            out.extend_from_slice(payload);
        }

        out
    }
}

fn build_synthetic_test_bsp() -> Vec<u8> {
    let mut b = SyntheticBspBuilder {
        entities: r#"
// Synthetic Quake III / Urban Terror IBSP v46 test map
{
"classname" "worldspawn"
"message" "Synthetic UrT Jump Test"
"ambient" "20"
}
{
"classname" "info_player_start"
"origin" "0 0 28"
"angle" "90"
}
{
"classname" "info_player_deathmatch"
"origin" "64 64 28"
"angles" "0 180 0"
}
{
"classname" "team_CTF_redspawn"
"origin" "-128 0 28"
"angle" "0"
}
{
"classname" "team_CTF_bluespawn"
"origin" "128 0 28"
"angle" "270"
}
{
"classname" "trigger_teleport"
"model" "*1"
"target" "stage_2_dest"
}
{
"classname" "misc_teleporter_dest"
"targetname" "stage_2_dest"
"origin" "512 64 128"
"angle" "45"
}
{
"classname" "trigger_teleport"
"model" "*2"
"target" "pit_recovery"
}
{
"classname" "target_position"
"targetname" "pit_recovery"
"origin" "0 0 40"
"angle" "0"
}
{
"classname" "trigger_hurt"
"model" "*3"
"dmg" "50"
}
"#
        .to_string(),
        ..Default::default()
    };

    let sh_floor = b.add_shader("textures/urt/concrete/floor_grid", 0, q3_contents::CONTENTS_SOLID);
    let sh_ramp = b.add_shader("textures/urt/asphalt/slide_lane", 0, q3_contents::CONTENTS_SOLID);
    let sh_slick = b.add_shader(
        "textures/jump/icy_pad",
        q3_surface::SURF_SLICK | q3_surface::SURF_NODAMAGE,
        q3_contents::CONTENTS_SOLID,
    );
    let sh_clip = b.add_shader(
        "textures/common/clip",
        q3_surface::SURF_NODRAW | q3_surface::SURF_NOIMPACT,
        q3_contents::CONTENTS_PLAYERCLIP,
    );
    let sh_ladder = b.add_shader(
        "textures/common/ladderclip",
        q3_surface::SURF_LADDER | q3_surface::SURF_NODRAW,
        q3_contents::CONTENTS_PLAYERCLIP,
    );
    let sh_nonsolid = b.add_shader(
        "textures/urt/wood/crate_military",
        q3_surface::SURF_NONSOLID,
        q3_contents::CONTENTS_DETAIL,
    );
    let sh_arch = b.add_shader(
        "textures/urt/metal/walljump_panel",
        q3_surface::SURF_METALSTEPS,
        q3_contents::CONTENTS_SOLID,
    );
    let sh_mesh = b.add_shader("textures/urt/brick/industrial", 0, q3_contents::CONTENTS_SOLID);
    let sh_sky = b.add_shader("textures/skies/day", q3_surface::SURF_SKY, q3_contents::CONTENTS_SOLID);
    let sh_caulk = b.add_shader("textures/common/caulk", q3_surface::SURF_NODRAW, q3_contents::CONTENTS_SOLID);
    let sh_trigger = b.add_shader("textures/common/trigger", q3_surface::SURF_NODRAW, q3_contents::CONTENTS_TRIGGER);
    let sh_hint = b.add_shader("textures/common/hint", q3_surface::SURF_HINT, 0);
    let sh_skip = b.add_shader("textures/common/skip", q3_surface::SURF_SKIP, 0);

    // Model *0 brushes: 5 colliding brushes + 1 non-solid detail brush
    b.add_box_brush([-256.0, -256.0, -32.0], [256.0, 256.0, 0.0], sh_floor);
    b.add_wedge_ramp_plus_x([128.0, -64.0, 0.0], [256.0, 64.0, 64.0], sh_ramp);
    b.add_box_brush([-256.0, -64.0, 0.0], [-128.0, 64.0, 8.0], sh_slick);
    b.add_box_brush([256.0, -128.0, 0.0], [272.0, 128.0, 128.0], sh_clip);
    b.add_box_brush([112.0, 96.0, 0.0], [120.0, 144.0, 128.0], sh_ladder);
    b.add_box_brush([-64.0, 128.0, 0.0], [0.0, 192.0, 64.0], sh_nonsolid);

    let world_brush_count = b.brushes.len() as i32;

    // Trigger brushes for submodels *1, *2, *3
    let tp1_brush = b.add_box_brush([200.0, 180.0, 0.0], [256.0, 240.0, 96.0], sh_trigger);
    let tp2_brush = b.add_box_brush([-512.0, -512.0, -512.0], [512.0, 512.0, -256.0], sh_trigger);
    let hurt_brush = b.add_box_brush([-128.0, -256.0, -64.0], [128.0, -192.0, 0.0], sh_trigger);

    // Face 1 (Polygon): Floor top quad facing +Z (CCW order: (-256,-256), (256,-256), (256,256), (-256,256))
    b.add_quad_face(
        FACE_TYPE_POLYGON,
        sh_floor,
        [
            [-256.0, -256.0, 0.0],
            [256.0, -256.0, 0.0],
            [256.0, 256.0, 0.0],
            [-256.0, 256.0, 0.0],
        ],
        [0.0, 0.0, 1.0],
    );

    // Face 2 (Bezier Patch): 3×3 parabolic dome/arch over X=[0..128], Y=[0..128], center apex Z=128
    // At (u=0.5, v=0.5): B1(0.5)^2 = 0.25 -> Z(0.5, 0.5) = 0.25 * 128 + 0.5 * 64 = 64?
    // Set row 0 Z=0, row 1 Z=128 (mid), row 2 Z=0 along X -> quadratic curve Z(u) = 2*(1-u)*u * 128 -> Z(0.5) = 64.0!
    // Orient grid so dP/du = +X, dP/dv = +Y -> dP/du × dP/dv = +Z (upward front-face).
    let mut patch_3x3 = Vec::with_capacity(9);
    for row in 0..3 {
        let y = (row as f32) * 64.0;
        let v = (row as f32) * 0.5;
        for col in 0..3 {
            let x = (col as f32) * 64.0;
            let u = (col as f32) * 0.5;
            let z = if col == 1 { 128.0 } else { 0.0 };
            patch_3x3.push(BspVertex {
                xyz: [x, y, z],
                st: [u, v],
                lightmap: [0.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                color: [255, 255, 255, 255],
            });
        }
    }
    b.add_patch_face(sh_arch, 3, 3, &patch_3x3);

    // Face 3 (Mesh / Triangle Soup): brick wall quad at Y=-256 facing +Y (into the room)
    b.add_quad_face(
        FACE_TYPE_MESH,
        sh_mesh,
        [
            [128.0, -256.0, 0.0],
            [0.0, -256.0, 0.0],
            [0.0, -256.0, 128.0],
            [128.0, -256.0, 128.0],
        ],
        [0.0, 1.0, 0.0],
    );

    // Utility faces that MUST be skipped from render_meshes!
    for &util_shader in &[sh_clip, sh_ladder, sh_sky, sh_caulk, sh_trigger, sh_hint, sh_skip] {
        b.add_quad_face(
            FACE_TYPE_POLYGON,
            util_shader,
            [
                [0.0, 0.0, 200.0],
                [64.0, 0.0, 200.0],
                [64.0, 64.0, 200.0],
                [0.0, 64.0, 200.0],
            ],
            [0.0, 0.0, -1.0],
        );
    }

    let world_surface_count = b.faces.len() as i32;

    // Models *0..*3
    b.models.push(BspModel {
        mins: [-256.0, -256.0, -32.0],
        maxs: [272.0, 256.0, 200.0],
        first_surface: 0,
        num_surfaces: world_surface_count,
        first_brush: 0,
        num_brushes: world_brush_count,
    });
    b.models.push(BspModel {
        mins: [200.0, 180.0, 0.0],
        maxs: [256.0, 240.0, 96.0],
        first_surface: 0,
        num_surfaces: 0,
        first_brush: tp1_brush,
        num_brushes: 1,
    });
    b.models.push(BspModel {
        mins: [-512.0, -512.0, -512.0],
        maxs: [512.0, 512.0, -256.0],
        first_surface: 0,
        num_surfaces: 0,
        first_brush: tp2_brush,
        num_brushes: 1,
    });
    b.models.push(BspModel {
        mins: [-128.0, -256.0, -64.0],
        maxs: [128.0, -192.0, 0.0],
        first_surface: 0,
        num_surfaces: 0,
        first_brush: hurt_brush,
        num_brushes: 1,
    });

    b.lightmap_pages = 2;
    b.build()
}

fn build_synthetic_pk3(bsp_entry_name: &str, bsp_bytes: &[u8]) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buf);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip.start_file("scripts/synth.shader", opts).unwrap();
        zip.write_all(b"textures/urt/concrete/floor_grid {}\n")
            .unwrap();
        zip.start_file(bsp_entry_name, opts).unwrap();
        zip.write_all(bsp_bytes).unwrap();
        zip.finish().unwrap();
    }
    buf.into_inner()
}

#[test]
fn validates_ibsp_header_and_rejects_corrupt_inputs() {
    assert!(matches!(
        IbspFile::parse(&[0u8; 16]),
        Err(BspError::Truncated { .. })
    ));

    let mut bad_magic = build_synthetic_test_bsp();
    bad_magic[0..4].copy_from_slice(b"VBSP");
    assert_eq!(IbspFile::parse(&bad_magic).unwrap_err(), BspError::InvalidMagic(*b"VBSP"));

    let mut bad_ver = build_synthetic_test_bsp();
    bad_ver[4..8].copy_from_slice(&47i32.to_le_bytes());
    assert_eq!(IbspFile::parse(&bad_ver).unwrap_err(), BspError::UnsupportedVersion(47));

    let mut bad_lump = build_synthetic_test_bsp();
    // Corrupt Lump 2 offset way beyond file length.
    let lump2_pos = 8 + LUMP_PLANES * 8;
    bad_lump[lump2_pos..lump2_pos + 4].copy_from_slice(&999_999i32.to_le_bytes());
    assert!(matches!(
        IbspFile::parse(&bad_lump),
        Err(BspError::InvalidLumpRange { lump: LUMP_PLANES, .. })
    ));

    let mut unaligned = build_synthetic_test_bsp();
    // Corrupt Lump 2 length to 15 (not divisible by 16).
    unaligned[lump2_pos + 4..lump2_pos + 8].copy_from_slice(&15i32.to_le_bytes());
    assert!(matches!(
        IbspFile::parse(&unaligned),
        Err(BspError::UnalignedLump { lump: LUMP_PLANES, elem_size: 16, .. })
    ));
}

#[test]
fn parses_synthetic_ibsp_entities_brushes_patches_teleporters_and_bvh_traces() {
    let bsp_bytes = build_synthetic_test_bsp();
    let loaded = load_bsp_bytes(&bsp_bytes, "ut4_synth_test").expect("valid synthetic IBSP v46");

    assert_eq!(loaded.map_name, "ut4_synth_test");
    assert_eq!(
        loaded.worldspawn.get("message").map(String::as_str),
        Some("Synthetic UrT Jump Test")
    );
    assert_eq!(loaded.stats.lightmap_count, 2);

    // 1. Spawns
    assert_eq!(loaded.spawns.len(), 4);
    assert_eq!(loaded.spawn_pos, Vec3::new(0.0, 0.0, 28.0));
    assert!((loaded.spawn_yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
    assert!(loaded.spawns.iter().any(|s| s.classname == "info_player_deathmatch"
        && (s.yaw - std::f32::consts::PI).abs() < 1e-5));
    assert!(loaded.spawns.iter().any(|s| s.classname == "team_CTF_redspawn"));
    assert!(loaded.spawns.iter().any(|s| s.classname == "team_CTF_bluespawn"));

    // 2. Teleporters & trigger_hurt
    assert_eq!(loaded.teleporters.len(), 2);
    let tp1 = loaded
        .teleporters
        .iter()
        .find(|t| t.target == "stage_2_dest")
        .expect("stage_2_dest teleporter");
    assert_eq!(tp1.model_index, 1);
    assert_eq!(tp1.bounds.min, Vec3::new(200.0, 180.0, 0.0));
    assert_eq!(tp1.bounds.max, Vec3::new(256.0, 240.0, 96.0));
    assert_eq!(tp1.dest_pos, Vec3::new(512.0, 64.0, 128.0));
    assert!((tp1.dest_yaw - 45.0f32.to_radians()).abs() < 1e-5);

    let tp2 = loaded
        .teleporters
        .iter()
        .find(|t| t.target == "pit_recovery")
        .expect("pit_recovery teleporter");
    assert_eq!(tp2.model_index, 2);
    assert_eq!(tp2.dest_pos, Vec3::new(0.0, 0.0, 40.0));

    assert_eq!(loaded.hurt_triggers.len(), 1);
    assert_eq!(loaded.hurt_triggers[0].damage, 50);
    assert_eq!(loaded.hurt_triggers[0].bounds.min, Vec3::new(-128.0, -256.0, -64.0));

    // 3. Exact Collision Brushes (5 solid/playerclip brushes; 1 non-solid detail brush discarded)
    assert_eq!(loaded.stats.world_raw_brushes, 6);
    assert_eq!(loaded.collision_brushes.len(), 5);
    assert_eq!(loaded.stats.discarded_brushes, 1);

    // Verify 5-sided wedge ramp recovered exact tight AABB via triple-plane intersections + axial bevels.
    let ramp = loaded
        .collision_brushes
        .iter()
        .find(|b| matches!(b.render_shape, BrushRenderShape::Ramp { .. }))
        .expect("wedge ramp brush");
    assert_eq!(ramp.bounds.min, Vec3::new(128.0, -64.0, 0.0));
    assert_eq!(ramp.bounds.max, Vec3::new(256.0, 64.0, 64.0));
    assert_eq!(ramp.planes.len(), 7); // 5 original + 2 injected axial bevels (-X and +Z)

    // 4. Render Meshes: Polygon + Bezier Patch + Mesh kept; all 7 utility faces skipped!
    assert_eq!(loaded.stats.polygon_faces, 1);
    assert_eq!(loaded.stats.patch_faces, 1);
    assert_eq!(loaded.stats.mesh_faces, 1);
    assert_eq!(loaded.stats.skipped_utility_faces, 7);
    assert_eq!(loaded.render_meshes.len(), 3);

    // Verify Bezier patch tessellation (5×5 subdivisions -> 6×6 = 36 verts, 50 tris) & exact midpoint height Z=64 QU (2.0 m)
    let arch_mesh = loaded
        .render_meshes
        .iter()
        .find(|m| m.shader_name == "textures/urt/metal/walljump_panel")
        .expect("Bezier patch arch mesh");
    assert_eq!(arch_mesh.semantic_material_id, "metal/walljump_panel");
    assert_eq!(arch_mesh.positions.len() / 3, (DEFAULT_PATCH_SUBDIV + 1).pow(2));
    assert_eq!(arch_mesh.indices.len() / 3, DEFAULT_PATCH_SUBDIV * DEFAULT_PATCH_SUBDIV * 2);

    // Check peak Y (Sim Z -> Three Y) occurs near u=0.5 (subdiv=5 has u=0.4 and u=0.6: 2*0.4*0.6*128 = 61.44 QU = 1.92 m)
    let max_y = arch_mesh
        .positions
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| p[1])
        .fold(f32::NEG_INFINITY, f32::max);
    let expected_peak_y = 2.0 * 0.4 * 0.6 * 128.0 * QU_TO_METERS;
    assert!(
        (max_y - expected_peak_y).abs() < 1e-4,
        "expected Bezier peak Y={expected_peak_y}, got {max_y}"
    );

    // Verify exact midpoint with even subdivision (subdiv=4 hits u=0.5 -> Z=64 QU = 2.0 m exactly!)
    let ibsp = IbspFile::parse(&bsp_bytes).unwrap();
    let loaded_even = ibsp
        .compile("even", BspLoadOptions { patch_subdivisions: 4 })
        .unwrap();
    let arch_even = loaded_even
        .render_meshes
        .iter()
        .find(|m| m.shader_name == "textures/urt/metal/walljump_panel")
        .unwrap();
    let max_y_even = arch_even
        .positions
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| p[1])
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(
        (max_y_even - 2.0).abs() < 1e-4,
        "exact quadratic Bezier apex at u=0.5 must be 64 QU = 2.0 m, got {max_y_even}"
    );

    // Verify ALL render triangles across ALL 3 meshes have CCW winding matching vertex normals
    // and valid packed lightmap atlas UVs (`uv1`)!
    assert_eq!(loaded.shader_names.len(), 3);
    assert!(loaded.lightmap_atlas_width >= LIGHTMAP_TILE_SIZE as u32);
    assert!(loaded.lightmap_atlas_height >= LIGHTMAP_TILE_SIZE as u32);
    let png_bytes = decode_base64(&loaded.lightmap_atlas_png_b64).expect("valid base64 PNG");
    assert_eq!(&png_bytes[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);

    for mesh in &loaded.render_meshes {
        assert_eq!(mesh.positions.len(), mesh.normals.len());
        assert_eq!(mesh.positions.len() / 3 * 2, mesh.uvs.len());
        assert_eq!(mesh.positions.len() / 3 * 2, mesh.lightmap_uvs.len());
        assert!(mesh
            .lightmap_uvs
            .iter()
            .all(|&c| c.is_finite() && (0.0..=1.0).contains(&c)));
        for &[i0, i1, i2] in mesh.indices.as_chunks::<3>().0 {
            let p = |idx: u32| {
                let o = (idx as usize) * 3;
                Vec3::new(mesh.positions[o], mesh.positions[o + 1], mesh.positions[o + 2])
            };
            let n = |idx: u32| {
                let o = (idx as usize) * 3;
                Vec3::new(mesh.normals[o], mesh.normals[o + 1], mesh.normals[o + 2])
            };
            let p0 = p(i0);
            let p1 = p(i1);
            let p2 = p(i2);
            let geo_n = p1.sub(p0).cross(p2.sub(p0));
            let avg_n = n(i0).add(n(i1)).add(n(i2));
            assert!(
                geo_n.dot(avg_n) > 0.0,
                "CCW winding mismatch on shader {}",
                mesh.shader_name
            );
        }
    }

    // 5. Exact sim_core::CollisionWorld BVH Verification!
    let world = CollisionWorld::new(loaded.collision_brushes.clone());
    let cfg = PhysicsConfig::urt_authentic();
    let mins = cfg.hull_mins;
    let maxs = cfg.stand_hull_maxs;

    // 5a. Spawn stands cleanly above floor and traces down to Z = 24.0 (mins.z = -24.0).
    let floor_tr = world.box_trace(
        loaded.spawn_pos,
        Vec3::new(0.0, 0.0, -32.0),
        mins,
        maxs,
    );
    assert!(!floor_tr.start_solid);
    assert!(floor_tr.fraction < 1.0);
    assert!((floor_tr.end_pos.z - 24.0).abs() < 0.2);
    assert!((floor_tr.plane_normal.z - 1.0).abs() < 1e-4);
    assert_eq!(floor_tr.material_id, "concrete/floor_grid");

    // 5b. Trace down onto sloped ramp hits diagonal slope normal (-64, 0, 128).normalize()
    let ramp_tr = world.ray_trace(Vec3::new(192.0, 0.0, 100.0), Vec3::new(192.0, 0.0, -10.0));
    assert!(ramp_tr.fraction < 1.0);
    assert!((ramp_tr.end_pos.z - 32.0).abs() < 0.2);
    let expected_slope_n = Vec3::new(-64.0, 0.0, 128.0).normalize_or_zero();
    assert!((ramp_tr.plane_normal.dot(expected_slope_n) - 1.0).abs() < 1e-4);

    // 5c. Trace onto slick pad returns SURF_SLICK | SURF_NODAMAGE
    let slick_tr = world.ray_trace(Vec3::new(-192.0, 0.0, 50.0), Vec3::new(-192.0, 0.0, -10.0));
    assert!(slick_tr.fraction < 1.0);
    assert_eq!(slick_tr.surface_flags, surface_flags::SLICK | surface_flags::NO_DAMAGE);
    assert_eq!(slick_tr.material_id, "ice/slick_pad");

    // 5d. Trace into invisible playerclip wall stops player hull cleanly at X = 256 - 15 = 241
    let clip_tr = world.box_trace(
        Vec3::new(200.0, 0.0, 96.0),
        Vec3::new(300.0, 0.0, 96.0),
        mins,
        maxs,
    );
    assert!(clip_tr.fraction < 1.0);
    assert!((clip_tr.end_pos.x - 241.0).abs() < 0.2);
    assert!((clip_tr.plane_normal.x + 1.0).abs() < 1e-4);

    // 5e. Trace into ladder clip returns LADDER | NO_WALLJUMP
    let ladder_tr = world.ray_trace(Vec3::new(96.0, 120.0, 64.0), Vec3::new(140.0, 120.0, 64.0));
    assert!(ladder_tr.fraction < 1.0);
    assert_eq!(
        ladder_tr.surface_flags,
        surface_flags::LADDER | surface_flags::NO_WALLJUMP
    );
    assert_eq!(ladder_tr.material_id, "ladder/steel_rung");

    // 5f. Non-solid decorative brush does NOT block traces!
    let nonsolid_tr = world.ray_trace(Vec3::new(-32.0, 160.0, 100.0), Vec3::new(-32.0, 160.0, 10.0));
    assert_eq!(nonsolid_tr.fraction, 1.0);

    // 6. JSON round-trip check
    let json = serde_json::to_string(&loaded).expect("serialize LoadedBspMap");
    let decoded: LoadedBspMap = serde_json::from_str(&json).expect("deserialize LoadedBspMap");
    assert_eq!(decoded.collision_brushes.len(), loaded.collision_brushes.len());
    assert_eq!(decoded.render_meshes.len(), loaded.render_meshes.len());
    assert_eq!(decoded.teleporters, loaded.teleporters);
}

#[test]
fn loads_pk3_archive_from_memory_and_auto_detects_format() {
    let bsp_bytes = build_synthetic_test_bsp();
    let pk3_bytes = build_synthetic_pk3("maps/ut4_synth_jump.bsp", &bsp_bytes);

    let maps = list_pk3_maps(&pk3_bytes).expect("list pk3 maps");
    assert_eq!(maps, vec!["maps/ut4_synth_jump.bsp".to_string()]);

    let (stem, extracted) = extract_bsp_from_pk3(&pk3_bytes, Some("ut4_synth_jump")).unwrap();
    assert_eq!(stem, "ut4_synth_jump");
    assert_eq!(extracted, bsp_bytes);

    let from_pk3 = load_pk3_bytes(&pk3_bytes, None, BspLoadOptions::default()).unwrap();
    let from_auto = load_map_bytes(&pk3_bytes, "fallback", None).unwrap();
    let from_raw = load_map_bytes(&bsp_bytes, "ut4_synth_jump", None).unwrap();

    assert_eq!(from_pk3, from_auto);
    assert_eq!(from_pk3, from_raw);

    assert!(matches!(
        extract_bsp_from_pk3(&pk3_bytes, Some("nonexistent_map")),
        Err(BspError::MapNotFoundInPk3(_))
    ));

    // Empty ZIP with no maps/*.bsp -> NoBspInPk3
    let mut empty_zip = Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut empty_zip);
        w.start_file("readme.txt", SimpleFileOptions::default())
            .unwrap();
        w.write_all(b"no maps here").unwrap();
        w.finish().unwrap();
    }
    assert_eq!(
        list_pk3_maps(&empty_zip.into_inner()).unwrap().len(),
        0
    );
}

#[test]
fn packs_baked_lightmap_atlas_with_overbright_shift_inset_clamping_and_white_fallback() {
    // 1. Authentic Quake III overbright color shift preserves sunlit hue and rich interior contrast.
    assert_eq!(color_shift_lighting_rgb(0, 0, 0, LIGHTMAP_OVERBRIGHT_SHIFT), [0, 0, 0]);
    assert_eq!(color_shift_lighting_rgb(20, 18, 15, LIGHTMAP_OVERBRIGHT_SHIFT), [40, 36, 30]);
    assert_eq!(
        color_shift_lighting_rgb(200, 150, 100, LIGHTMAP_OVERBRIGHT_SHIFT),
        [255, 191, 127]
    );
    assert_eq!(
        color_shift_lighting_rgb(128, 128, 128, LIGHTMAP_OVERBRIGHT_SHIFT),
        [255, 255, 255]
    );

    // 2. Build 2 Lump 14 pages with distinct colors, reference only page 1 and vertex-lit (-1).
    let mut raw = vec![0u8; 2 * LIGHTMAP_BYTES];
    // Page 0: dark blue (unused, should NOT consume an atlas tile)
    for px in raw[0..LIGHTMAP_BYTES].chunks_exact_mut(3) {
        px.copy_from_slice(&[10, 20, 60]);
    }
    // Page 1: warm sunlight (200, 150, 100) -> overbright shifted to (255, 191, 127)
    for px in raw[LIGHTMAP_BYTES..2 * LIGHTMAP_BYTES].chunks_exact_mut(3) {
        px.copy_from_slice(&[200, 150, 100]);
    }

    let atlas = PackedLightmapAtlas::build(&raw, [1, -1, 1, 99]);
    // 1 used baked page + 1 white fallback tile = 2 tiles -> 2x1 grid = 256x128 PNG!
    assert_eq!(atlas.used_page_count, 1);
    assert_eq!(atlas.width, 256);
    assert_eq!(atlas.height, 128);
    assert_eq!(atlas.tile_for(0), None);
    assert_eq!(atlas.tile_for(1), Some((0, 0)));
    assert_eq!(atlas.white_tile(), (1, 0));

    // Verify valid PNG header, IHDR dimensions, and IEND trailer after base64 round-trip.
    let decoded = decode_base64(&atlas.png_b64).expect("decode lightmap PNG base64");
    assert_eq!(decoded, atlas.png_bytes);
    assert_eq!(&decoded[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    assert_eq!(&decoded[12..16], b"IHDR");
    let ihdr_w = u32::from_be_bytes([decoded[16], decoded[17], decoded[18], decoded[19]]);
    let ihdr_h = u32::from_be_bytes([decoded[20], decoded[21], decoded[22], decoded[23]]);
    assert_eq!((ihdr_w, ihdr_h), (256, 128));
    assert_eq!(decoded[24], 8); // 8-bit depth
    assert_eq!(decoded[25], 2); // RGB color type
    assert_eq!(&decoded[decoded.len() - 8..decoded.len() - 4], b"IEND");

    // 3. Verify 0.5px inset clamping prevents cross-tile seam bleeding at (0,0) and (1,1).
    let uv_min = atlas.map_uv(1, [0.0, 0.0]);
    let uv_max = atlas.map_uv(1, [1.0, 1.0]);
    assert!((uv_min[0] - HALF_TEXEL_INSET * 0.5).abs() < 1e-6);
    assert!((uv_min[1] - (1.0 - HALF_TEXEL_INSET)).abs() < 1e-6);
    assert!((uv_max[0] - (0.5 - HALF_TEXEL_INSET * 0.5)).abs() < 1e-6);
    assert!((uv_max[1] - HALF_TEXEL_INSET).abs() < 1e-6);

    // 4. Verify vertex-lit faces (`lm_index = -1`) sample dead-center of the white tile (col=1, row=0).
    let uv_white = atlas.map_uv(-1, [0.123, 0.987]);
    assert!((uv_white[0] - 0.75).abs() < 1e-6);
    assert!((uv_white[1] - 0.5).abs() < 1e-6);
}

#[test]
fn maps_official_urt_shaders_accurately_to_polyhaven_semantic_materials() {
    // ut4_abbey
    assert_eq!(
        map_shader_to_semantic_material("textures/abbey2/abbey2_fieldstone2_bright", 0x900000).0,
        "castle/ashlar_limestone"
    );
    assert_eq!(
        map_shader_to_semantic_material("textures/abbey2/cobble_bright", 0x900000).0,
        "castle/cobblestone"
    );
    assert_eq!(
        map_shader_to_semantic_material("textures/abbey2/abbey2_roof1", 0x1400000).0,
        "castle/terracotta_roof"
    );
    assert_eq!(
        map_shader_to_semantic_material("textures/abbey2/abbey2_hfx_wood2", 0x1b00000).0,
        "castle/oak_timber"
    );
    assert_eq!(
        map_shader_to_semantic_material("textures/urban_will2/will_marble_highres", 0x900000).0,
        "castle/marble_tile"
    );
    assert_eq!(
        map_shader_to_semantic_material("textures/tub/abbeywindow", 0x1d00000).0,
        "castle/stained_glass"
    );

    // ut4_casa
    assert_eq!(
        map_shader_to_semantic_material("textures/sweetnutz3/sn_wall29", 0x1700000).0,
        "plaster/mediterranean_stucco"
    );
    assert_eq!(
        map_shader_to_semantic_material("textures/sweetnutz/miles_sn_rooftile1", 0x1400000).0,
        "castle/terracotta_roof"
    );
    assert_eq!(
        map_shader_to_semantic_material("textures/sweetnutz/sn_wood2", 0x1a00000).0,
        "castle/oak_timber"
    );
    assert_eq!(
        map_shader_to_semantic_material("textures/liquids/clear_ripple1_q3dm1", 0x4000).0,
        "castle/water_basin"
    );

    // ut4_turnpike
    assert_eq!(
        map_shader_to_semantic_material("textures/ut_turnpike/ik_conc_dark", 0x800000).0,
        "concrete/urban_wall"
    );
    assert_eq!(
        map_shader_to_semantic_material("textures/ut_turnpike/will_road_asphalt", 0x800000).0,
        "asphalt/slide_lane"
    );
    assert_eq!(
        map_shader_to_semantic_material("textures/ut_turnpike/brick-med-tan", 0xc00000).0,
        "brick/industrial"
    );
    assert_eq!(
        map_shader_to_semantic_material("textures/ut_turnpike/ut_garage_door2", 0x500000).0,
        "metal/walljump_panel"
    );
    assert_eq!(
        map_shader_to_semantic_material("textures/ut_turnpike/fs_box7_front1", 0).0,
        "wood/crate_military"
    );

    // ut4_orbital_sl
    assert_eq!(
        map_shader_to_semantic_material("textures/esa_O/MetalBulkheads0008_2_S", 0).0,
        "metal/walljump_panel"
    );
    assert_eq!(
        map_shader_to_semantic_material("textures/codey1/steelpipe02_nonsolid", 0x4000).0,
        "metal/trim_dark"
    );
    assert_eq!(
        map_shader_to_semantic_material("textures/esa_O/glass_dark", 0x1d00c00).0,
        "glass/architectural"
    );
    assert_eq!(
        map_shader_to_semantic_material("textures/codey1/cafe_lino1", 0).0,
        "tile/ceramic_architectural"
    );

    // ut42_bstjumps_u2
    assert_eq!(
        map_shader_to_semantic_material("textures/bstjumps1_v1/icyfloor", 0x3).0,
        "ice/slick_pad"
    );
    assert_eq!(
        map_shader_to_semantic_material("textures/bstjumps1_v1/wall3_nofall", 0x1).0,
        "metal/walljump_panel"
    );
    assert_eq!(
        map_shader_to_semantic_material("textures/bstjumps1_sfx/block1_azt", 0x21).0,
        "sandstone/abbey_stone"
    );
    assert_eq!(
        map_shader_to_semantic_material("textures/bstjumps1_v1/trak2_warn2d", 0x1).0,
        "hazard/stripe"
    );
    assert_eq!(
        map_shader_to_semantic_material("textures/bstjumps1_sfx/lava_bright", 0xc10).0,
        "volcanic/magma_lava"
    );
}

#[test]
fn verifies_all_5_real_cached_official_and_jump_maps_when_present() {
    let cache_dir = Path::new("/Users/mf1022/.cache/urt-oracle/maps");
    let candidates = [
        ("ut4_abbey.bsp", 1500usize, 100usize, 10usize),
        ("ut4_casa.bsp", 3000usize, 20usize, 50usize),
        ("ut4_turnpike.bsp", 2000usize, 20usize, 20usize),
        ("ut4_orbital_sl.bsp", 1000usize, 100usize, 10usize),
        ("ut42_bstjumps_u2.pk3", 6000usize, 80usize, 80usize),
    ];

    for (filename, min_brushes, min_patches, min_lm_pages) in candidates {
        let path = cache_dir.join(filename);
        if !path.exists() {
            continue;
        }

        let loaded = load_map_file(&path, None)
            .unwrap_or_else(|e| panic!("failed to load real map {}: {e}", path.display()));

        assert!(
            loaded.collision_brushes.len() >= min_brushes,
            "{filename}: expected >= {min_brushes} collision brushes, got {}",
            loaded.collision_brushes.len()
        );
        assert!(
            loaded.stats.patch_faces >= min_patches,
            "{filename}: expected >= {min_patches} patch faces, got {}",
            loaded.stats.patch_faces
        );
        assert!(
            loaded.stats.lightmap_used_pages >= min_lm_pages,
            "{filename}: expected >= {min_lm_pages} used lightmap pages, got {}",
            loaded.stats.lightmap_used_pages
        );
        assert!(!loaded.spawns.is_empty(), "{filename}: no spawns");
        assert!(!loaded.render_meshes.is_empty(), "{filename}: no render meshes");
        assert!(
            !loaded.shader_names.is_empty(),
            "{filename}: shader_names must be exported"
        );

        // Validate packed PNG lightmap atlas decodes cleanly with matching IHDR dimensions.
        let png = decode_base64(&loaded.lightmap_atlas_png_b64)
            .unwrap_or_else(|e| panic!("{filename}: invalid base64 lightmap PNG: {e}"));
        assert_eq!(&png[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
        let ihdr_w = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
        let ihdr_h = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
        assert_eq!(ihdr_w, loaded.lightmap_atlas_width);
        assert_eq!(ihdr_h, loaded.lightmap_atlas_height);
        assert!(ihdr_w >= 128 && ihdr_h >= 128);

        // Validate every vertex attribute (position, normal, uv, lightmap_uv) is finite & in-bounds.
        for mesh in &loaded.render_meshes {
            let vcount = mesh.positions.len() / 3;
            assert_eq!(mesh.positions.len(), vcount * 3);
            assert_eq!(mesh.normals.len(), vcount * 3);
            assert_eq!(mesh.uvs.len(), vcount * 2);
            assert_eq!(mesh.lightmap_uvs.len(), vcount * 2);
            assert!(mesh.positions.iter().all(|v| v.is_finite()));
            assert!(mesh.normals.iter().all(|v| v.is_finite()));
            assert!(mesh.uvs.iter().all(|v| v.is_finite()));
            assert!(mesh
                .lightmap_uvs
                .iter()
                .all(|&v| v.is_finite() && (0.0..=1.0).contains(&v)));
            assert!(mesh.indices.iter().all(|&i| (i as usize) < vcount));
            assert!(
                loaded.shader_names.binary_search(&mesh.shader_name).is_ok(),
                "{filename}: shader '{}' missing from shader_names",
                mesh.shader_name
            );
        }

        // Validate real BVH collision world at spawn + 125 ticks of deterministic pmove!
        let arena = loaded.to_arena_definition();
        let world = CollisionWorld::new(arena.brushes);
        let cfg = PhysicsConfig::urt_authentic();

        let tr = world.box_trace(
            loaded.spawn_pos,
            Vec3::new(loaded.spawn_pos.x, loaded.spawn_pos.y, loaded.spawn_pos.z - 256.0),
            cfg.hull_mins,
            cfg.stand_hull_maxs,
        );
        assert!(!tr.start_solid, "{filename}: spawn started inside solid!");
        assert!(tr.fraction < 1.0, "{filename}: no floor beneath spawn!");
        assert!(
            tr.plane_normal.z >= cfg.min_walk_normal,
            "{filename}: floor beneath spawn not walkable (normal.z={})",
            tr.plane_normal.z
        );

        let mut player = PlayerState::spawn(loaded.spawn_pos, loaded.spawn_yaw, &cfg);
        let idle = PlayerInput {
            tick: 0,
            forward: 0.0,
            right: 0.0,
            yaw: loaded.spawn_yaw,
            pitch: 0.0,
            buttons: 0,
        };
        for t in 1..=125 {
            let mut input = idle;
            input.tick = t;
            pmove_step(&mut player, &input, &world, &cfg);
        }
        assert!(
            player.on_ground,
            "{filename}: player did not settle on solid ground after 125 ticks (z={:.2}, floor_z={:.2})!",
            player.pos.z,
            tr.end_pos.z
        );
    }
}

#[test]
fn verifies_real_cached_ut4_bstjumps_pk3_maps_when_present() {
    let cache_dir = Path::new("/Users/mf1022/.cache/urt-oracle/maps");
    let candidates = [
        ("ut4_bstjumps_b4.pk3", 5000usize, 70usize, 70usize),
        ("ut42_bstjumps_u2.pk3", 6000usize, 80usize, 75usize),
    ];

    for (filename, min_brushes, min_patches, min_teleporters) in candidates {
        let path = cache_dir.join(filename);
        if !path.exists() {
            continue;
        }

        let loaded = load_pk3_file(&path, None, BspLoadOptions::default())
            .unwrap_or_else(|e| panic!("failed to load real map {}: {e}", path.display()));

        assert!(loaded.collision_brushes.len() >= min_brushes);
        assert!(loaded.stats.patch_faces >= min_patches);
        assert!(loaded.teleporters.len() >= min_teleporters);
        assert!(!loaded.spawns.is_empty());
        assert!(!loaded.render_meshes.is_empty());

        // Validate every vertex attribute is finite and every triangle index is in-bounds.
        for mesh in &loaded.render_meshes {
            let vcount = mesh.positions.len() / 3;
            assert_eq!(mesh.positions.len(), vcount * 3);
            assert_eq!(mesh.normals.len(), vcount * 3);
            assert_eq!(mesh.uvs.len(), vcount * 2);
            assert!(mesh.positions.iter().all(|v| v.is_finite()));
            assert!(mesh.normals.iter().all(|v| v.is_finite()));
            assert!(mesh.uvs.iter().all(|v| v.is_finite()));
            assert!(mesh.indices.iter().all(|&i| (i as usize) < vcount));
        }

        // Validate real BVH collision world at spawn + 60 ticks of deterministic pmove!
        let arena = loaded.to_arena_definition();
        let world = CollisionWorld::new(arena.brushes);
        let cfg = PhysicsConfig::urt_authentic();

        let tr = world.box_trace(
            loaded.spawn_pos,
            Vec3::new(loaded.spawn_pos.x, loaded.spawn_pos.y, loaded.spawn_pos.z - 256.0),
            cfg.hull_mins,
            cfg.stand_hull_maxs,
        );
        assert!(!tr.start_solid, "{filename}: spawn started inside solid!");
        assert!(tr.fraction < 1.0, "{filename}: no floor beneath spawn!");
        assert!(
            tr.plane_normal.z >= cfg.min_walk_normal,
            "{filename}: floor beneath spawn not walkable (normal.z={})",
            tr.plane_normal.z
        );

        let mut player = PlayerState::spawn(loaded.spawn_pos, loaded.spawn_yaw, &cfg);
        let idle = PlayerInput {
            tick: 0,
            forward: 0.0,
            right: 0.0,
            yaw: loaded.spawn_yaw,
            pitch: 0.0,
            buttons: 0,
        };
        for t in 1..=125 {
            let mut input = idle;
            input.tick = t;
            pmove_step(&mut player, &input, &world, &cfg);
        }
        assert!(
            player.on_ground,
            "{filename}: player did not settle on solid ground after 125 ticks (z={:.2}, floor_z={:.2})!",
            player.pos.z,
            tr.end_pos.z
        );
    }
}

#[test]
fn welds_multi_subpatch_5x3_bezier_seam_without_cracks() {
    let mut b = SyntheticBspBuilder {
        entities: r#"{"classname" "worldspawn"}"#.to_string(),
        ..Default::default()
    };
    let sh = b.add_shader("textures/urt/concrete/platform_clean", 0, q3_contents::CONTENTS_SOLID);
    b.add_box_brush([-64.0, -64.0, -16.0], [64.0, 64.0, 0.0], sh);

    // 5×3 control grid = 2×1 adjacent 3×3 quadratic Bezier sub-patches sharing column 2.
    let mut ctrl = Vec::with_capacity(15);
    for row in 0..3 {
        let y = (row as f32) * 32.0;
        for col in 0..5 {
            let x = (col as f32) * 32.0;
            let z = if col == 1 || col == 3 { 32.0 } else { 0.0 };
            ctrl.push(BspVertex {
                xyz: [x, y, z],
                st: [col as f32 * 0.25, row as f32 * 0.5],
                lightmap: [0.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                color: [255, 255, 255, 255],
            });
        }
    }
    b.add_patch_face(sh, 5, 3, &ctrl);
    b.models.push(BspModel {
        mins: [-64.0, -64.0, -16.0],
        maxs: [128.0, 64.0, 32.0],
        first_surface: 0,
        num_surfaces: 1,
        first_brush: 0,
        num_brushes: 1,
    });

    let raw = b.build();
    let loaded = load_bsp_bytes(&raw, "multi_patch").unwrap();
    assert_eq!(loaded.render_meshes.len(), 1);
    let m = &loaded.render_meshes[0];
    // 2×1 subpatches at subdiv=5 -> welded (2*5 + 1) × (1*5 + 1) = 11 × 6 = 66 vertices, 2 * 10 * 5 = 100 triangles.
    assert_eq!(m.positions.len() / 3, 66);
    assert_eq!(m.indices.len() / 3, 100);
}

#[test]
fn extracts_liquid_volumes_push_triggers_and_exact_metric_uvs_from_synthetic_bsp() {
    let mut b = SyntheticBspBuilder {
        entities: r#"
{
"classname" "worldspawn"
}
{
"classname" "info_player_start"
"origin" "0 0 28"
}
{
"classname" "trigger_push"
"model" "*1"
"target" "push_apex"
}
{
"classname" "target_push"
"targetname" "push_apex"
"origin" "320 0 400"
}
"#
        .to_string(),
        ..Default::default()
    };

    let sh_floor = b.add_shader("textures/urt/concrete/floor_grid", 0, q3_contents::CONTENTS_SOLID);
    let sh_water = b.add_shader(
        "textures/bstjumps1_sfx/water",
        q3_surface::SURF_NONSOLID,
        q3_contents::CONTENTS_WATER | q3_contents::CONTENTS_TRANSLUCENT,
    );
    let sh_watercaulk = b.add_shader(
        "textures/bstjumps1_sfx/watercaulk",
        q3_surface::SURF_NODRAW | q3_surface::SURF_NONSOLID,
        q3_contents::CONTENTS_WATER | q3_contents::CONTENTS_TRANSLUCENT,
    );
    let sh_slime = b.add_shader(
        "textures/liquids/slime",
        q3_surface::SURF_NONSOLID,
        q3_contents::CONTENTS_SLIME,
    );
    let sh_lava = b.add_shader(
        "textures/bstjumps1_sfx/lava_bright",
        0xc10,
        q3_contents::CONTENTS_LAVA | q3_contents::CONTENTS_TRANSLUCENT,
    );
    let sh_trigger = b.add_shader(
        "textures/common/trigger",
        q3_surface::SURF_NODRAW,
        q3_contents::CONTENTS_TRIGGER,
    );

    // Model *0: 1 solid floor + 4 liquid brushes (water, watercaulk, slime, lava)
    b.add_box_brush([-256.0, -256.0, -32.0], [256.0, 256.0, 0.0], sh_floor);
    b.add_box_brush([0.0, -64.0, -128.0], [128.0, 64.0, 0.0], sh_water);
    b.add_box_brush([128.0, -64.0, -128.0], [256.0, 64.0, -32.0], sh_watercaulk);
    b.add_box_brush([-128.0, -64.0, -64.0], [0.0, 64.0, 0.0], sh_slime);
    b.add_box_brush([-256.0, -64.0, -64.0], [-128.0, 64.0, 0.0], sh_lava);
    let world_brush_count = b.brushes.len() as i32;

    // Model *1: trigger_push pad at X=[0..64], Y=[-32..32], Z=[0..16] -> centroid (32, 0, 8)
    let push_brush = b.add_box_brush([0.0, -32.0, 0.0], [64.0, 32.0, 16.0], sh_trigger);

    // 512×512 QU (= 16m × 16m) floor polygon with intentionally bogus ST=[0..1]
    b.add_quad_face(
        FACE_TYPE_POLYGON,
        sh_floor,
        [
            [-256.0, -256.0, 0.0],
            [256.0, -256.0, 0.0],
            [256.0, 256.0, 0.0],
            [-256.0, 256.0, 0.0],
        ],
        [0.0, 0.0, 1.0],
    );
    // Visible water surface face (MUST remain in render_meshes!)
    b.add_quad_face(
        FACE_TYPE_POLYGON,
        sh_water,
        [
            [0.0, -64.0, 0.0],
            [128.0, -64.0, 0.0],
            [128.0, 64.0, 0.0],
            [0.0, 64.0, 0.0],
        ],
        [0.0, 0.0, 1.0],
    );
    // Invisible watercaulk face (MUST be skipped from render_meshes while volume stays in liquid_volumes!)
    b.add_quad_face(
        FACE_TYPE_POLYGON,
        sh_watercaulk,
        [
            [128.0, -64.0, -32.0],
            [256.0, -64.0, -32.0],
            [256.0, 64.0, -32.0],
            [128.0, 64.0, -32.0],
        ],
        [0.0, 0.0, 1.0],
    );

    let world_surf_count = b.faces.len() as i32;
    b.models.push(BspModel {
        mins: [-256.0, -256.0, -128.0],
        maxs: [256.0, 256.0, 64.0],
        first_surface: 0,
        num_surfaces: world_surf_count,
        first_brush: 0,
        num_brushes: world_brush_count,
    });
    b.models.push(BspModel {
        mins: [0.0, -32.0, 0.0],
        maxs: [64.0, 32.0, 16.0],
        first_surface: 0,
        num_surfaces: 0,
        first_brush: push_brush,
        num_brushes: 1,
    });

    let loaded = load_bsp_bytes(&b.build(), "synth_liquid_push").unwrap();

    // 1. Liquid volumes: 2 Water (water + watercaulk), 1 Slime, 1 Lava
    assert_eq!(loaded.collision_brushes.len(), 1);
    assert_eq!(loaded.liquid_volumes.len(), 4);
    assert_eq!(loaded.stats.liquid_volume_count, 4);
    assert_eq!(
        loaded
            .liquid_volumes
            .iter()
            .filter(|v| v.kind == LiquidKind::Water)
            .count(),
        2
    );
    assert_eq!(
        loaded
            .liquid_volumes
            .iter()
            .filter(|v| v.kind == LiquidKind::Slime)
            .count(),
        1
    );
    assert_eq!(
        loaded
            .liquid_volumes
            .iter()
            .filter(|v| v.kind == LiquidKind::Lava)
            .count(),
        1
    );

    // Water surface kept in render_meshes; watercaulk excluded from render_meshes
    assert!(loaded
        .render_meshes
        .iter()
        .any(|m| m.shader_name == "textures/bstjumps1_sfx/water"));
    assert!(!loaded
        .render_meshes
        .iter()
        .any(|m| m.shader_name == "textures/bstjumps1_sfx/watercaulk"));

    // 2. Push trigger ballistic velocity check: centroid=(32,0,8) -> dest=(320,0,400), h=392, g=800
    assert_eq!(loaded.push_triggers.len(), 1);
    let pt = &loaded.push_triggers[0];
    let expected_t = (392.0_f32 / 400.0).sqrt();
    let expected_vx = (320.0 - 32.0) / expected_t;
    let expected_vz = expected_t * 800.0;
    assert!((pt.launch_vel.x - expected_vx).abs() < 1e-2);
    assert!((pt.launch_vel.z - expected_vz).abs() < 1e-2);

    // 3. True 1:1 physical metric UVs on 512×512 QU (= 16.0m × 16.0m) floor polygon
    let floor_mesh = loaded
        .render_meshes
        .iter()
        .find(|m| m.shader_name == "textures/urt/concrete/floor_grid")
        .unwrap();
    let mut min_u = f32::INFINITY;
    let mut max_u = f32::NEG_INFINITY;
    let mut min_v = f32::INFINITY;
    let mut max_v = f32::NEG_INFINITY;
    for &[u, v] in floor_mesh.uvs.as_chunks::<2>().0 {
        min_u = min_u.min(u);
        max_u = max_u.max(u);
        min_v = min_v.min(v);
        max_v = max_v.max(v);
    }
    assert!(
        ((max_u - min_u) - 16.0).abs() < 1e-4 && ((max_v - min_v) - 16.0).abs() < 1e-4,
        "16m×16m floor must span exact 16.0×16.0 metric UV units, got {:.3}×{:.3}",
        max_u - min_u,
        max_v - min_v
    );
}

#[test]
fn verifies_bstjumps_liquid_volumes_push_triggers_metric_uvs_and_water_tunnel_traversal() {
    let cache_dir = Path::new("/Users/mf1022/.cache/urt-oracle/maps");
    let bst_path = cache_dir.join("ut42_bstjumps_u2.pk3");
    if !bst_path.exists() {
        return;
    }

    let loaded = load_pk3_file(&bst_path, None, BspLoadOptions::default())
        .expect("load ut42_bstjumps_u2.pk3");

    // 1. Exact BST Jumps liquid & push trigger counts
    let water_count = loaded
        .liquid_volumes
        .iter()
        .filter(|v| v.kind == LiquidKind::Water)
        .count();
    let lava_count = loaded
        .liquid_volumes
        .iter()
        .filter(|v| v.kind == LiquidKind::Lava)
        .count();
    assert_eq!(water_count, 13, "ut42_bstjumps_u2 must extract all 13 water volumes");
    assert_eq!(lava_count, 75, "ut42_bstjumps_u2 must extract all 75 lava volumes");
    assert_eq!(
        loaded.push_triggers.len(),
        2,
        "ut42_bstjumps_u2 must extract both trigger_push jump-pads"
    );
    for pt in &loaded.push_triggers {
        assert!(
            pt.launch_vel.z > 1000.0,
            "BST jump-pad '{}' must launch sharply upward, got {:?}",
            pt.target,
            pt.launch_vel
        );
    }

    // Water surface visible in render_meshes; watercaulk excluded from render_meshes but in liquid_volumes
    assert!(loaded
        .render_meshes
        .iter()
        .any(|m| m.shader_name == "textures/bstjumps1_sfx/water"));
    assert!(!loaded
        .render_meshes
        .iter()
        .any(|m| m.shader_name == "textures/bstjumps1_sfx/watercaulk"));
    assert!(loaded
        .liquid_volumes
        .iter()
        .any(|v| v.shader_name == "textures/bstjumps1_sfx/watercaulk"));

    // 2. Verify true 1:1 physical metric UV density across render triangles (median dUV/dMeters ~ 1.0)
    let mut uv_per_meter_samples = Vec::new();
    for mesh in &loaded.render_meshes {
        for &[i0, i1, _i2] in mesh.indices.as_chunks::<3>().0.iter().step_by(7) {
            let p0 = [
                mesh.positions[i0 as usize * 3],
                mesh.positions[i0 as usize * 3 + 1],
                mesh.positions[i0 as usize * 3 + 2],
            ];
            let p1 = [
                mesh.positions[i1 as usize * 3],
                mesh.positions[i1 as usize * 3 + 1],
                mesh.positions[i1 as usize * 3 + 2],
            ];
            let dm = ((p1[0] - p0[0]).powi(2) + (p1[1] - p0[1]).powi(2) + (p1[2] - p0[2]).powi(2))
                .sqrt();
            let u0 = mesh.uvs[i0 as usize * 2];
            let v0 = mesh.uvs[i0 as usize * 2 + 1];
            let u1 = mesh.uvs[i1 as usize * 2];
            let v1 = mesh.uvs[i1 as usize * 2 + 1];
            let duv = ((u1 - u0).powi(2) + (v1 - v0).powi(2)).sqrt();
            if dm > 0.25 && duv > 1e-4 {
                uv_per_meter_samples.push(duv / dm);
            }
        }
    }
    uv_per_meter_samples.sort_by(|a, b| a.total_cmp(b));
    let median_uv_per_m = uv_per_meter_samples[uv_per_meter_samples.len() / 2];
    assert!(
        (median_uv_per_m - 1.0).abs() < 0.05,
        "expected true 1:1 physical metric UVs (median dUV/dMeter ~ 1.0), got {median_uv_per_m:.4}"
    );

    // 3. End-to-end simulation of BST Jumps start water tank & underwater tunnel!
    //    Shaft 1 (brush 5831 water): X=[1984..2168], Y=[-256..128], Z=[-1088..-720]
    //    Tunnel  (brush 5832 watercaulk): X=[2168..3136], Y=[-176..48], Z=[-1072..-848]
    //    Shaft 2 (brush 5830 water): X=[3136..3320], Y=[-256..128], Z=[-1088..-720]
    //    Exit deck: X>=3320, Z=-720!
    let sim_liquids: Vec<LiquidVolume> = loaded
        .liquid_volumes
        .iter()
        .map(|lv| LiquidVolume {
            kind: lv.kind,
            bounds: lv.bounds,
            planes: lv.planes.clone(),
        })
        .collect();
    let world = CollisionWorld::with_liquids(loaded.collision_brushes.clone(), sim_liquids);
    let cfg = PhysicsConfig::urt_authentic();

    // Drop into Shaft 1 from above water (Z = -600 into water surface at Z = -720)
    let mut player = PlayerState::spawn(Vec3::new(2076.0, -64.0, -600.0), 0.0, &cfg);
    player.vel = Vec3::new(0.0, 0.0, -500.0);

    // Phase 1: Drop into water & dive down to tunnel centerline Z = -960 (Crouch)
    for tick in 1..=350 {
        let btns = if player.pos.z > -955.0 {
            buttons::CROUCH
        } else {
            0
        };
        pmove_step(
            &mut player,
            &PlayerInput {
                tick,
                yaw: 0.0,
                buttons: btns,
                ..Default::default()
            },
            &world,
            &cfg,
        );
        if player.pos.z <= -950.0 {
            break;
        }
    }
    assert_eq!(player.health, 100.0, "dropping into BST Shaft 1 must deal 0 fall damage");
    assert_eq!(player.water_level, 3, "player must be fully submerged in BST Shaft 1");
    assert!(
        player.pos.z <= -940.0 && player.pos.z >= -1060.0,
        "player should reach tunnel depth, z={:.1}",
        player.pos.z
    );

    // Phase 2: Swim forward (+X) all the way through the octagonal watercaulk tunnel (X=2168..3136) into Shaft 2!
    let mut saw_mid_tunnel_submerged = false;
    for tick in 351..=2200 {
        // Hold steady depth near Z = -960 while swimming +X
        let pitch = if player.pos.z < -975.0 {
            0.20
        } else if player.pos.z > -945.0 {
            -0.20
        } else {
            0.0
        };
        pmove_step(
            &mut player,
            &PlayerInput {
                tick,
                forward: 1.0,
                yaw: 0.0,
                pitch,
                ..Default::default()
            },
            &world,
            &cfg,
        );
        if player.pos.x > 2500.0 && player.pos.x < 2800.0 && player.water_level == 3 {
            saw_mid_tunnel_submerged = true;
        }
        if player.pos.x > 3220.0 {
            break;
        }
    }
    assert!(
        saw_mid_tunnel_submerged,
        "watercaulk tunnel (brush 5832) must keep player submerged (water_level=3) mid-tunnel"
    );
    assert!(
        player.pos.x > 3200.0,
        "player must swim all the way through BST tunnel into Shaft 2 (X>3200), got x={:.1}",
        player.pos.x
    );

    // Phase 3: Swim straight up Shaft 2 (Space + W toward +X exit lip at X=3320, Z=-720) and surface onto exit deck!
    let mut exited_onto_deck = false;
    for tick in 2201..=3200 {
        pmove_step(
            &mut player,
            &PlayerInput {
                tick,
                forward: 1.0,
                yaw: 0.0,
                buttons: buttons::JUMP,
                ..Default::default()
            },
            &world,
            &cfg,
        );
        if player.pos.x > 3330.0 && player.pos.z >= -700.0 && player.water_level == 0 {
            exited_onto_deck = true;
            break;
        }
    }
    assert!(
        exited_onto_deck,
        "player must swim up BST Shaft 2 and water-jump cleanly onto Z=-720 exit deck, pos={:?} vel={:?} wl={}",
        player.pos,
        player.vel,
        player.water_level
    );

    // 4. Also verify ut4_abbey & ut4_casa water fountain volumes!
    let abbey_path = cache_dir.join("ut4_abbey.bsp");
    if abbey_path.exists() {
        let abbey = load_map_file(&abbey_path, None).expect("load ut4_abbey.bsp");
        assert_eq!(
            abbey
                .liquid_volumes
                .iter()
                .filter(|v| v.kind == LiquidKind::Water)
                .count(),
            1,
            "ut4_abbey must extract 1 water fountain volume"
        );
    }
    let casa_path = cache_dir.join("ut4_casa.bsp");
    if casa_path.exists() {
        let casa = load_map_file(&casa_path, None).expect("load ut4_casa.bsp");
        assert_eq!(
            casa.liquid_volumes
                .iter()
                .filter(|v| v.kind == LiquidKind::Water)
                .count(),
            4,
            "ut4_casa must extract all 4 water fountain volumes"
        );
    }
}
