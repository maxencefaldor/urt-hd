use crate::ibsp::q3_surface;
use sim_core::surface_flags;

/// Urban Terror 4.x `q3map2` embedded surface-material code packed into bits 20..24
/// of `BspShader::surface_flags` (`(surface_flags >> 20) & 0x1F`).
mod urt_surf_mat {
    pub const METAL_THIN: u32 = 0x02;
    pub const METAL_HOLLOW: u32 = 0x03;
    pub const METAL_SOLID: u32 = 0x05;
    pub const CONCRETE: u32 = 0x08;
    pub const STONE: u32 = 0x09;
    pub const GRAVEL: u32 = 0x0B;
    pub const BRICK: u32 = 0x0C;
    pub const GRASS: u32 = 0x0E;
    pub const DIRT: u32 = 0x0F;
    pub const CERAMIC_TILE: u32 = 0x14;
    pub const CARPET_FABRIC: u32 = 0x16;
    pub const PLASTER: u32 = 0x17;
    pub const WOOD_HOLLOW: u32 = 0x1A;
    pub const WOOD_SOLID: u32 = 0x1B;
    pub const GLASS: u32 = 0x1D;
    pub const STUCCO_WALL: u32 = 0x1F;
}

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
            | "bullet_clip"
            | "bulletclip"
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

    leaf.ends_with("caulk")
        || leaf.ends_with("clip")
        || leaf.contains("nodraw")
        || leaf.contains("skybox")
        || leaf == "skystars"
        || leaf == "willsky"
        || leaf.ends_with("_sky")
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
        || leaf.ends_with("_sl")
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

/// Maps any Quake III / Urban Terror shader name + Q3/UrT `surface_flags` to a canonical
/// `urt-hd` Poly Haven photogrammetry Semantic Material ID and `sim_core::surface_flags` bitmask.
///
/// Audited against every major shader across official & community Urban Terror maps:
/// - `ut4_abbey` (fieldstone, sandstone plaster, cobblestone, terracotta roof, oak beams/doors, marble, stained glass)
/// - `ut4_casa` (Mediterranean sandstone stucco, terracotta roofs, oak shutters/doors, wrought iron, cobblestone, fountain water)
/// - `ut4_turnpike` (poured concrete, asphalt road, red brick warehouses, corrugated steel roll-up doors, crates, office tile)
/// - `ut4_orbital_sl` (dark hull steel, catwalks/bulkheads, clean sci-fi panels, dark observation glass, cargo crates)
/// - `ut42_bstjumps_u2` (slick ice, steel wall-jump walls, Aztec sandstone blocks, floor grids, hazard lips, water)
pub fn map_shader_to_semantic_material(shader_name: &str, q3_surf_flags: u32) -> (String, u32) {
    let sim_flags = q3_flags_to_sim_flags(shader_name, q3_surf_flags);

    let lower = shader_name.trim().to_ascii_lowercase();
    let stripped_tex = lower.strip_prefix("textures/").unwrap_or(&lower);
    let stripped = stripped_tex.strip_prefix("urt/").unwrap_or(stripped_tex);
    let base = stripped.split(':').next().unwrap_or(stripped);
    let leaf = base.rsplit('/').next().unwrap_or(base);
    let dir = base.rsplit_once('/').map_or("", |(d, _)| d);
    let urt_mat = (q3_surf_flags >> 20) & 0x1F;

    // 1. Direct passthrough for all 31 canonical semantic material IDs.
    match base {
        "concrete/floor_grid"
        | "concrete/urban_wall"
        | "concrete/platform_clean"
        | "asphalt/slide_lane"
        | "metal/walljump_panel"
        | "metal/trim_dark"
        | "metal/brushed_steel"
        | "wood/crate_military"
        | "wood/tree_bark"
        | "brick/industrial"
        | "hazard/stripe"
        | "ice/slick_pad"
        | "ladder/steel_rung"
        | "sandstone/abbey_stone"
        | "plaster/mediterranean_stucco"
        | "rock/canyon_cliff"
        | "foliage/mediterranean"
        | "volcanic/magma_lava"
        | "glass/architectural"
        | "tile/ceramic_architectural"
        | "fabric/awning"
        | "castle/ashlar_limestone"
        | "castle/cobblestone"
        | "castle/marble_tile"
        | "castle/oak_timber"
        | "castle/terracotta_roof"
        | "castle/crimson_banner"
        | "castle/stained_glass"
        | "castle/water_basin"
        | "castle/gold_relic"
        | "castle/moss_stone" => {
            return (base.to_string(), sim_flags);
        }
        _ => {}
    }

    // 2. Movement-critical physics surfaces always take top precedence so jump mechanics
    //    (slick ice, ladders) stay 100% visually readable regardless of texture folder.
    if (sim_flags & surface_flags::LADDER) != 0 {
        return ("ladder/steel_rung".to_string(), sim_flags);
    }
    if (sim_flags & surface_flags::SLICK) != 0 {
        return ("ice/slick_pad".to_string(), sim_flags);
    }

    // 3. Liquids / water fountains (`clear_ripple1_q3dm1`, `water`, `liquids/*`, `fs_rain`).
    if dir.contains("liquids")
        || leaf == "water"
        || leaf.contains("water")
        || leaf.contains("ripple")
        || leaf.contains("fountain")
        || leaf == "fs_rain"
    {
        return ("castle/water_basin".to_string(), sim_flags);
    }

    // 4. Volcanic magma / molten lava (`lava_bright`, `lightlava_azt`, `*lava*`, `*magma*`).
    //    Mapped to scanned basalt crust + glowing molten fissures (NEVER yellow hazard stripes!).
    if leaf.contains("lava") || leaf.contains("magma") || dir.contains("lava") {
        return ("volcanic/magma_lava".to_string(), sim_flags);
    }

    // 5. Industrial hazard / warning lips / yellow parking curbs.
    if leaf.contains("hazard")
        || leaf.contains("stripe")
        || leaf.contains("caution")
        || leaf.contains("warn")
        || leaf.contains("chevron")
        || leaf.contains("danger")
        || leaf.contains("parkblock_yellow")
    {
        return ("hazard/stripe".to_string(), sim_flags);
    }

    // 6. BST Jumps specialized architecture (`bstjumps*`):
    //    - `rocks_5b` / `*rock*` / `*cliff*` -> rugged canyon rock cliff (NOT street cobblestone!)
    //    - `bstjumps1_glass/*` / `glass_shiny` / `glass_clear` -> transparent reflective glass
    //    - `wall*_nofall` / `wall*_hollow` -> crisp steel wall-jump walls
    //    - `block*_azt` / `floor_azt*` -> sandstone Aztec blocks
    //    - `trim*_azt` / `babel-trim*` -> dark steel trim borders
    //    - `tile*_nofall` / `floor*_nofall` -> clean concrete floor grids
    if dir.starts_with("bstjumps") {
        let mat = if leaf.contains("trim") {
            "metal/trim_dark"
        } else if leaf.contains("azt") {
            "sandstone/abbey_stone"
        } else if leaf.contains("rock") || leaf.contains("cliff") {
            "rock/canyon_cliff"
        } else if leaf.contains("glass") || dir.contains("glass") || leaf.contains("hollow_shiny") {
            "glass/architectural"
        } else if leaf.contains("concrete") {
            "concrete/urban_wall"
        } else if leaf.starts_with("wall") {
            "metal/walljump_panel"
        } else if leaf.starts_with("tile") || leaf.starts_with("floor") {
            "concrete/floor_grid"
        } else {
            "concrete/platform_clean"
        };
        return (mat.to_string(), sim_flags);
    }

    // 7. Roof tiles & clay terracotta (`abbey2_roof*`, `sn_roof*`, `miles_sn_rooftile*`, `ik_sn_wood_roof1`)
    //    vs corrugated metal roofs (`roof_metal_tan`).
    if leaf.contains("rooftile") || leaf.contains("terracotta") {
        return ("castle/terracotta_roof".to_string(), sim_flags);
    }
    if leaf.contains("roof") {
        let mat = if leaf.contains("metal")
            || leaf.contains("fork")
            || urt_mat == urt_surf_mat::METAL_SOLID
            || urt_mat == urt_surf_mat::METAL_THIN
        {
            "metal/walljump_panel"
        } else {
            "castle/terracotta_roof"
        };
        return (mat.to_string(), sim_flags);
    }

    // 8. Asphalt roads, streets & parking lots (`will_road_asphalt`, `will_road_base`, `will_road_parking`).
    if leaf.contains("asphalt")
        || leaf.contains("slide")
        || leaf.contains("road")
        || leaf.contains("street")
        || leaf.contains("tarmac")
        || leaf.contains("pave")
    {
        return ("asphalt/slide_lane".to_string(), sim_flags);
    }

    // 9. Natural canyon cliff rock & boulders (excluding `rocketside` and `sheetrock`).
    if (leaf.contains("rock") && !leaf.contains("rocketside") && !leaf.contains("sheetrock"))
        || leaf.contains("cliff")
        || leaf.contains("boulder")
        || leaf.contains("canyon")
    {
        return ("rock/canyon_cliff".to_string(), sim_flags);
    }

    // 10. Cobblestone streets, courtyard stone floors & gravel (`cobble_bright`, `sn_stonefloor*`).
    if leaf.contains("cobble")
        || leaf.contains("stonefloor")
        || leaf.contains("flagstone")
        || leaf.contains("gravel")
    {
        return ("castle/cobblestone".to_string(), sim_flags);
    }

    // 11. Marble vs architectural ceramic floor/wall tiles (`will_marble_highres` vs
    //     `cafe_lino1`, `fs_tiles_floor*`, `whitetile`, `sn_walltile1`).
    if leaf.contains("marble") {
        return ("castle/marble_tile".to_string(), sim_flags);
    }
    if leaf.contains("cafe_lino")
        || leaf.contains("tiles_floor")
        || leaf.contains("whitetile")
        || leaf.contains("walltile")
        || (leaf.contains("tile") && urt_mat == urt_surf_mat::CERAMIC_TILE)
    {
        return ("tile/ceramic_architectural".to_string(), sim_flags);
    }

    // 12. Gothic stained glass (Abbey/medieval windows) vs transparent reflective architectural glass.
    if leaf.contains("abbeywindow")
        || leaf.contains("tudorwindow")
        || leaf.contains("stained")
        || leaf.contains("glass_abbey")
    {
        return ("castle/stained_glass".to_string(), sim_flags);
    }
    if leaf.contains("glass")
        || leaf.contains("window")
        || leaf.contains("mirror")
        || urt_mat == urt_surf_mat::GLASS
    {
        // Note: `cow_windowthing2` (plaster frame) and `window_sl5` (brick surround) carry explicit
        // UrT plaster/brick flags; respect those structural surrounds while mapping true glass panes cleanly.
        if urt_mat == urt_surf_mat::BRICK {
            return ("brick/industrial".to_string(), sim_flags);
        }
        if urt_mat == urt_surf_mat::PLASTER || urt_mat == urt_surf_mat::STUCCO_WALL {
            return ("plaster/mediterranean_stucco".to_string(), sim_flags);
        }
        if urt_mat == urt_surf_mat::WOOD_SOLID || urt_mat == urt_surf_mat::WOOD_HOLLOW {
            return ("castle/oak_timber".to_string(), sim_flags);
        }
        return ("glass/architectural".to_string(), sim_flags);
    }

    // 13. Military/cargo crates & shipping boxes (`crate*`, `boforsAT4box`, `fs_box7_*`, `fs_fosters_box*`).
    if leaf.contains("crate")
        || leaf.contains("pallet")
        || leaf.contains("at4box")
        || leaf.contains("fosters_box")
        || leaf.starts_with("fs_box")
        || dir.contains("crate")
    {
        return ("wood/crate_military".to_string(), sim_flags);
    }

    // 14. Tree bark & trunks (`bark3_512`, `GR_trees/stamm`, `abbeymodels/trunk`).
    if leaf.contains("bark") || leaf.contains("stamm") || leaf.contains("trunk") {
        return ("wood/tree_bark".to_string(), sim_flags);
    }

    // 15. Natural Mediterranean foliage, grass, flowers, ivy, hedges & tree canopies
    //     (`br_flowers/*`, `grass_urt2`, `sn_flowers`, `green_1`, `green_2`, `GR_trees/tree*`).
    if dir.contains("br_flowers")
        || dir.contains("urt_grasses")
        || dir.contains("br_palms")
        || leaf.contains("grass")
        || leaf.contains("ivy")
        || leaf.contains("flower")
        || leaf.contains("lilly")
        || leaf.contains("rose")
        || leaf.contains("palm")
        || leaf.contains("branch")
        || leaf.contains("fern")
        || leaf.contains("leaf")
        || leaf.contains("foliage")
        || leaf.contains("hedge")
        || leaf.contains("bush")
        || leaf.starts_with("green_")
        || leaf.contains("tree")
        || urt_mat == urt_surf_mat::GRASS
    {
        return ("foliage/mediterranean".to_string(), sim_flags);
    }
    if leaf.contains("moss") {
        return ("castle/moss_stone".to_string(), sim_flags);
    }
    if leaf.contains("dirt") || urt_mat == urt_surf_mat::DIRT {
        return ("castle/cobblestone".to_string(), sim_flags);
    }

    // 16. Interior wallpaper & plaster trim (`trim_wallpaper*`, `wallpaper*`, `wpink*`).
    if leaf.contains("wallpaper") || leaf.contains("wpink") {
        return ("plaster/mediterranean_stucco".to_string(), sim_flags);
    }

    // 17. Doors: distinguish steel industrial/roll-up/garage/sci-fi doors vs wooden Abbey/Casa doors.
    if leaf.contains("door") || leaf.contains("gar_dr") {
        let is_wood_door = leaf.contains("wood")
            || urt_mat == urt_surf_mat::WOOD_SOLID
            || urt_mat == urt_surf_mat::WOOD_HOLLOW
            || dir.contains("abbey")
            || dir.contains("sweetnutz")
            || dir.contains("aamjs_door")
            || leaf == "door1";
        let mat = if is_wood_door {
            "castle/oak_timber"
        } else {
            "metal/walljump_panel"
        };
        return (mat.to_string(), sim_flags);
    }

    // 18. Woven fabrics, banners, upholstery, awnings, carpets, chairs & beds.
    if leaf.contains("banner") || leaf.contains("tapestry") {
        return ("castle/crimson_banner".to_string(), sim_flags);
    }
    if leaf.contains("awning")
        || leaf.contains("canvas")
        || leaf.contains("fabric")
        || leaf.contains("cloth")
        || leaf.contains("carpet")
        || leaf.contains("curtain")
        || leaf.contains("chair")
        || leaf.contains("leather")
        || leaf == "bed"
        || leaf.contains("marketstall")
        || leaf.contains("tent")
        || leaf.contains("umbrella")
    {
        return ("fabric/awning".to_string(), sim_flags);
    }

    // 19. Architectural wood beams, half-timbered trim, shutters, fences, utility poles, benches, desks, barrels.
    if leaf.contains("wood")
        || leaf.contains("plank")
        || leaf.contains("timber")
        || leaf.contains("blinds")
        || leaf.contains("stockade")
        || leaf.contains("telepole")
        || leaf.contains("bench")
        || leaf.contains("desk")
        || leaf.contains("table")
        || leaf.contains("barrel")
        || urt_mat == urt_surf_mat::WOOD_SOLID
        || urt_mat == urt_surf_mat::WOOD_HOLLOW
    {
        return ("castle/oak_timber".to_string(), sim_flags);
    }

    // 20. Dressed stone / fieldstone / ashlar stone walls (`abbey2_fieldstone*`, `ut_stonewall1`,
    //     `abbey2_sn_stone`, `abbey2_brick1_stone`) vs red/tan brick warehouses (`brick-med-tan`, `rtbricb*`,
    //     `will_brick*`, `wcow_brick*`, `brock_2a`, `sn_brick*`).
    if leaf.contains("fieldstone")
        || leaf.contains("stonewall")
        || leaf.contains("ashlar")
        || leaf.contains("brick1_stone")
        || leaf.contains("sn_stone")
    {
        return ("castle/ashlar_limestone".to_string(), sim_flags);
    }
    if leaf.contains("brick")
        || leaf.contains("bricb")
        || leaf.contains("brock_")
        || leaf.contains("masonry")
        || urt_mat == urt_surf_mat::BRICK
    {
        return ("brick/industrial".to_string(), sim_flags);
    }

    // 21. Pottery, urns & vases -> terracotta clay (NOT glowing cartoon gold!); marble statues -> marble.
    if leaf.contains("urns")
        || leaf.contains("vase")
        || leaf.contains("pottery")
        || leaf.contains("amphora")
    {
        return ("castle/terracotta_roof".to_string(), sim_flags);
    }
    if leaf.contains("statue") || leaf.contains("david_") {
        return ("castle/marble_tile".to_string(), sim_flags);
    }

    // 22. Dark structural metal: railings, fences, pipes, catwalks, chainlink, trusses, gunnebo, vehicles, equipment.
    if leaf.contains("rail")
        || leaf.contains("fence")
        || leaf.contains("chainlink")
        || leaf.contains("pipe")
        || leaf.contains("truss")
        || leaf.contains("beam")
        || leaf.contains("gunnebo")
        || leaf.contains("pewter")
        || leaf.contains("powerline")
        || leaf.contains("jeep")
        || leaf.contains("fork_")
        || leaf.contains("gmc_van")
        || leaf.contains("trash")
        || leaf.contains("lamp")
        || leaf.contains("at4")
        || leaf.contains("server")
        || leaf.contains("highlift")
        || leaf.contains("fueltank")
        || leaf.contains("sat1")
        || leaf.contains("br_cans")
        || dir.contains("satdish")
        || dir.contains("copymachine")
        || dir.contains("phones")
        || (dir.contains("esa_o") && (leaf.contains("trim") || leaf.contains("solaire")))
        || urt_mat == urt_surf_mat::METAL_THIN
        || urt_mat == urt_surf_mat::METAL_HOLLOW
    {
        return ("metal/trim_dark".to_string(), sim_flags);
    }

    // 23. Sleek brushed industrial / sci-fi steel panels (`sn_rocketside`, `none_slip2`, `MetalPlates*`,
    //     Orbital hull panels) vs heavy corrugated wall-jump bulkheads (`MetalBulkheads*`, `walljump`).
    if leaf.contains("rocketside")
        || leaf.contains("none_slip")
        || leaf.contains("metalplates")
        || leaf.contains("metal-tan")
        || leaf.contains("supercomp")
        || leaf.contains("powerbox")
        || leaf.contains("airco")
        || leaf.contains("acsides")
        || leaf.contains("vent")
        || leaf.contains("satellite")
        || leaf == "sn_metal1"
    {
        return ("metal/brushed_steel".to_string(), sim_flags);
    }
    if leaf.contains("walljump")
        || leaf.contains("bulkhead")
        || leaf.contains("steel")
        || leaf.contains("metal")
        || leaf.contains("panel")
        || leaf.contains("grate")
        || leaf.contains("plate")
        || leaf.contains("iron")
        || leaf.contains("highway-side")
        || leaf.contains("keyboard")
        || (q3_surf_flags & q3_surface::SURF_METALSTEPS) != 0
        || urt_mat == urt_surf_mat::METAL_SOLID
    {
        return ("metal/walljump_panel".to_string(), sim_flags);
    }

    // 24. Smooth weathered Mediterranean stucco & plaster walls (`abbey2_wall7`, `abbey2_wall14b`,
    //     `sn_wall29`, `plaster05`, `textured_white`, `will_ceiling_sheetrock`) vs cut sandstone blocks.
    if leaf.contains("plaster")
        || leaf.contains("sheetrock")
        || leaf.contains("textured_white")
        || leaf.contains("whitewall")
        || leaf.contains("wallnavyblue")
        || leaf.starts_with("will_ceiling")
        || leaf.starts_with("abbey2_wall")
        || urt_mat == urt_surf_mat::PLASTER
        || urt_mat == urt_surf_mat::STUCCO_WALL
    {
        return ("plaster/mediterranean_stucco".to_string(), sim_flags);
    }
    if dir.contains("sweetnutz") {
        let mat = if urt_mat == urt_surf_mat::CONCRETE || leaf.contains("concrete") {
            "concrete/urban_wall"
        } else if urt_mat == urt_surf_mat::STONE || urt_mat == urt_surf_mat::GRAVEL {
            "sandstone/abbey_stone"
        } else if leaf.contains("stair") {
            "concrete/floor_grid"
        } else {
            "plaster/mediterranean_stucco"
        };
        return (mat.to_string(), sim_flags);
    }
    if dir.contains("abbey")
        || leaf.contains("abbey")
        || leaf.contains("sand")
        || leaf.contains("stone")
        || leaf.contains("temple")
        || leaf.contains("desert")
        || leaf.contains("ruin")
    {
        return ("sandstone/abbey_stone".to_string(), sim_flags);
    }

    // 25. Orbital (`esa_O`, `codey1`) sleek sci-fi brushed steel bulkheads & dark hull trim.
    if dir.contains("esa_o") || dir.contains("codey1") {
        let mat = if leaf.contains("dark") || leaf == "paintgrayd" || leaf.contains("holken") {
            "metal/trim_dark"
        } else if leaf.contains("paintgrayl") || leaf.contains("cafe_board") {
            "concrete/platform_clean"
        } else {
            "metal/brushed_steel"
        };
        return (mat.to_string(), sim_flags);
    }

    // 26. Urban concrete floors, sidewalks, ceilings & poured concrete walls.
    if leaf.contains("sidewalk")
        || leaf.contains("floor")
        || leaf.contains("ground")
        || leaf.contains("grid")
        || leaf.contains("tile")
    {
        return ("concrete/floor_grid".to_string(), sim_flags);
    }
    if leaf.contains("ceil")
        || leaf.contains("fluro")
        || leaf.contains("uplight")
        || leaf.contains("lightshade")
        || leaf.contains("platform")
        || leaf.contains("catwalk")
        || leaf.contains("deck")
        || leaf.contains("step")
        || leaf.contains("stair")
        || leaf.contains("ramp")
        || leaf.contains("ledge")
        || leaf.contains("pad")
        || leaf.contains("block")
        || urt_mat == urt_surf_mat::CARPET_FABRIC
    {
        return ("concrete/platform_clean".to_string(), sim_flags);
    }
    if leaf.contains("conc")
        || leaf.contains("cement")
        || leaf.contains("wall")
        || urt_mat == urt_surf_mat::CONCRETE
    {
        return ("concrete/urban_wall".to_string(), sim_flags);
    }

    // 27. Remaining UrT material flag fallbacks + directory fallbacks.
    let material_id = match urt_mat {
        urt_surf_mat::STONE => "castle/ashlar_limestone",
        urt_surf_mat::GRAVEL => "castle/cobblestone",
        urt_surf_mat::CERAMIC_TILE => "tile/ceramic_architectural",
        _ => {
            if base.contains("wood/") {
                "castle/oak_timber"
            } else if base.contains("brick/") {
                "brick/industrial"
            } else if base.contains("metal/") || base.contains("tech/") {
                "metal/trim_dark"
            } else if base.contains("sand/") || base.contains("stone/") || base.contains("abbey/") {
                "sandstone/abbey_stone"
            } else if dir.contains("ut_turnpike") && leaf == "green1" {
                "metal/trim_dark"
            } else {
                "concrete/urban_wall"
            }
        }
    };

    (material_id.to_string(), sim_flags)
}
