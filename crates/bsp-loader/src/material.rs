use crate::ibsp::q3_surface;
use sim_core::surface_flags;

/// Returns `true` if a BSP face with this shader & Q3 `surface_flags` is an invisible
/// utility/tool surface that should be excluded from rendered triangle meshes (while
/// retaining any collision brushes that reference it).
pub fn is_invisible_render_shader(shader_name: &str, q3_surf_flags: u32) -> bool {
    const INVISIBLE_FLAGS: u32 = q3_surface::SURF_NODRAW
        | q3_surface::SURF_SKY
        | q3_surface::SURF_HINT
        | q3_surface::SURF_SKIP;

    if (q3_surf_flags & INVISIBLE_FLAGS) != 0 {
        return true;
    }

    let lower = shader_name.trim().to_ascii_lowercase();
    if lower.is_empty() || lower == "noshader" {
        return true;
    }

    let stripped = lower.strip_prefix("textures/").unwrap_or(&lower);
    if stripped.starts_with("skies/") || stripped.starts_with("sky/") {
        return true;
    }

    // Strip optional `:q3map` compiler suffix on shader names (common in UrT maps).
    let base = stripped.split(':').next().unwrap_or(stripped);
    let leaf = base.rsplit('/').next().unwrap_or(base);

    if matches!(
        leaf,
        "caulk"
            | "clip"
            | "playerclip"
            | "weapclip"
            | "weaponclip"
            | "full_clip"
            | "fullclip"
            | "missileclip"
            | "botclip"
            | "monsterclip"
            | "metalclip"
            | "woodclip"
            | "ladderclip"
            | "slickcaulk"
            | "lavacaulk"
            | "watercaulk"
            | "hollowcaulk"
            | "trigger"
            | "nodraw"
            | "nodrawnonsolid"
            | "hint"
            | "hintskip"
            | "skip"
            | "origin"
            | "areaportal"
            | "clusterportal"
            | "donotenter"
            | "cushion"
            | "slick"
            | "ladder"
            | "null"
            | "portal"
            | "antiportal"
            | "lightgrid"
    ) {
        return true;
    }

    if base.starts_with("common/")
        && (leaf.contains("clip")
            || leaf.contains("caulk")
            || leaf.contains("trigger")
            || leaf.contains("nodraw")
            || leaf.contains("hint")
            || leaf.contains("skip"))
    {
        return true;
    }

    leaf.ends_with("caulk") || leaf.ends_with("clip") || leaf.contains("nodraw")
}

/// Returns `true` if a shader is a non-visual compiler/tool texture (used when choosing
/// the representative visual material of a brush from its sides).
pub fn is_tool_shader(shader_name: &str, q3_surf_flags: u32) -> bool {
    is_invisible_render_shader(shader_name, q3_surf_flags)
}

/// Converts Quake III `surface_flags` and shader name hints into `sim_core::surface_flags`.
pub fn q3_flags_to_sim_flags(shader_name: &str, q3_surf_flags: u32) -> u32 {
    let lower = shader_name.trim().to_ascii_lowercase();
    let stripped = lower.strip_prefix("textures/").unwrap_or(&lower);
    let base = stripped.split(':').next().unwrap_or(stripped);
    let leaf = base.rsplit('/').next().unwrap_or(base);

    let mut out = surface_flags::NONE;

    if (q3_surf_flags & q3_surface::SURF_SLICK) != 0
        || leaf.contains("slick")
        || leaf.contains("ice")
        || leaf.contains("icy")
        || base.starts_with("ice/")
    {
        out |= surface_flags::SLICK;
    }

    if (q3_surf_flags & q3_surface::SURF_LADDER) != 0 || leaf.contains("ladder") {
        out |= surface_flags::LADDER | surface_flags::NO_WALLJUMP;
    }

    if (q3_surf_flags & q3_surface::SURF_NODAMAGE) != 0
        || leaf.contains("nodamage")
        || leaf.contains("no_damage")
        || leaf.contains("nofall")
        || leaf.contains("cushion")
    {
        out |= surface_flags::NO_DAMAGE;
    }

    if (q3_surf_flags & q3_surface::SURF_SKY) != 0
        || leaf.contains("nowalljump")
        || leaf.contains("no_walljump")
        || leaf.contains("no_wj")
        || leaf.contains("nowj")
    {
        out |= surface_flags::NO_WALLJUMP;
    }

    out
}

/// Maps any Quake III / Urban Terror shader name + Q3 `surface_flags` to a canonical
/// `urt-hd` Semantic Material ID and `sim_core::surface_flags` bitmask.
pub fn map_shader_to_semantic_material(shader_name: &str, q3_surf_flags: u32) -> (String, u32) {
    let sim_flags = q3_flags_to_sim_flags(shader_name, q3_surf_flags);

    let lower = shader_name.trim().to_ascii_lowercase();
    let stripped = lower
        .strip_prefix("textures/")
        .unwrap_or(&lower)
        .strip_prefix("urt/")
        .unwrap_or_else(|| lower.strip_prefix("textures/").unwrap_or(&lower));
    let base = stripped.split(':').next().unwrap_or(stripped);
    let leaf = base.rsplit('/').next().unwrap_or(base);

    // Direct passthrough for canonical semantic material IDs.
    match base {
        "concrete/floor_grid"
        | "concrete/urban_wall"
        | "concrete/platform_clean"
        | "asphalt/slide_lane"
        | "metal/walljump_panel"
        | "metal/trim_dark"
        | "wood/crate_military"
        | "brick/industrial"
        | "hazard/stripe"
        | "ice/slick_pad"
        | "ladder/steel_rung"
        | "sandstone/abbey_stone" => {
            return (base.to_string(), sim_flags);
        }
        _ => {}
    }

    // Physics-flag priority mapping for special UrT movement surfaces, then leaf-name semantics
    // (checking leaf before directory prevents map-name directories like `bstjumps1_v1/` from
    // overpowering concrete/floor/wall/brick/metal texture names).
    let material_id = if (sim_flags & surface_flags::LADDER) != 0 {
        "ladder/steel_rung"
    } else if (sim_flags & surface_flags::SLICK) != 0 {
        "ice/slick_pad"
    } else if leaf.contains("hazard")
        || leaf.contains("stripe")
        || leaf.contains("caution")
        || leaf.contains("warn")
        || leaf.contains("chevron")
        || leaf.contains("danger")
        || leaf.contains("lava")
    {
        "hazard/stripe"
    } else if leaf.contains("crate")
        || leaf.contains("wood")
        || leaf.contains("plank")
        || leaf.contains("timber")
        || leaf.contains("pallet")
    {
        "wood/crate_military"
    } else if leaf.contains("brick") || leaf.contains("masonry") || leaf.contains("terracotta") {
        "brick/industrial"
    } else if leaf.contains("trim")
        || leaf.contains("truss")
        || leaf.contains("beam")
        || leaf.contains("pipe")
        || leaf.contains("rail")
        || leaf.contains("frame")
    {
        "metal/trim_dark"
    } else if leaf.contains("walljump")
        || leaf.contains("panel")
        || leaf.contains("steel")
        || leaf.contains("grate")
        || leaf.contains("plate")
        || leaf.contains("iron")
        || leaf.contains("mirror")
        || leaf.contains("metal")
        || (q3_surf_flags & q3_surface::SURF_METALSTEPS) != 0
    {
        "metal/walljump_panel"
    } else if leaf.contains("asphalt")
        || leaf.contains("slide")
        || leaf.contains("road")
        || leaf.contains("street")
        || leaf.contains("tarmac")
        || leaf.contains("pave")
    {
        "asphalt/slide_lane"
    } else if leaf.contains("sand")
        || leaf.contains("abbey")
        || leaf.contains("azt")
        || leaf.contains("stone")
        || leaf.contains("marble")
        || leaf.contains("temple")
        || leaf.contains("rock")
        || leaf.contains("cliff")
        || leaf.contains("desert")
        || leaf.contains("ruin")
    {
        "sandstone/abbey_stone"
    } else if leaf.contains("glass")
        || leaf.contains("water")
        || leaf.contains("platform")
        || leaf.contains("catwalk")
        || leaf.contains("deck")
        || leaf.contains("step")
        || leaf.contains("stair")
        || leaf.contains("ramp")
        || leaf.contains("ledge")
        || leaf.contains("pad")
        || leaf.contains("block")
        || base.contains("glass/")
    {
        "concrete/platform_clean"
    } else if leaf.contains("floor")
        || leaf.contains("ground")
        || leaf.contains("grid")
        || leaf.contains("tile")
        || leaf.contains("ceil")
    {
        "concrete/floor_grid"
    } else if leaf.contains("wall") || leaf.contains("concrete") {
        "concrete/urban_wall"
    } else if base.contains("wood/") {
        "wood/crate_military"
    } else if base.contains("brick/") {
        "brick/industrial"
    } else if base.contains("metal/") || base.contains("tech/") {
        "metal/trim_dark"
    } else if base.contains("sand/") || base.contains("stone/") || base.contains("abbey/") {
        "sandstone/abbey_stone"
    } else {
        "concrete/urban_wall"
    };

    (material_id.to_string(), sim_flags)
}
