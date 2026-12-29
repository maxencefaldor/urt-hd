use serde::{Deserialize, Serialize};

/// Complete catalog of all 17 Urban Terror 4.3 weapons.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub enum WeaponId {
    Lr300,
    M4a1,
    G36,
    Ak103,
    Hk69,
    Mp5k,
    Ump45,
    P90,
    Mac11,
    Sr8,
    Psg1,
    Spas12,
    Negev,
    Beretta,
    Deagle,
    Glock18,
    Knife,
}

pub const ALL_WEAPONS: [WeaponId; 17] = [
    WeaponId::Lr300,
    WeaponId::M4a1,
    WeaponId::G36,
    WeaponId::Ak103,
    WeaponId::Hk69,
    WeaponId::Mp5k,
    WeaponId::Ump45,
    WeaponId::P90,
    WeaponId::Mac11,
    WeaponId::Sr8,
    WeaponId::Psg1,
    WeaponId::Spas12,
    WeaponId::Negev,
    WeaponId::Beretta,
    WeaponId::Deagle,
    WeaponId::Glock18,
    WeaponId::Knife,
];

impl WeaponId {
    pub fn all() -> &'static [WeaponId] {
        &ALL_WEAPONS
    }

    pub fn str_id(self) -> &'static str {
        match self {
            Self::Lr300 => "lr300",
            Self::M4a1 => "m4a1",
            Self::G36 => "g36",
            Self::Ak103 => "ak103",
            Self::Hk69 => "hk69",
            Self::Mp5k => "mp5k",
            Self::Ump45 => "ump45",
            Self::P90 => "p90",
            Self::Mac11 => "mac11",
            Self::Sr8 => "sr8",
            Self::Psg1 => "psg1",
            Self::Spas12 => "spas12",
            Self::Negev => "negev",
            Self::Beretta => "beretta",
            Self::Deagle => "deagle",
            Self::Glock18 => "glock18",
            Self::Knife => "knife",
        }
    }

    pub fn from_str_id(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "lr300" | "lr-300" => Some(Self::Lr300),
            "m4a1" | "m4" => Some(Self::M4a1),
            "g36" => Some(Self::G36),
            "ak103" | "ak-103" => Some(Self::Ak103),
            "hk69" | "hk-69" => Some(Self::Hk69),
            "mp5k" | "mp5" => Some(Self::Mp5k),
            "ump45" | "ump" => Some(Self::Ump45),
            "p90" => Some(Self::P90),
            "mac11" | "mac-11" => Some(Self::Mac11),
            "sr8" | "sr-8" => Some(Self::Sr8),
            "psg1" | "psg-1" => Some(Self::Psg1),
            "spas12" | "spas-12" | "spas" => Some(Self::Spas12),
            "negev" => Some(Self::Negev),
            "beretta" | "beretta92g" => Some(Self::Beretta),
            "deagle" | "desert_eagle" => Some(Self::Deagle),
            "glock18" | "glock" => Some(Self::Glock18),
            "knife" | "kabar" => Some(Self::Knife),
            _ => None,
        }
    }

    pub fn spec(self) -> WeaponSpec {
        weapon_spec(self)
    }

    /// Canonical loadout slot index: 0=Primary/Launcher, 1=Secondary, 2=Sidearm, 3=Knife.
    pub fn default_slot(self) -> u8 {
        match self.spec().category {
            WeaponCategory::Primary | WeaponCategory::Launcher => 0,
            WeaponCategory::Secondary => 1,
            WeaponCategory::Sidearm => 2,
            WeaponCategory::Melee => 3,
        }
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum WeaponCategory {
    Primary,
    Secondary,
    Sidearm,
    Melee,
    Launcher,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum FireMode {
    Auto,
    Burst,
    Semi,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum GrenadeType {
    He,
    Smoke,
}

/// All 7 authentic Urban Terror tactical gear items.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub enum GearItem {
    Kevlar,
    Helmet,
    Silencer,
    LaserSight,
    Medkit,
    ExtraAmmo,
    TacGoggles,
}

pub const ALL_GEAR: [GearItem; 7] = [
    GearItem::Kevlar,
    GearItem::Helmet,
    GearItem::Silencer,
    GearItem::LaserSight,
    GearItem::Medkit,
    GearItem::ExtraAmmo,
    GearItem::TacGoggles,
];

impl GearItem {
    pub fn all() -> &'static [GearItem] {
        &ALL_GEAR
    }

    pub fn str_id(self) -> &'static str {
        match self {
            Self::Kevlar => "kevlar",
            Self::Helmet => "helmet",
            Self::Silencer => "silencer",
            Self::LaserSight => "laser_sight",
            Self::Medkit => "medkit",
            Self::ExtraAmmo => "extra_ammo",
            Self::TacGoggles => "tac_goggles",
        }
    }

    pub fn from_str_id(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "kevlar" | "vest" => Some(Self::Kevlar),
            "helmet" => Some(Self::Helmet),
            "silencer" | "suppressor" => Some(Self::Silencer),
            "laser_sight" | "laser" | "lasersight" => Some(Self::LaserSight),
            "medkit" => Some(Self::Medkit),
            "extra_ammo" | "extraammo" | "ammo" => Some(Self::ExtraAmmo),
            "tac_goggles" | "tacgoggles" | "goggles" => Some(Self::TacGoggles),
            _ => None,
        }
    }
}

/// Data-driven weapon specification with authentic Urban Terror 4.3 ballistics.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeaponSpec {
    pub id: WeaponId,
    pub name: String,
    pub category: WeaponCategory,
    pub damage_head: f32,
    pub damage_torso: f32,
    pub damage_arms: f32,
    pub damage_legs: f32,
    /// Minimum ticks between shots at 125Hz.
    pub fire_interval_ticks: u16,
    pub mag_size: u16,
    pub reserve_mags: u16,
    pub reload_ticks: u16,
    pub pellets: u8,
    /// Wallbang penetration power in `[0.0, 1.0]`.
    pub penetration_power: f32,
    /// Vertical recoil kick in radians per shot.
    pub recoil_pitch: f32,
    /// Max horizontal recoil kick in radians per shot.
    pub recoil_yaw: f32,
    /// Base spread half-angle in radians (stationary).
    pub base_spread: f32,
    /// Additional spread half-angle when moving at full sprint speed.
    pub move_spread: f32,
    /// Additional spread half-angle while airborne.
    pub jump_spread: f32,
    /// Supported optical zoom levels (e.g. `[2.5, 6.0]` for SR-8).
    pub scope_levels: Vec<f32>,
    pub supported_fire_modes: Vec<FireMode>,
    pub silencer_compatible: bool,
    pub laser_compatible: bool,
    /// Ground movement speed multiplier from weapon weight.
    pub weight_speed_mult: f32,
    /// True for projectile launchers (HK69 40mm); Knife uses hitscan slash + projectile alt-fire.
    pub is_projectile: bool,
    /// Max effective range in Quake Units.
    pub max_range: f32,
    /// Base bleed stacks inflicted on solid hit.
    pub bleed_power: u8,
}

/// Returns the complete Urban Terror 4.3 specification for any of the 17 weapons.
pub fn weapon_spec(id: WeaponId) -> WeaponSpec {
    match id {
        WeaponId::Lr300 => WeaponSpec {
            id,
            name: "ZM LR300 ML".to_string(),
            category: WeaponCategory::Primary,
            damage_head: 100.0,
            damage_torso: 44.0,
            damage_arms: 30.0,
            damage_legs: 26.0,
            fire_interval_ticks: 12,
            mag_size: 30,
            reserve_mags: 2,
            reload_ticks: 262,
            pellets: 1,
            penetration_power: 0.72,
            recoil_pitch: 0.018,
            recoil_yaw: 0.009,
            base_spread: 0.006,
            move_spread: 0.022,
            jump_spread: 0.065,
            scope_levels: vec![],
            supported_fire_modes: vec![FireMode::Auto, FireMode::Burst, FireMode::Semi],
            silencer_compatible: true,
            laser_compatible: true,
            weight_speed_mult: 0.96,
            is_projectile: false,
            max_range: 8192.0,
            bleed_power: 1,
        },
        WeaponId::M4a1 => WeaponSpec {
            id,
            name: "Colt M4A1".to_string(),
            category: WeaponCategory::Primary,
            damage_head: 100.0,
            damage_torso: 44.0,
            damage_arms: 30.0,
            damage_legs: 26.0,
            fire_interval_ticks: 11,
            mag_size: 30,
            reserve_mags: 2,
            reload_ticks: 262,
            pellets: 1,
            penetration_power: 0.72,
            recoil_pitch: 0.017,
            recoil_yaw: 0.009,
            base_spread: 0.0065,
            move_spread: 0.021,
            jump_spread: 0.065,
            scope_levels: vec![],
            supported_fire_modes: vec![FireMode::Auto, FireMode::Burst, FireMode::Semi],
            silencer_compatible: true,
            laser_compatible: true,
            weight_speed_mult: 0.96,
            is_projectile: false,
            max_range: 8192.0,
            bleed_power: 1,
        },
        WeaponId::G36 => WeaponSpec {
            id,
            name: "H&K G36".to_string(),
            category: WeaponCategory::Primary,
            damage_head: 100.0,
            damage_torso: 44.0,
            damage_arms: 30.0,
            damage_legs: 26.0,
            fire_interval_ticks: 12,
            mag_size: 30,
            reserve_mags: 2,
            reload_ticks: 275,
            pellets: 1,
            penetration_power: 0.74,
            recoil_pitch: 0.017,
            recoil_yaw: 0.008,
            base_spread: 0.005,
            move_spread: 0.020,
            jump_spread: 0.062,
            scope_levels: vec![2.0],
            supported_fire_modes: vec![FireMode::Auto, FireMode::Burst, FireMode::Semi],
            silencer_compatible: false,
            laser_compatible: true,
            weight_speed_mult: 0.95,
            is_projectile: false,
            max_range: 8192.0,
            bleed_power: 1,
        },
        WeaponId::Ak103 => WeaponSpec {
            id,
            name: "Kalashnikov AK-103".to_string(),
            category: WeaponCategory::Primary,
            damage_head: 100.0,
            damage_torso: 51.0,
            damage_arms: 36.0,
            damage_legs: 31.0,
            fire_interval_ticks: 13,
            mag_size: 30,
            reserve_mags: 2,
            reload_ticks: 275,
            pellets: 1,
            penetration_power: 0.85,
            recoil_pitch: 0.025,
            recoil_yaw: 0.014,
            base_spread: 0.007,
            move_spread: 0.028,
            jump_spread: 0.075,
            scope_levels: vec![],
            supported_fire_modes: vec![FireMode::Auto, FireMode::Burst, FireMode::Semi],
            silencer_compatible: false,
            laser_compatible: false,
            weight_speed_mult: 0.94,
            is_projectile: false,
            max_range: 8192.0,
            bleed_power: 2,
        },
        WeaponId::Hk69 => WeaponSpec {
            id,
            name: "H&K 69 40mm".to_string(),
            category: WeaponCategory::Launcher,
            damage_head: 120.0,
            damage_torso: 120.0,
            damage_arms: 95.0,
            damage_legs: 85.0,
            fire_interval_ticks: 125,
            mag_size: 1,
            reserve_mags: 3,
            reload_ticks: 225,
            pellets: 1,
            penetration_power: 0.0,
            recoil_pitch: 0.040,
            recoil_yaw: 0.010,
            base_spread: 0.008,
            move_spread: 0.015,
            jump_spread: 0.030,
            scope_levels: vec![],
            supported_fire_modes: vec![FireMode::Semi],
            silencer_compatible: false,
            laser_compatible: false,
            weight_speed_mult: 0.93,
            is_projectile: true,
            max_range: 4096.0,
            bleed_power: 2,
        },
        WeaponId::Mp5k => WeaponSpec {
            id,
            name: "H&K MP5K".to_string(),
            category: WeaponCategory::Secondary,
            damage_head: 66.0,
            damage_torso: 30.0,
            damage_arms: 22.0,
            damage_legs: 20.0,
            fire_interval_ticks: 10,
            mag_size: 30,
            reserve_mags: 2,
            reload_ticks: 237,
            pellets: 1,
            penetration_power: 0.38,
            recoil_pitch: 0.012,
            recoil_yaw: 0.008,
            base_spread: 0.009,
            move_spread: 0.014,
            jump_spread: 0.042,
            scope_levels: vec![],
            supported_fire_modes: vec![FireMode::Auto, FireMode::Burst, FireMode::Semi],
            silencer_compatible: true,
            laser_compatible: true,
            weight_speed_mult: 0.99,
            is_projectile: false,
            max_range: 6144.0,
            bleed_power: 1,
        },
        WeaponId::Ump45 => WeaponSpec {
            id,
            name: "H&K UMP45".to_string(),
            category: WeaponCategory::Secondary,
            damage_head: 85.0,
            damage_torso: 40.0,
            damage_arms: 28.0,
            damage_legs: 24.0,
            fire_interval_ticks: 13,
            mag_size: 30,
            reserve_mags: 2,
            reload_ticks: 250,
            pellets: 1,
            penetration_power: 0.55,
            recoil_pitch: 0.016,
            recoil_yaw: 0.010,
            base_spread: 0.008,
            move_spread: 0.016,
            jump_spread: 0.048,
            scope_levels: vec![],
            supported_fire_modes: vec![FireMode::Auto, FireMode::Burst, FireMode::Semi],
            silencer_compatible: true,
            laser_compatible: true,
            weight_speed_mult: 0.98,
            is_projectile: false,
            max_range: 6144.0,
            bleed_power: 1,
        },
        WeaponId::P90 => WeaponSpec {
            id,
            name: "FN P90".to_string(),
            category: WeaponCategory::Secondary,
            damage_head: 72.0,
            damage_torso: 32.0,
            damage_arms: 24.0,
            damage_legs: 21.0,
            fire_interval_ticks: 8,
            mag_size: 50,
            reserve_mags: 2,
            reload_ticks: 287,
            pellets: 1,
            penetration_power: 0.56,
            recoil_pitch: 0.011,
            recoil_yaw: 0.009,
            base_spread: 0.010,
            move_spread: 0.014,
            jump_spread: 0.045,
            scope_levels: vec![],
            supported_fire_modes: vec![FireMode::Auto, FireMode::Semi],
            silencer_compatible: false,
            laser_compatible: true,
            weight_speed_mult: 0.98,
            is_projectile: false,
            max_range: 6144.0,
            bleed_power: 1,
        },
        WeaponId::Mac11 => WeaponSpec {
            id,
            name: "Ingram MAC-11".to_string(),
            category: WeaponCategory::Secondary,
            damage_head: 56.0,
            damage_torso: 24.0,
            damage_arms: 18.0,
            damage_legs: 16.0,
            fire_interval_ticks: 7,
            mag_size: 32,
            reserve_mags: 2,
            reload_ticks: 212,
            pellets: 1,
            penetration_power: 0.25,
            recoil_pitch: 0.015,
            recoil_yaw: 0.015,
            base_spread: 0.018,
            move_spread: 0.024,
            jump_spread: 0.060,
            scope_levels: vec![],
            supported_fire_modes: vec![FireMode::Auto],
            silencer_compatible: false,
            laser_compatible: false,
            weight_speed_mult: 1.00,
            is_projectile: false,
            max_range: 4096.0,
            bleed_power: 1,
        },
        WeaponId::Sr8 => WeaponSpec {
            id,
            name: "Remington SR-8".to_string(),
            category: WeaponCategory::Primary,
            damage_head: 150.0,
            damage_torso: 100.0,
            damage_arms: 65.0,
            damage_legs: 60.0,
            fire_interval_ticks: 162,
            mag_size: 5,
            reserve_mags: 3,
            reload_ticks: 325,
            pellets: 1,
            penetration_power: 1.00,
            recoil_pitch: 0.048,
            recoil_yaw: 0.010,
            base_spread: 0.0005,
            move_spread: 0.055,
            jump_spread: 0.110,
            scope_levels: vec![2.5, 6.0],
            supported_fire_modes: vec![FireMode::Semi],
            silencer_compatible: false,
            laser_compatible: false,
            weight_speed_mult: 0.91,
            is_projectile: false,
            max_range: 12000.0,
            bleed_power: 2,
        },
        WeaponId::Psg1 => WeaponSpec {
            id,
            name: "H&K PSG-1".to_string(),
            category: WeaponCategory::Primary,
            damage_head: 130.0,
            damage_torso: 92.0,
            damage_arms: 60.0,
            damage_legs: 55.0,
            fire_interval_ticks: 56,
            mag_size: 8,
            reserve_mags: 3,
            reload_ticks: 312,
            pellets: 1,
            penetration_power: 0.90,
            recoil_pitch: 0.036,
            recoil_yaw: 0.010,
            base_spread: 0.0008,
            move_spread: 0.050,
            jump_spread: 0.100,
            scope_levels: vec![2.5, 5.0],
            supported_fire_modes: vec![FireMode::Semi],
            silencer_compatible: false,
            laser_compatible: false,
            weight_speed_mult: 0.92,
            is_projectile: false,
            max_range: 12000.0,
            bleed_power: 2,
        },
        WeaponId::Spas12 => WeaponSpec {
            id,
            name: "Franchi SPAS-12".to_string(),
            category: WeaponCategory::Secondary,
            damage_head: 28.0,
            damage_torso: 20.0,
            damage_arms: 16.0,
            damage_legs: 14.0,
            fire_interval_ticks: 92,
            mag_size: 8,
            reserve_mags: 2,
            reload_ticks: 280,
            pellets: 8,
            penetration_power: 0.15,
            recoil_pitch: 0.042,
            recoil_yaw: 0.016,
            base_spread: 0.055,
            move_spread: 0.012,
            jump_spread: 0.030,
            scope_levels: vec![],
            supported_fire_modes: vec![FireMode::Semi],
            silencer_compatible: false,
            laser_compatible: false,
            weight_speed_mult: 0.94,
            is_projectile: false,
            max_range: 2048.0,
            bleed_power: 1,
        },
        WeaponId::Negev => WeaponSpec {
            id,
            name: "IMI Negev".to_string(),
            category: WeaponCategory::Primary,
            damage_head: 85.0,
            damage_torso: 42.0,
            damage_arms: 30.0,
            damage_legs: 26.0,
            fire_interval_ticks: 10,
            mag_size: 90,
            reserve_mags: 2,
            reload_ticks: 425,
            pellets: 1,
            penetration_power: 0.85,
            recoil_pitch: 0.022,
            recoil_yaw: 0.016,
            base_spread: 0.012,
            move_spread: 0.034,
            jump_spread: 0.085,
            scope_levels: vec![],
            supported_fire_modes: vec![FireMode::Auto],
            silencer_compatible: false,
            laser_compatible: false,
            weight_speed_mult: 0.86,
            is_projectile: false,
            max_range: 8192.0,
            bleed_power: 2,
        },
        WeaponId::Beretta => WeaponSpec {
            id,
            name: "Beretta 92G".to_string(),
            category: WeaponCategory::Sidearm,
            damage_head: 76.0,
            damage_torso: 33.0,
            damage_arms: 24.0,
            damage_legs: 20.0,
            fire_interval_ticks: 18,
            mag_size: 15,
            reserve_mags: 3,
            reload_ticks: 200,
            pellets: 1,
            penetration_power: 0.30,
            recoil_pitch: 0.014,
            recoil_yaw: 0.007,
            base_spread: 0.008,
            move_spread: 0.014,
            jump_spread: 0.040,
            scope_levels: vec![],
            supported_fire_modes: vec![FireMode::Semi],
            silencer_compatible: true,
            laser_compatible: true,
            weight_speed_mult: 1.00,
            is_projectile: false,
            max_range: 5120.0,
            bleed_power: 1,
        },
        WeaponId::Deagle => WeaponSpec {
            id,
            name: "IMI Desert Eagle".to_string(),
            category: WeaponCategory::Sidearm,
            damage_head: 115.0,
            damage_torso: 57.0,
            damage_arms: 38.0,
            damage_legs: 34.0,
            fire_interval_ticks: 34,
            mag_size: 7,
            reserve_mags: 3,
            reload_ticks: 225,
            pellets: 1,
            penetration_power: 0.80,
            recoil_pitch: 0.032,
            recoil_yaw: 0.014,
            base_spread: 0.007,
            move_spread: 0.022,
            jump_spread: 0.058,
            scope_levels: vec![],
            supported_fire_modes: vec![FireMode::Semi],
            silencer_compatible: false,
            laser_compatible: false,
            weight_speed_mult: 0.99,
            is_projectile: false,
            max_range: 6144.0,
            bleed_power: 2,
        },
        WeaponId::Glock18 => WeaponSpec {
            id,
            name: "Glock 18".to_string(),
            category: WeaponCategory::Sidearm,
            damage_head: 68.0,
            damage_torso: 30.0,
            damage_arms: 22.0,
            damage_legs: 19.0,
            fire_interval_ticks: 15,
            mag_size: 12,
            reserve_mags: 3,
            reload_ticks: 200,
            pellets: 1,
            penetration_power: 0.32,
            recoil_pitch: 0.013,
            recoil_yaw: 0.009,
            base_spread: 0.009,
            move_spread: 0.015,
            jump_spread: 0.042,
            scope_levels: vec![],
            supported_fire_modes: vec![FireMode::Semi, FireMode::Burst],
            silencer_compatible: true,
            laser_compatible: true,
            weight_speed_mult: 1.00,
            is_projectile: false,
            max_range: 5120.0,
            bleed_power: 1,
        },
        WeaponId::Knife => WeaponSpec {
            id,
            name: "Ka-Bar Combat Knife".to_string(),
            category: WeaponCategory::Melee,
            damage_head: 100.0,
            damage_torso: 60.0,
            damage_arms: 45.0,
            damage_legs: 45.0,
            fire_interval_ticks: 42,
            mag_size: 5,
            reserve_mags: 0,
            reload_ticks: 0,
            pellets: 1,
            penetration_power: 0.0,
            recoil_pitch: 0.0,
            recoil_yaw: 0.0,
            base_spread: 0.0,
            move_spread: 0.0,
            jump_spread: 0.0,
            scope_levels: vec![],
            supported_fire_modes: vec![FireMode::Semi],
            silencer_compatible: false,
            laser_compatible: false,
            weight_speed_mult: 1.03,
            is_projectile: false,
            max_range: 78.0,
            bleed_power: 2,
        },
    }
}

/// Returns all 17 weapon specs in catalog order (useful for UI loadout selectors).
pub fn all_weapon_specs() -> Vec<WeaponSpec> {
    ALL_WEAPONS.iter().copied().map(weapon_spec).collect()
}

/// Player gear & weapon loadout (UrT 4.3 slot rules: Primary + Secondary + Sidearm + Grenade + up to 3 Gear).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Loadout {
    pub primary: WeaponId,
    pub secondary: Option<WeaponId>,
    pub sidearm: WeaponId,
    pub grenade: GrenadeType,
    pub gear: Vec<GearItem>,
}

impl Default for Loadout {
    fn default() -> Self {
        Self {
            primary: WeaponId::Lr300,
            secondary: Some(WeaponId::Spas12),
            sidearm: WeaponId::Deagle,
            grenade: GrenadeType::He,
            gear: vec![GearItem::Kevlar, GearItem::Helmet, GearItem::Medkit],
        }
    }
}

impl Loadout {
    #[inline]
    pub fn has_gear(&self, item: GearItem) -> bool {
        self.gear.contains(&item)
    }

    /// Sets up to 3 unique gear items.
    pub fn set_gear(&mut self, items: Vec<GearItem>) {
        self.gear.clear();
        for item in items {
            if !self.gear.contains(&item) && self.gear.len() < 3 {
                self.gear.push(item);
            }
        }
    }

    pub fn weapon_in_slot(&self, slot: u8) -> Option<WeaponId> {
        match slot {
            0 => Some(self.primary),
            1 => self.secondary,
            2 => Some(self.sidearm),
            3 => Some(WeaponId::Knife),
            _ => None,
        }
    }
}

/// Per-slot magazine, reserve ammo, and selected fire mode.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SlotAmmoState {
    pub slot: u8,
    pub weapon_id: WeaponId,
    pub mag: u16,
    pub reserve: u16,
    pub fire_mode: FireMode,
}

impl SlotAmmoState {
    pub fn full_for(slot: u8, weapon_id: WeaponId, extra_ammo: bool) -> Self {
        let spec = weapon_spec(weapon_id);
        let extra_mags = if extra_ammo && spec.reserve_mags > 0 {
            1
        } else {
            0
        };
        let default_mode = spec
            .supported_fire_modes
            .first()
            .copied()
            .unwrap_or(FireMode::Semi);
        Self {
            slot,
            weapon_id,
            mag: spec.mag_size,
            reserve: spec.mag_size.saturating_mul(spec.reserve_mags + extra_mags),
            fire_mode: default_mode,
        }
    }
}

/// Live runtime weapon, ADS/scope, recoil, spread, attachment, and bandage state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeaponRuntimeState {
    /// Active slot: 0=Primary, 1=Secondary, 2=Sidearm, 3=Knife.
    pub active_slot: u8,
    pub slots: Vec<SlotAmmoState>,
    pub he_grenades: u8,
    pub smoke_grenades: u8,
    pub fire_cooldown_ticks: u16,
    pub reload_ticks_remaining: u16,
    pub reload_total_ticks: u16,
    pub burst_shots_remaining: u8,
    pub burst_delay_ticks: u16,
    /// 0 = hipfire, 1..=N = scope/ADS zoom stage.
    pub scope_stage: u8,
    pub recoil_pitch_offset: f32,
    pub recoil_yaw_offset: f32,
    pub current_spread: f32,
    pub silencer_active: bool,
    pub laser_active: bool,
    pub tac_goggles_active: bool,
    pub fire_held: bool,
    pub alt_fire_held: bool,
    pub fire_mode_held: bool,
    pub throw_grenade_held: bool,
    pub bandage_ticks_remaining: u16,
    pub bandage_total_ticks: u16,
}

impl WeaponRuntimeState {
    pub fn from_loadout(loadout: &Loadout) -> Self {
        let extra = loadout.has_gear(GearItem::ExtraAmmo);
        let mut slots = Vec::with_capacity(4);
        slots.push(SlotAmmoState::full_for(0, loadout.primary, extra));
        if let Some(sec) = loadout.secondary {
            slots.push(SlotAmmoState::full_for(1, sec, extra));
        }
        slots.push(SlotAmmoState::full_for(2, loadout.sidearm, extra));
        slots.push(SlotAmmoState::full_for(3, WeaponId::Knife, false));

        let extra_nade = if extra { 1 } else { 0 };
        let (he_grenades, smoke_grenades) = match loadout.grenade {
            GrenadeType::He => (2 + extra_nade, 1),
            GrenadeType::Smoke => (1, 2 + extra_nade),
        };

        let mut st = Self {
            active_slot: 0,
            slots,
            he_grenades,
            smoke_grenades,
            fire_cooldown_ticks: 0,
            reload_ticks_remaining: 0,
            reload_total_ticks: 0,
            burst_shots_remaining: 0,
            burst_delay_ticks: 0,
            scope_stage: 0,
            recoil_pitch_offset: 0.0,
            recoil_yaw_offset: 0.0,
            current_spread: 0.0,
            silencer_active: false,
            laser_active: false,
            tac_goggles_active: false,
            fire_held: false,
            alt_fire_held: false,
            fire_mode_held: false,
            throw_grenade_held: false,
            bandage_ticks_remaining: 0,
            bandage_total_ticks: 0,
        };
        st.refresh_attachments(loadout);
        st.current_spread = st.active_spec().base_spread;
        st
    }

    pub fn active_slot_state(&self) -> &SlotAmmoState {
        self.slots
            .iter()
            .find(|s| s.slot == self.active_slot)
            .unwrap_or(&self.slots[0])
    }

    pub fn active_slot_state_mut(&mut self) -> &mut SlotAmmoState {
        let active = self.active_slot;
        if let Some(idx) = self.slots.iter().position(|s| s.slot == active) {
            &mut self.slots[idx]
        } else {
            &mut self.slots[0]
        }
    }

    pub fn active_weapon_id(&self) -> WeaponId {
        self.active_slot_state().weapon_id
    }

    pub fn active_spec(&self) -> WeaponSpec {
        weapon_spec(self.active_weapon_id())
    }

    pub fn refresh_attachments(&mut self, loadout: &Loadout) {
        let spec = self.active_spec();
        self.silencer_active = spec.silencer_compatible && loadout.has_gear(GearItem::Silencer);
        self.laser_active = spec.laser_compatible && loadout.has_gear(GearItem::LaserSight);
        if !loadout.has_gear(GearItem::TacGoggles) {
            self.tac_goggles_active = false;
        }
    }

    /// Returns current optical zoom multiplier (`1.0` = hipfire, `1.25` = iron-sight ADS, or scope stage).
    pub fn current_zoom_factor(&self) -> f32 {
        if self.scope_stage == 0 {
            return 1.0;
        }
        let spec = self.active_spec();
        if spec.scope_levels.is_empty() {
            1.25
        } else {
            let idx = (self.scope_stage as usize)
                .saturating_sub(1)
                .min(spec.scope_levels.len() - 1);
            spec.scope_levels[idx]
        }
    }
}
