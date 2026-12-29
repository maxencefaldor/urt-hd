use crate::collision::ConvexBrush;
use crate::math::Vec3;
use crate::state::surface_flags;
use serde::{Deserialize, Serialize};

/// Complete self-contained arena description shared identically between collision & WebGPU renderer.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArenaDefinition {
    pub name: String,
    pub spawn_pos: Vec3,
    pub spawn_yaw: f32,
    pub brushes: Vec<ConvexBrush>,
}

/// Builds the **UrT Movement & Jump Calibration Arena** in exact Quake Units (`32 QU = 1 m`):
/// - Center Spawn Plaza (+X forward): warm-up, 16-unit staircase, smooth 26° ramp, cover crates.
/// - North Wing (+Y): Strafe-Jump Gap Course (exact 220, 260, 300, and 340 QU marked gaps!).
/// - South Wing (-Y): Triple Wall-Jump Chimney & Corridor (parallel 128 QU metal panels -> high overlook).
/// - West Wing (-X): Powerslide Underpass Lane (44 QU beam clearance) + Ice/Slick Friction Pad.
/// - East Terrace (+X): Ledge-Grab / Mantle Parkour Steps (48 QU, 72 QU, 96 QU crates & balcony).
struct ArenaBuilder {
    brushes: Vec<ConvexBrush>,
    next_id: u32,
}

impl ArenaBuilder {
    fn new() -> Self {
        Self {
            brushes: Vec::new(),
            next_id: 1,
        }
    }

    fn add_box(
        &mut self,
        min: (f32, f32, f32),
        max: (f32, f32, f32),
        mat: &str,
        flags: u32,
        label: Option<&str>,
    ) {
        self.brushes.push(ConvexBrush::from_box(
            self.next_id,
            Vec3::new(min.0, min.1, min.2),
            Vec3::new(max.0, max.1, max.2),
            mat,
            flags,
            label,
        ));
        self.next_id += 1;
    }

    fn add_ramp(
        &mut self,
        min: (f32, f32, f32),
        max: (f32, f32, f32),
        axis: &str,
        mat: &str,
        flags: u32,
        label: Option<&str>,
    ) {
        self.brushes.push(ConvexBrush::from_ramp(
            self.next_id,
            Vec3::new(min.0, min.1, min.2),
            Vec3::new(max.0, max.1, max.2),
            axis,
            mat,
            flags,
            label,
        ));
        self.next_id += 1;
    }
}

pub fn build_calibration_arena() -> ArenaDefinition {
    let mut b = ArenaBuilder::new();

    // =========================================================================
    // 1. MAIN COURTYARD FLOOR & PERIMETER WALLS (-1400..1400 X, -1100..1100 Y)
    // =========================================================================
    b.add_box(
        (-1400.0, -1100.0, -64.0),
        (1400.0, 1100.0, 0.0),
        "concrete/floor_grid",
        surface_flags::NONE,
        Some("Main Courtyard Floor"),
    );

    // Outer perimeter architectural walls (height 384 QU = 12 m)
    b.add_box(
        (-1448.0, -1148.0, -64.0),
        (-1400.0, 1148.0, 384.0),
        "concrete/urban_wall",
        surface_flags::NONE,
        Some("West Perimeter Wall"),
    );
    b.add_box(
        (1400.0, -1148.0, -64.0),
        (1448.0, 1148.0, 384.0),
        "concrete/urban_wall",
        surface_flags::NONE,
        Some("East Perimeter Wall"),
    );
    b.add_box(
        (-1400.0, 1100.0, -64.0),
        (1400.0, 1148.0, 384.0),
        "concrete/urban_wall",
        surface_flags::NONE,
        Some("North Perimeter Wall"),
    );
    b.add_box(
        (-1400.0, -1148.0, -64.0),
        (1400.0, -1100.0, 384.0),
        "concrete/urban_wall",
        surface_flags::NONE,
        Some("South Perimeter Wall"),
    );

    // Architectural concrete support columns around courtyard for spatial velocity reference
    for &x in &[-1000.0, -500.0, 0.0, 500.0, 1000.0] {
        b.add_box(
            (x - 24.0, 1052.0, 0.0),
            (x + 24.0, 1100.0, 384.0),
            "metal/trim_dark",
            surface_flags::NONE,
            None,
        );
        b.add_box(
            (x - 24.0, -1100.0, 0.0),
            (x + 24.0, -1052.0, 384.0),
            "metal/trim_dark",
            surface_flags::NONE,
            None,
        );
    }

    // Overhead skylight trusses for modern industrial depth and crisp directional shadows
    for &x in &[-700.0, -200.0, 300.0, 800.0] {
        b.add_box(
            (x - 16.0, -1100.0, 352.0),
            (x + 16.0, 1100.0, 384.0),
            "metal/trim_dark",
            surface_flags::NO_WALLJUMP,
            None,
        );
    }

    // =========================================================================
    // 2. NORTH WING (+Y: 420..920) — STRAFE-JUMP GAP COURSE (220 / 260 / 300 / 340 QU)
    // =========================================================================
    // Approach ramp onto elevated Strafe Runway (height 64 QU)
    b.add_ramp(
        (-1240.0, 560.0, 0.0),
        (-1080.0, 760.0, 64.0),
        "+x",
        "asphalt/slide_lane",
        surface_flags::NONE,
        Some("Strafe Runway Ramp"),
    );

    // Takeoff Runway: X = -1080 .. -640 (440 QU runway to circle-jump / build speed)
    b.add_box(
        (-1080.0, 560.0, 0.0),
        (-640.0, 760.0, 64.0),
        "asphalt/slide_lane",
        surface_flags::NONE,
        Some("Strafe Takeoff Runway"),
    );
    // Hazard takeoff lip marker
    b.add_box(
        (-656.0, 560.0, 64.0),
        (-640.0, 760.0, 65.0),
        "hazard/stripe",
        surface_flags::NONE,
        None,
    );

    // Platform 1: 220 QU gap (-640 -> -420)
    b.add_box(
        (-420.0, 560.0, 0.0),
        (-260.0, 760.0, 64.0),
        "concrete/platform_clean",
        surface_flags::NONE,
        Some("220 QU Landing"),
    );
    b.add_box(
        (-420.0, 560.0, 64.0),
        (-404.0, 760.0, 65.0),
        "hazard/stripe",
        surface_flags::NONE,
        None,
    );

    // Platform 2: 260 QU gap (-260 -> 0)
    b.add_box(
        (0.0, 560.0, 0.0),
        (180.0, 760.0, 64.0),
        "concrete/platform_clean",
        surface_flags::NONE,
        Some("260 QU Landing"),
    );
    b.add_box(
        (0.0, 560.0, 64.0),
        (16.0, 760.0, 65.0),
        "hazard/stripe",
        surface_flags::NONE,
        None,
    );

    // Platform 3: 300 QU gap (180 -> 480)
    b.add_box(
        (480.0, 560.0, 0.0),
        (680.0, 760.0, 64.0),
        "concrete/platform_clean",
        surface_flags::NONE,
        Some("300 QU Landing"),
    );
    b.add_box(
        (480.0, 560.0, 64.0),
        (496.0, 760.0, 65.0),
        "hazard/stripe",
        surface_flags::NONE,
        None,
    );

    // Platform 4 (Pro Strafe): 340 QU gap (680 -> 1020)
    b.add_box(
        (1020.0, 560.0, 0.0),
        (1260.0, 760.0, 64.0),
        "metal/walljump_panel",
        surface_flags::NONE,
        Some("340 QU Pro Landing"),
    );
    b.add_box(
        (1020.0, 560.0, 64.0),
        (1036.0, 760.0, 65.0),
        "hazard/stripe",
        surface_flags::NONE,
        None,
    );

    // =========================================================================
    // 3. SOUTH WING (-Y: -860..-460) — TRIPLE WALL-JUMP CORRIDOR & CHIMNEY
    // =========================================================================
    // Parallel high-contrast wall-jump walls spaced 136 QU apart (Y = -748 .. -612)
    b.add_box(
        (-520.0, -780.0, 0.0),
        (360.0, -748.0, 320.0),
        "metal/walljump_panel",
        surface_flags::NONE,
        Some("Wall-Jump Corridor South Wall"),
    );
    b.add_box(
        (-520.0, -612.0, 0.0),
        (360.0, -580.0, 320.0),
        "metal/walljump_panel",
        surface_flags::NONE,
        Some("Wall-Jump Corridor North Wall"),
    );
    // Elevated Overlook Balcony at X = 360..640 (Z = 160 QU — reachable via 2-3x wall-jump chain!)
    b.add_box(
        (360.0, -820.0, 0.0),
        (640.0, -540.0, 160.0),
        "concrete/platform_clean",
        surface_flags::NONE,
        Some("Wall-Jump Overlook Balcony (160 QU)"),
    );
    b.add_box(
        (360.0, -820.0, 160.0),
        (376.0, -540.0, 161.0),
        "hazard/stripe",
        surface_flags::NONE,
        None,
    );

    // Vertical Wall-Jump Chimney (112 QU gap) on Southwest side to test pure vertical 3x climb
    b.add_box(
        (-920.0, -820.0, 0.0),
        (-888.0, -580.0, 320.0),
        "metal/walljump_panel",
        surface_flags::NONE,
        Some("Chimney West Face"),
    );
    b.add_box(
        (-776.0, -820.0, 0.0),
        (-744.0, -580.0, 320.0),
        "metal/walljump_panel",
        surface_flags::NONE,
        Some("Chimney East Face"),
    );
    b.add_box(
        (-920.0, -580.0, 0.0),
        (-744.0, -460.0, 184.0),
        "concrete/platform_clean",
        surface_flags::NONE,
        Some("Chimney Summit (184 QU)"),
    );

    // =========================================================================
    // 4. WEST WING (-X: -1200..-260) — DOWNHILL POWERSLIDE RAMP, GATE & SLICK ICE LANE
    // =========================================================================
    // Approach ramp climbing up to the West Powerslide Launch Deck (Z = 0 -> 88 QU)
    b.add_ramp(
        (-380.0, -180.0, 0.0),
        (-260.0, 60.0, 88.0),
        "-x",
        "concrete/platform_clean",
        surface_flags::NONE,
        Some("Powerslide Launch Approach"),
    );
    // Elevated Sprint Launch Pad (Z = 88 QU)
    b.add_box(
        (-460.0, -180.0, 0.0),
        (-380.0, 60.0, 88.0),
        "concrete/platform_clean",
        surface_flags::NONE,
        Some("Powerslide Launch Deck (88 QU)"),
    );
    // Downhill Powerslide Ramp sloping down toward -X directly into the 44 QU Gate!
    // (20.1° slope: high at X=-460 Z=88, low at X=-700 Z=0 -> accelerates slides past sprint speed!)
    b.add_ramp(
        (-700.0, -180.0, 0.0),
        (-460.0, 60.0, 88.0),
        "+x",
        "asphalt/slide_lane",
        surface_flags::NONE,
        Some("Downhill Powerslide Ramp"),
    );
    // Powerslide Lane surface marker extending from ramp bottom through the gate
    b.add_box(
        (-1220.0, -180.0, 0.0),
        (-700.0, 60.0, 1.0),
        "asphalt/slide_lane",
        surface_flags::NONE,
        Some("Powerslide Lane"),
    );
    // Overhead Concrete Gate at Z = 44..148 QU (standing hull = 56 QU -> blocked! crouch/slide = 40 QU -> glides under!)
    b.add_box(
        (-920.0, -180.0, 44.0),
        (-760.0, 60.0, 148.0),
        "concrete/urban_wall",
        surface_flags::NONE,
        Some("Powerslide Gate (44 QU Clearance)"),
    );
    // Side pillars supporting the powerslide gate
    b.add_box(
        (-920.0, -212.0, 0.0),
        (-760.0, -180.0, 148.0),
        "hazard/stripe",
        surface_flags::NONE,
        None,
    );
    b.add_box(
        (-920.0, 60.0, 0.0),
        (-760.0, 92.0, 148.0),
        "hazard/stripe",
        surface_flags::NONE,
        None,
    );

    // Slick / Ice Friction Test Pad (SURF_SLICK) beside Powerslide Lane
    b.add_box(
        (-1220.0, 140.0, 0.0),
        (-620.0, 380.0, 2.0),
        "ice/slick_pad",
        surface_flags::SLICK,
        Some("Slick Ice Surface (SURF_SLICK)"),
    );

    // =========================================================================
    // 5. EAST WING (+X: 380..1100) — STAIRS, RAMPS & LEDGE-GRAB PARKOUR TERRACE
    // =========================================================================
    // 16-unit Staircase (exact PM_StepSlideMove 18 QU stair test: 6 smooth steps -> Z = 96 QU)
    for i in 0..6 {
        let x0 = 420.0 + (i as f32) * 32.0;
        let z1 = ((i + 1) as f32) * 16.0;
        b.add_box(
            (x0, -240.0, 0.0),
            (x0 + 32.0, -80.0, z1),
            "concrete/platform_clean",
            surface_flags::NONE,
            if i == 0 {
                Some("16 QU Step-Up Staircase")
            } else {
                None
            },
        );
    }
    // Upper East Deck connected to staircase (Z = 96 QU)
    b.add_box(
        (612.0, -280.0, 0.0),
        (980.0, 280.0, 96.0),
        "concrete/platform_clean",
        surface_flags::NONE,
        Some("East Tactical Deck (96 QU)"),
    );
    // Smooth walkable ramp leading up to the same deck on the north side
    b.add_ramp(
        (380.0, 80.0, 0.0),
        (612.0, 240.0, 96.0),
        "+x",
        "asphalt/slide_lane",
        surface_flags::NONE,
        Some("East Ramp"),
    );
    // Steel-rung Ladder flush against the West face of East Tactical Deck (Z = 0..96 QU)
    b.add_box(
        (604.0, -36.0, 0.0),
        (612.0, 12.0, 96.0),
        "ladder/steel_rung",
        surface_flags::LADDER | surface_flags::NO_WALLJUMP,
        Some("East Deck Steel Ladder (96 QU)"),
    );

    // Ledge-Grab / Crouch-Jump Military Crates (tiered heights: 48, 68, 92 QU)
    b.add_box(
        (260.0, -40.0, 0.0),
        (340.0, 40.0, 48.0),
        "wood/crate_military",
        surface_flags::NONE,
        Some("Crate 48 QU (Jump / Ledge-Grab)"),
    );
    b.add_box(
        (380.0, -48.0, 0.0),
        (468.0, 40.0, 68.0),
        "wood/crate_military",
        surface_flags::NONE,
        Some("Crate 68 QU (Ledge-Grab)"),
    );
    b.add_box(
        (760.0, -140.0, 96.0),
        (856.0, -44.0, 160.0),
        "wood/crate_military",
        surface_flags::NONE,
        Some("Upper Deck Crate (+64 QU)"),
    );
    b.add_box(
        (760.0, 60.0, 96.0),
        (920.0, 200.0, 176.0),
        "concrete/urban_wall",
        surface_flags::NONE,
        Some("Upper Deck Sniper Cover (+80 QU)"),
    );

    // Center Courtyard Cover & Reference Pillar (classic UrT urban combat prop scale)
    b.add_box(
        (-160.0, 220.0, 0.0),
        (-80.0, 300.0, 60.0),
        "wood/crate_military",
        surface_flags::NONE,
        Some("Courtyard Cover Crate"),
    );
    b.add_box(
        (100.0, -320.0, 0.0),
        (200.0, -240.0, 76.0),
        "brick/industrial",
        surface_flags::NONE,
        Some("Courtyard Brick Barrier"),
    );

    ArenaDefinition {
        name: "ut_calibration_yard".to_string(),
        spawn_pos: Vec3::new(-180.0, 0.0, 28.0),
        spawn_yaw: 0.0,
        brushes: b.brushes,
    }
}
