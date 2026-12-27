// SPDX-License-Identifier: GPL-3.0-or-later
//! In-memory `GameDatabase`, byte-slice loader, query helpers, and summary counts.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::ids::{
    ArmorId, CommandButtonId, CommandSetId, LocomotorId, PowerId, ScienceId, TemplateId, UpgradeId,
    WeaponId,
};
use crate::maps::MapData;
use crate::media::{AudioEventsTable, CursorsTable, MappedImageDef, MapsManifest};
use crate::tables::{
    AiProfilesTable, ArmorDef, ArmorTable, CommandButtonDef, CommandsTable, FactionsTable, FxTable,
    GameDataTable, InputDefaultsTable, LocomotorDef, LocomotorsTable, ObjectTemplateDef,
    ObjectsTable, OclTable, PowerDef, PowersTable, ScienceDef, SciencesTable, StringsTable,
    UpgradeDef, UpgradesTable, WeaponDef, WeaponsTable,
};

pub const MAX_DATA_FILE_BYTES: usize = 64 * 1024 * 1024;

pub const ROOT_DATA_FILES: [&str; 19] = [
    "ai_profiles.data",
    "armor.data",
    "audio_events.data",
    "commands.data",
    "cursors.data",
    "factions.data",
    "fx.data",
    "gamedata.data",
    "input_defaults.data",
    "locomotors.data",
    "mapped_images.data",
    "maps_manifest.data",
    "objects.data",
    "ocl.data",
    "powers.data",
    "sciences.data",
    "strings_en.data",
    "upgrades.data",
    "weapons.data",
];

pub const EXPECTED_MAP_IDS: [&str; 9] = [
    "campaign_china",
    "campaign_gla",
    "campaign_usa",
    "dustbowl_valley",
    "emerald_crossing",
    "frostline_ridge",
    "iron_metropolis",
    "shellmapliberatedcommander",
    "six_peaks_basin",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataError {
    MissingFile(String),
    UnexpectedFile(String),
    FileTooLarge { file: String, size: usize },
    ReadFailed { file: String, message: String },
    InvalidJson { file: String, message: String },
    Validation(Vec<String>),
}

impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingFile(file) => write!(f, "missing data file: {file}"),
            Self::UnexpectedFile(file) => write!(f, "unexpected data file: {file}"),
            Self::FileTooLarge { file, size } => write!(
                f,
                "data file {file} is {size} bytes (limit {MAX_DATA_FILE_BYTES})"
            ),
            Self::ReadFailed { file, message } => {
                write!(f, "failed to read data file {file}: {message}")
            }
            Self::InvalidJson { file, message } => {
                write!(f, "invalid JSON in {file}: {message}")
            }
            Self::Validation(errors) => write!(f, "data validation failed: {}", errors.join("; ")),
        }
    }
}

impl std::error::Error for DataError {}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct GateSampleModel {
    pub template: String,
    pub model_glb: String,
    pub has_turret: bool,
    pub turret_pivot: Option<String>,
    pub pitch_pivot: Option<String>,
    pub muzzle_names: Vec<String>,
    pub animated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct DatabaseSummary {
    pub data_files: usize,
    pub objects: usize,
    pub weapons: usize,
    pub armors: usize,
    pub damage_types: usize,
    pub locomotors: usize,
    pub upgrades: usize,
    pub sciences: usize,
    pub grantable_sciences: usize,
    pub powers: usize,
    pub ocls: usize,
    pub fx_lists: usize,
    pub particle_systems: usize,
    pub command_buttons: usize,
    pub command_sets: usize,
    pub mapped_images: usize,
    pub cursors: usize,
    pub strings: usize,
    pub audio_events: usize,
    pub speech: usize,
    pub eva_events: usize,
    pub music_tracks: usize,
    pub maps: usize,
    pub campaigns: usize,
    pub factions: usize,
}

#[derive(Serialize)]
pub struct GameDatabase {
    pub factions: FactionsTable,
    pub objects: ObjectsTable,
    pub weapons: WeaponsTable,
    pub armors: ArmorTable,
    pub locomotors: LocomotorsTable,
    pub upgrades: UpgradesTable,
    pub sciences: SciencesTable,
    pub powers: PowersTable,
    pub ocl: OclTable,
    pub fx: FxTable,
    pub gamedata: GameDataTable,
    pub ai_profiles: AiProfilesTable,
    pub commands: CommandsTable,
    pub input_defaults: InputDefaultsTable,
    pub strings: StringsTable,
    pub audio_events: AudioEventsTable,
    pub cursors: CursorsTable,
    pub mapped_images: Vec<MappedImageDef>,
    pub maps_manifest: MapsManifest,
    pub maps: BTreeMap<String, MapData>,
}

impl fmt::Debug for GameDatabase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GameDatabase")
            .field("summary", &self.summary())
            .finish()
    }
}

fn parse_json<T: DeserializeOwned>(file: &str, bytes: &[u8]) -> Result<T, DataError> {
    serde_json::from_slice::<T>(bytes).map_err(|err| DataError::InvalidJson {
        file: file.to_string(),
        message: err.to_string(),
    })
}

fn expected_data_paths() -> BTreeSet<String> {
    let mut expected: BTreeSet<String> = ROOT_DATA_FILES
        .iter()
        .map(|name| (*name).to_string())
        .collect();
    for id in EXPECTED_MAP_IDS {
        expected.insert(format!("maps/{id}.data"));
    }
    expected
}

/// Loads exactly the 28 canonical `.data` files from in-memory byte slices.
pub fn load_database_from_bytes(
    files: &BTreeMap<String, Vec<u8>>,
) -> Result<GameDatabase, DataError> {
    let expected = expected_data_paths();
    for path in &expected {
        if !files.contains_key(path) {
            return Err(DataError::MissingFile(path.clone()));
        }
    }
    for path in files.keys() {
        if !expected.contains(path) {
            return Err(DataError::UnexpectedFile(path.clone()));
        }
    }
    for path in &expected {
        if let Some(bytes) = files.get(path)
            && bytes.len() > MAX_DATA_FILE_BYTES
        {
            return Err(DataError::FileTooLarge {
                file: path.clone(),
                size: bytes.len(),
            });
        }
    }

    let mut raw_errors = Vec::new();
    for path in &expected {
        let bytes = files
            .get(path)
            .map(Vec::as_slice)
            .ok_or_else(|| DataError::MissingFile(path.clone()))?;
        crate::validate::scan_raw_json_bytes(bytes, path, &mut raw_errors)?;
    }

    let get = |path: &str| -> Result<&[u8], DataError> {
        files
            .get(path)
            .map(Vec::as_slice)
            .ok_or_else(|| DataError::MissingFile(path.to_string()))
    };

    let factions: FactionsTable = parse_json("factions.data", get("factions.data")?)?;
    let objects: ObjectsTable = parse_json("objects.data", get("objects.data")?)?;
    let weapons: WeaponsTable = parse_json("weapons.data", get("weapons.data")?)?;
    let armors: ArmorTable = parse_json("armor.data", get("armor.data")?)?;
    let locomotors: LocomotorsTable = parse_json("locomotors.data", get("locomotors.data")?)?;
    let upgrades: UpgradesTable = parse_json("upgrades.data", get("upgrades.data")?)?;
    let sciences: SciencesTable = parse_json("sciences.data", get("sciences.data")?)?;
    let powers: PowersTable = parse_json("powers.data", get("powers.data")?)?;
    let ocl: OclTable = parse_json("ocl.data", get("ocl.data")?)?;
    let fx: FxTable = parse_json("fx.data", get("fx.data")?)?;
    let gamedata: GameDataTable = parse_json("gamedata.data", get("gamedata.data")?)?;
    let ai_profiles: AiProfilesTable = parse_json("ai_profiles.data", get("ai_profiles.data")?)?;
    let commands: CommandsTable = parse_json("commands.data", get("commands.data")?)?;
    let input_defaults: InputDefaultsTable =
        parse_json("input_defaults.data", get("input_defaults.data")?)?;
    let strings: StringsTable = parse_json("strings_en.data", get("strings_en.data")?)?;
    let audio_events: AudioEventsTable =
        parse_json("audio_events.data", get("audio_events.data")?)?;
    let cursors: CursorsTable = parse_json("cursors.data", get("cursors.data")?)?;
    let mapped_images: Vec<MappedImageDef> =
        parse_json("mapped_images.data", get("mapped_images.data")?)?;
    let maps_manifest: MapsManifest = parse_json("maps_manifest.data", get("maps_manifest.data")?)?;

    let mut maps = BTreeMap::new();
    for id in EXPECTED_MAP_IDS {
        let path = format!("maps/{id}.data");
        let map: MapData = parse_json(&path, get(&path)?)?;
        maps.insert(id.to_string(), map);
    }

    let db = GameDatabase {
        factions,
        objects,
        weapons,
        armors,
        locomotors,
        upgrades,
        sciences,
        powers,
        ocl,
        fx,
        gamedata,
        ai_profiles,
        commands,
        input_defaults,
        strings,
        audio_events,
        cursors,
        mapped_images,
        maps_manifest,
        maps,
    };
    for entry in &db.maps_manifest.maps {
        let path = format!("maps/{}.data", entry.id);
        if let Some(bytes) = files.get(&path) {
            let computed = crate::sha256::sha256_hex(bytes);
            if computed != entry.data_sha256 {
                raw_errors.push(format!(
                    "maps_manifest: data_sha256 mismatch for map {:?}",
                    entry.id
                ));
            }
        }
    }
    match crate::validate::validate_database_internal(&db, false) {
        Ok(()) => {
            if raw_errors.is_empty() {
                Ok(db)
            } else {
                Err(DataError::Validation(raw_errors))
            }
        }
        Err(DataError::Validation(mut errors)) => {
            raw_errors.append(&mut errors);
            Err(DataError::Validation(raw_errors))
        }
        Err(other) => Err(other),
    }
}

/// Reads the 28 canonical files through `read(key)`, in deterministic sorted order.
pub fn load_database_with<F>(mut read: F) -> Result<GameDatabase, DataError>
where
    F: FnMut(&str) -> Result<Vec<u8>, String>,
{
    let mut files = BTreeMap::new();
    for path in ROOT_DATA_FILES {
        let bytes = read(path).map_err(|message| DataError::ReadFailed {
            file: path.to_string(),
            message,
        })?;
        files.insert(path.to_string(), bytes);
    }
    for id in EXPECTED_MAP_IDS {
        let path = format!("maps/{id}.data");
        let bytes = read(&path).map_err(|message| DataError::ReadFailed {
            file: path.clone(),
            message,
        })?;
        files.insert(path, bytes);
    }
    load_database_from_bytes(&files)
}

impl GameDatabase {
    pub fn object(&self, id: &TemplateId) -> Option<&ObjectTemplateDef> {
        self.objects.objects.get(id.as_str())
    }

    pub fn weapon(&self, id: &WeaponId) -> Option<&WeaponDef> {
        self.weapons.weapons.get(id.as_str())
    }

    pub fn armor(&self, id: &ArmorId) -> Option<&ArmorDef> {
        self.armors.armors.get(id.as_str())
    }

    pub fn locomotor(&self, id: &LocomotorId) -> Option<&LocomotorDef> {
        self.locomotors.locomotors.get(id.as_str())
    }

    pub fn upgrade(&self, id: &UpgradeId) -> Option<&UpgradeDef> {
        self.upgrades.upgrades.get(id.as_str())
    }

    pub fn science(&self, id: &ScienceId) -> Option<&ScienceDef> {
        self.sciences.sciences.get(id.as_str())
    }

    pub fn power(&self, id: &PowerId) -> Option<&PowerDef> {
        self.powers.powers.get(id.as_str())
    }

    pub fn map(&self, id: &str) -> Option<&MapData> {
        self.maps.get(id)
    }

    pub fn command_set(&self, id: &CommandSetId) -> Option<&Vec<CommandButtonId>> {
        self.commands.command_sets.get(id.as_str())
    }

    pub fn command_button(&self, id: &CommandButtonId) -> Option<&CommandButtonDef> {
        self.commands.command_buttons.get(id.as_str())
    }

    pub fn mapped_image(&self, name: &str) -> Option<&MappedImageDef> {
        self.mapped_images.iter().find(|image| image.name == name)
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        self.strings.strings.get(key).map(String::as_str)
    }

    pub fn summary(&self) -> DatabaseSummary {
        DatabaseSummary {
            data_files: ROOT_DATA_FILES.len() + EXPECTED_MAP_IDS.len(),
            objects: self.objects.objects.len(),
            weapons: self.weapons.weapons.len(),
            armors: self.armors.armors.len(),
            damage_types: self.armors.damage_types.len(),
            locomotors: self.locomotors.locomotors.len(),
            upgrades: self.upgrades.upgrades.len(),
            sciences: self.sciences.sciences.len(),
            grantable_sciences: self
                .sciences
                .sciences
                .values()
                .filter(|science| science.is_grantable)
                .count(),
            powers: self.powers.powers.len(),
            ocls: self.ocl.ocls.len(),
            fx_lists: self.fx.fx_lists.len(),
            particle_systems: self.fx.particle_systems.len(),
            command_buttons: self.commands.command_buttons.len(),
            command_sets: self.commands.command_sets.len(),
            mapped_images: self.mapped_images.len(),
            cursors: self.cursors.cursors.len(),
            strings: self.strings.strings.len(),
            audio_events: self.audio_events.sound_effects.len(),
            speech: self.audio_events.speech.len(),
            eva_events: self.audio_events.eva.len(),
            music_tracks: self.audio_events.music.len(),
            maps: self.maps.len(),
            campaigns: self.factions.campaigns.len(),
            factions: self.factions.factions.len(),
        }
    }

    pub fn gate_sample_models(&self) -> Option<Vec<GateSampleModel>> {
        const SAMPLE_TEMPLATES: [&str; 6] = [
            "CoalitionMBT",
            "CoalitionDualTank",
            "SyndicateMBT",
            "InsurgentTechnical",
            "CoalitionAssaultTrooper",
            "SyndicateShockTrooper",
        ];
        let mut out = Vec::with_capacity(SAMPLE_TEMPLATES.len());
        for template_name in SAMPLE_TEMPLATES {
            let object = self.objects.objects.get(template_name)?;
            let model_glb = object.model_glb.clone()?;
            let mount = &object.weapon_mount;
            out.push(GateSampleModel {
                template: template_name.to_string(),
                model_glb,
                has_turret: mount.has_turret,
                turret_pivot: mount.turret_pivot.clone(),
                pitch_pivot: mount.pitch_pivot.clone(),
                muzzle_names: mount
                    .muzzle_pivots
                    .iter()
                    .map(|pivot| pivot.name.clone())
                    .collect(),
                animated: object.model.starts_with("ui_"),
            });
        }
        Some(out)
    }
}
