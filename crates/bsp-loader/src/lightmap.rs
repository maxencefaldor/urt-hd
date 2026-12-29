use std::collections::{BTreeSet, HashMap};
use std::io::{Cursor, Read, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Width and height in texels of each Quake III / Urban Terror IBSP v46 lightmap page.
pub const LIGHTMAP_TILE_SIZE: usize = 128;
/// Raw byte size of a single Lump 14 RGB lightmap page (`128 * 128 * 3`).
pub const LIGHTMAP_PAGE_BYTES: usize = LIGHTMAP_TILE_SIZE * LIGHTMAP_TILE_SIZE * 3;
/// Authentic Quake III overbright left-shift (`shift = 1` -> `2x` with hue-preserving normalization).
pub const LIGHTMAP_OVERBRIGHT_SHIFT: u32 = 1;
/// Exact `0.5px` inset in normalized `[0, 1]` tile UV coordinates (`0.5 / 128.0`) to prevent
/// bilinear filtering from bleeding across adjacent packed atlas tiles.
pub const HALF_TEXEL_INSET: f32 = 0.5 / (LIGHTMAP_TILE_SIZE as f32);

const PNG_SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
const BASE64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Applies authentic Quake III / Urban Terror `R_ColorShiftLightingBytes` overbright scaling.
///
/// Shifts raw Lump 14 RGB channels up by `1 << shift` and normalizes by the peak channel
/// whenever any channel exceeds 255, keeping sunlit walls luminous and hue-accurate while
/// preserving rich contrast inside shadowed interiors.
#[inline]
pub fn color_shift_lighting_rgb(r: u8, g: u8, b: u8, shift: u32) -> [u8; 3] {
    let mut rr = (r as u32) << shift;
    let mut gg = (g as u32) << shift;
    let mut bb = (b as u32) << shift;

    if (rr | gg | bb) > 255 {
        let max_c = rr.max(gg).max(bb);
        rr = (rr * 255) / max_c;
        gg = (gg * 255) / max_c;
        bb = (bb * 255) / max_c;
    }

    [rr as u8, gg as u8, bb as u8]
}

/// Packed single-image lightmap atlas built from Lump 14 (`128×128×3` RGB pages) plus one
/// dedicated `[255, 255, 255]` white fallback tile for vertex-lit faces (`lightmap_num < 0`).
#[derive(Clone, Debug)]
pub struct PackedLightmapAtlas {
    pub width: u32,
    pub height: u32,
    pub grid_cols: usize,
    pub grid_rows: usize,
    /// Number of real Lump 14 pages packed into this atlas (excluding the white fallback tile).
    pub used_page_count: usize,
    tile_coords: HashMap<i32, (usize, usize)>,
    white_tile: (usize, usize),
    pub png_bytes: Vec<u8>,
    pub png_b64: String,
}

impl PackedLightmapAtlas {
    /// Packs all referenced valid Lump 14 lightmap pages plus a white fallback tile into a
    /// single grid-aligned RGB PNG atlas (standard top-down PNG layout).
    pub fn build(raw_lightmaps: &[u8], referenced_lightmap_nums: impl IntoIterator<Item = i32>) -> Self {
        let total_pages = raw_lightmaps.len() / LIGHTMAP_PAGE_BYTES;

        let mut used_pages = BTreeSet::new();
        for lm_num in referenced_lightmap_nums {
            if lm_num >= 0 && (lm_num as usize) < total_pages {
                used_pages.insert(lm_num);
            }
        }
        let used_list: Vec<i32> = used_pages.into_iter().collect();
        let used_page_count = used_list.len();

        // Always reserve 1 dedicated white [255, 255, 255] tile for vertex-lit faces (lm_num < 0).
        let total_tiles = used_page_count + 1;
        let grid_cols = (total_tiles as f64).sqrt().ceil().max(1.0) as usize;
        let grid_rows = total_tiles.div_ceil(grid_cols).max(1);

        let width_usize = grid_cols * LIGHTMAP_TILE_SIZE;
        let height_usize = grid_rows * LIGHTMAP_TILE_SIZE;
        let width = width_usize as u32;
        let height = height_usize as u32;

        let mut rgb = vec![0u8; width_usize * height_usize * 3];
        let mut tile_coords = HashMap::with_capacity(used_page_count);

        for (slot_idx, &lm_idx) in used_list.iter().enumerate() {
            let col = slot_idx % grid_cols;
            let row = slot_idx / grid_cols;
            tile_coords.insert(lm_idx, (col, row));

            let page_base = (lm_idx as usize) * LIGHTMAP_PAGE_BYTES;
            let page = &raw_lightmaps[page_base..page_base + LIGHTMAP_PAGE_BYTES];

            for ly in 0..LIGHTMAP_TILE_SIZE {
                let dst_y = row * LIGHTMAP_TILE_SIZE + ly;
                let dst_row_off = (dst_y * width_usize + col * LIGHTMAP_TILE_SIZE) * 3;
                let src_row_off = ly * LIGHTMAP_TILE_SIZE * 3;

                for lx in 0..LIGHTMAP_TILE_SIZE {
                    let s = src_row_off + lx * 3;
                    let d = dst_row_off + lx * 3;
                    let shifted = color_shift_lighting_rgb(
                        page[s],
                        page[s + 1],
                        page[s + 2],
                        LIGHTMAP_OVERBRIGHT_SHIFT,
                    );
                    rgb[d] = shifted[0];
                    rgb[d + 1] = shifted[1];
                    rgb[d + 2] = shifted[2];
                }
            }
        }

        // Fill dedicated white [255, 255, 255] tile at slot `used_page_count`.
        let white_slot = used_page_count;
        let white_col = white_slot % grid_cols;
        let white_row = white_slot / grid_cols;
        for ly in 0..LIGHTMAP_TILE_SIZE {
            let dst_y = white_row * LIGHTMAP_TILE_SIZE + ly;
            let dst_row_off = (dst_y * width_usize + white_col * LIGHTMAP_TILE_SIZE) * 3;
            rgb[dst_row_off..dst_row_off + LIGHTMAP_TILE_SIZE * 3].fill(255);
        }

        let png_bytes = encode_rgb_png(&rgb, width, height);
        let png_b64 = encode_base64(&png_bytes);

        Self {
            width,
            height,
            grid_cols,
            grid_rows,
            used_page_count,
            tile_coords,
            white_tile: (white_col, white_row),
            png_bytes,
            png_b64,
        }
    }

    /// Returns the `(col, row)` grid coordinates of a packed Lump 14 lightmap page, if present.
    #[inline]
    pub fn tile_for(&self, lightmap_num: i32) -> Option<(usize, usize)> {
        self.tile_coords.get(&lightmap_num).copied()
    }

    /// Returns the `(col, row)` grid coordinates of the dedicated white `[255, 255, 255]` fallback tile.
    #[inline]
    pub fn white_tile(&self) -> (usize, usize) {
        self.white_tile
    }

    /// Maps a Quake III vertex lightmap UV `(lu, lv)` for `lightmap_num` into packed atlas UV space.
    ///
    /// Uses standard Three.js `Texture` (`flipY = true`) coordinates where `u ∈ [0, 1]` runs
    /// left-to-right and `v ∈ [0, 1]` runs bottom-to-top (`v = 1.0 - png_y / height`).
    /// Local tile UVs are clamped to `[0.5/128, 127.5/128]` to eliminate cross-tile bleeding.
    /// Faces with `lightmap_num < 0` (or invalid indices) sample the center of the white fallback tile.
    #[inline]
    pub fn map_uv(&self, lightmap_num: i32, lm_uv: [f32; 2]) -> [f32; 2] {
        let (col, row, lu, lv) = if let Some(&(c, r)) = self.tile_coords.get(&lightmap_num) {
            let u_in = if lm_uv[0].is_finite() { lm_uv[0] } else { 0.5 };
            let v_in = if lm_uv[1].is_finite() { lm_uv[1] } else { 0.5 };
            (
                c,
                r,
                u_in.clamp(HALF_TEXEL_INSET, 1.0 - HALF_TEXEL_INSET),
                v_in.clamp(HALF_TEXEL_INSET, 1.0 - HALF_TEXEL_INSET),
            )
        } else {
            (self.white_tile.0, self.white_tile.1, 0.5, 0.5)
        };

        let tile = LIGHTMAP_TILE_SIZE as f32;
        let px_x = (col as f32 + lu) * tile;
        let px_y = (row as f32 + lv) * tile;
        let u = px_x / (self.width as f32);
        let v = 1.0 - px_y / (self.height as f32);
        [u, v]
    }
}

/// Encodes a tightly packed 8-bit RGB pixel buffer (`width * height * 3` bytes, top-down)
/// into a standard RFC 2083 PNG using Paeth scanline filtering and DEFLATE compression.
pub fn encode_rgb_png(rgb: &[u8], width: u32, height: u32) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let stride = w * 3;
    assert_eq!(rgb.len(), stride * h, "RGB buffer size must match width * height * 3");

    // Apply PNG Filter Type 4 (Paeth) per scanline for tight compression on smooth lightmap gradients.
    let mut filtered = Vec::with_capacity((stride + 1) * h);
    for y in 0..h {
        filtered.push(4u8); // Paeth filter
        let cur = &rgb[y * stride..(y + 1) * stride];
        let prev = if y > 0 {
            Some(&rgb[(y - 1) * stride..y * stride])
        } else {
            None
        };
        for x in 0..stride {
            let a = if x >= 3 { cur[x - 3] } else { 0 };
            let b = prev.map_or(0, |p| p[x]);
            let c = if x >= 3 {
                prev.map_or(0, |p| p[x - 3])
            } else {
                0
            };
            filtered.push(cur[x].wrapping_sub(paeth_predictor(a, b, c)));
        }
    }

    let zlib_stream = compress_zlib(&filtered);

    let mut png = Vec::with_capacity(64 + zlib_stream.len());
    png.extend_from_slice(&PNG_SIGNATURE);

    // IHDR chunk (13 bytes): width, height, bit_depth=8, color_type=2 (RGB), compression=0, filter=0, interlace=0
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8;
    ihdr[9] = 2;
    ihdr[10] = 0;
    ihdr[11] = 0;
    ihdr[12] = 0;
    write_png_chunk(&mut png, *b"IHDR", &ihdr);

    // IDAT chunk
    write_png_chunk(&mut png, *b"IDAT", &zlib_stream);

    // IEND chunk
    write_png_chunk(&mut png, *b"IEND", &[]);

    png
}

#[inline]
fn paeth_predictor(a: u8, b: u8, c: u8) -> u8 {
    let a = a as i32;
    let b = b as i32;
    let c = c as i32;
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

/// Produces a standard RFC 1950 zlib stream (`0x78 0x9C` + raw RFC 1951 DEFLATE + Adler-32)
/// using our existing `zip` crate's pure-Rust DEFLATE encoder (zero extra dependencies, WASM-safe).
fn compress_zlib(data: &[u8]) -> Vec<u8> {
    let mut zip_buf = Cursor::new(Vec::with_capacity(data.len() / 2 + 128));
    {
        let mut zw = ZipWriter::new(&mut zip_buf);
        let opts = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(6));
        zw.start_file("lm", opts)
            .expect("in-memory zip start_file failed");
        zw.write_all(data).expect("in-memory zip write failed");
        zw.finish().expect("in-memory zip finish failed");
    }

    let zip_bytes = zip_buf.into_inner();
    let mut archive = ZipArchive::new(Cursor::new(zip_bytes)).expect("in-memory zip open failed");
    let mut raw_entry = archive.by_index_raw(0).expect("in-memory zip raw entry failed");

    let mut zlib_out = Vec::with_capacity(raw_entry.compressed_size() as usize + 6);
    // RFC 1950 header: CMF=0x78 (DEFLATE, 32K window), FLG=0x9C (default compression, valid FCHECK: 0x789C % 31 == 0)
    zlib_out.push(0x78);
    zlib_out.push(0x9C);
    raw_entry
        .read_to_end(&mut zlib_out)
        .expect("in-memory zip raw read failed");
    zlib_out.extend_from_slice(&adler32(data).to_be_bytes());
    zlib_out
}

fn write_png_chunk(out: &mut Vec<u8>, chunk_type: [u8; 4], payload: &[u8]) {
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&chunk_type);
    out.extend_from_slice(payload);
    let crc = crc32_ieee(&chunk_type, payload);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn adler32(data: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65521;
    let mut s1: u32 = 1;
    let mut s2: u32 = 0;
    // Process in chunks of 5552 bytes before modulo to avoid overflow while staying fast.
    for chunk in data.chunks(5552) {
        for &b in chunk {
            s1 += b as u32;
            s2 += s1;
        }
        s1 %= MOD_ADLER;
        s2 %= MOD_ADLER;
    }
    (s2 << 16) | s1
}

fn crc32_ieee(prefix: &[u8], payload: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in prefix.iter().chain(payload.iter()) {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320u32 & mask);
        }
    }
    !crc
}

/// Standard RFC 4648 Base64 encoder (with `=` padding).
pub fn encode_base64(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let chunks = input.chunks_exact(3);
    let rem = chunks.remainder();

    for c in chunks {
        let n = ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | (c[2] as u32);
        out.push(BASE64_TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(BASE64_TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(BASE64_TABLE[((n >> 6) & 0x3F) as usize] as char);
        out.push(BASE64_TABLE[(n & 0x3F) as usize] as char);
    }

    match rem.len() {
        1 => {
            let n = (rem[0] as u32) << 16;
            out.push(BASE64_TABLE[((n >> 18) & 0x3F) as usize] as char);
            out.push(BASE64_TABLE[((n >> 12) & 0x3F) as usize] as char);
            out.push('=');
            out.push('=');
        }
        2 => {
            let n = ((rem[0] as u32) << 16) | ((rem[1] as u32) << 8);
            out.push(BASE64_TABLE[((n >> 18) & 0x3F) as usize] as char);
            out.push(BASE64_TABLE[((n >> 12) & 0x3F) as usize] as char);
            out.push(BASE64_TABLE[((n >> 6) & 0x3F) as usize] as char);
            out.push('=');
        }
        _ => {}
    }

    out
}

/// Standard RFC 4648 Base64 decoder (useful for round-trip validation & tests).
pub fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let bytes: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if !bytes.len().is_multiple_of(4) {
        return Err(format!("invalid base64 length {}", bytes.len()));
    }
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for chunk in bytes.chunks_exact(4) {
        let mut vals = [0u8; 4];
        let mut pad = 0usize;
        for (i, &b) in chunk.iter().enumerate() {
            if b == b'=' {
                pad += 1;
                vals[i] = 0;
            } else {
                vals[i] = match b {
                    b'A'..=b'Z' => b - b'A',
                    b'a'..=b'z' => b - b'a' + 26,
                    b'0'..=b'9' => b - b'0' + 52,
                    b'+' => 62,
                    b'/' => 63,
                    _ => return Err(format!("invalid base64 byte 0x{b:02x}")),
                };
            }
        }
        let n = ((vals[0] as u32) << 18)
            | ((vals[1] as u32) << 12)
            | ((vals[2] as u32) << 6)
            | (vals[3] as u32);
        out.push(((n >> 16) & 0xFF) as u8);
        if pad < 2 {
            out.push(((n >> 8) & 0xFF) as u8);
        }
        if pad < 1 {
            out.push((n & 0xFF) as u8);
        }
    }
    Ok(out)
}
