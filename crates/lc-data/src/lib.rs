// SPDX-License-Identifier: GPL-3.0-or-later
//! Data schema version contract, typed `.data` loader, and cross-reference validation.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

mod database;
pub mod ids;
pub mod maps;
pub mod media;
mod sha256;
pub mod tables;
mod validate;

use std::fmt;

use serde::{Deserialize, Serialize};

pub use database::{
    DataError, DatabaseSummary, EXPECTED_MAP_IDS, GameDatabase, GateSampleModel,
    MAX_DATA_FILE_BYTES, ROOT_DATA_FILES, load_database_from_bytes, load_database_with,
};
pub use ids::{
    ArmorId, AudioEventId, CommandButtonId, CommandSetId, DamageTypeId, FxListId, LocomotorId,
    MapId, MappedImageId, OclId, PowerId, ScienceId, StringKey, StringKeyLike, TemplateId,
    UpgradeId, WeaponId,
};
pub use maps::*;
pub use media::*;
pub use sha256::sha256_hex;
pub use tables::*;
pub use validate::validate_database;

pub const DATA_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataFileEntry {
    pub path: String,
    pub content_hash: u64,
    pub byte_len: u64,
    pub entry_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataManifest {
    pub schema_version: u32,
    pub game_version: String,
    pub files: Vec<DataFileEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestError {
    InvalidJson(String),
    UnsupportedSchema(u32),
    EmptyManifest,
    UnsortedOrDuplicatePaths,
    InvalidPath(String),
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidJson(msg) => write!(f, "invalid manifest JSON: {msg}"),
            Self::UnsupportedSchema(v) => write!(f, "unsupported data schema version {v}"),
            Self::EmptyManifest => write!(f, "manifest contains zero data files"),
            Self::UnsortedOrDuplicatePaths => write!(f, "manifest paths must be sorted and unique"),
            Self::InvalidPath(p) => write!(f, "invalid manifest data path: {p}"),
        }
    }
}

impl std::error::Error for ManifestError {}

pub fn parse_manifest(bytes: &[u8]) -> Result<DataManifest, ManifestError> {
    serde_json::from_slice::<DataManifest>(bytes)
        .map_err(|err| ManifestError::InvalidJson(err.to_string()))
}

/// Validates schema version and canonical, traversal-safe manifest paths.
pub fn validate_manifest(manifest: &DataManifest) -> Result<(), ManifestError> {
    if manifest.schema_version != DATA_SCHEMA_VERSION {
        return Err(ManifestError::UnsupportedSchema(manifest.schema_version));
    }
    if manifest.files.is_empty() {
        return Err(ManifestError::EmptyManifest);
    }
    for entry in &manifest.files {
        if !is_valid_data_path(&entry.path) {
            return Err(ManifestError::InvalidPath(entry.path.clone()));
        }
    }
    for pair in manifest.files.windows(2) {
        if pair[0].path >= pair[1].path {
            return Err(ManifestError::UnsortedOrDuplicatePaths);
        }
    }
    Ok(())
}

/// Validates a canonical lowercase ASCII path segment stem:
/// starts with `[a-z0-9_]`, contains only `[a-z0-9_-]`, and is not a Windows reserved device name.
fn is_valid_segment_stem(s: &str) -> bool {
    let bytes = s.as_bytes();
    let Some(first) = bytes.first() else {
        return false;
    };
    if !(first.is_ascii_lowercase() || first.is_ascii_digit() || *first == b'_') {
        return false;
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_' || *b == b'-')
    {
        return false;
    }
    !matches!(
        s,
        "con"
            | "prn"
            | "aux"
            | "nul"
            | "com1"
            | "com2"
            | "com3"
            | "com4"
            | "com5"
            | "com6"
            | "com7"
            | "com8"
            | "com9"
            | "lpt1"
            | "lpt2"
            | "lpt3"
            | "lpt4"
            | "lpt5"
            | "lpt6"
            | "lpt7"
            | "lpt8"
            | "lpt9"
    )
}

/// Validates a strict canonical lowercase ASCII data path.
///
/// Rejects absolute paths, backslashes, colons, NULs, non-ASCII bytes, empty segments, `.`/`..`,
/// uppercase characters (preventing case-collision ambiguities on Windows/NTFS), control
/// characters, wildcard characters, whitespace, and Windows reserved device names. Every directory
/// segment must match `[a-z0-9_][a-z0-9_-]*`; the final segment must be the same with a lowercase
/// `.data` or `.json` extension.
pub fn is_valid_data_path(path: &str) -> bool {
    if path.is_empty() || !path.is_ascii() {
        return false;
    }
    if path.starts_with('/') || path.contains('\\') || path.contains(':') || path.contains('\0') {
        return false;
    }
    let mut segments = path.split('/').peekable();
    while let Some(seg) = segments.next() {
        if seg.is_empty() {
            return false;
        }
        if segments.peek().is_none() {
            let stem = seg
                .strip_suffix(".data")
                .or_else(|| seg.strip_suffix(".json"));
            return match stem {
                Some(stem) => is_valid_segment_stem(stem),
                None => false,
            };
        }
        if !is_valid_segment_stem(seg) {
            return false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_manifest() -> DataManifest {
        DataManifest {
            schema_version: DATA_SCHEMA_VERSION,
            game_version: "1.0.0".to_string(),
            files: vec![
                DataFileEntry {
                    path: "data/armor.data".to_string(),
                    content_hash: 1,
                    byte_len: 128,
                    entry_count: 10,
                },
                DataFileEntry {
                    path: "data/units.data".to_string(),
                    content_hash: 2,
                    byte_len: 512,
                    entry_count: 39,
                },
            ],
        }
    }

    #[test]
    fn valid_manifest_parses_and_validates() -> Result<(), Box<dyn std::error::Error>> {
        let json = serde_json::to_vec(&sample_manifest())?;
        let parsed = parse_manifest(&json)?;
        assert_eq!(parsed, sample_manifest());
        validate_manifest(&parsed)?;
        Ok(())
    }

    #[test]
    fn rejects_bad_schema_and_empty_manifest() {
        let mut m = sample_manifest();
        m.schema_version = 99;
        assert_eq!(
            validate_manifest(&m),
            Err(ManifestError::UnsupportedSchema(99))
        );
        m.schema_version = DATA_SCHEMA_VERSION;
        m.files.clear();
        assert_eq!(validate_manifest(&m), Err(ManifestError::EmptyManifest));
    }

    #[test]
    fn rejects_duplicate_and_unsorted_paths() {
        let mut m = sample_manifest();
        m.files[1].path = m.files[0].path.clone();
        assert_eq!(
            validate_manifest(&m),
            Err(ManifestError::UnsortedOrDuplicatePaths)
        );
        m.files.swap(0, 1);
        assert_eq!(
            validate_manifest(&m),
            Err(ManifestError::UnsortedOrDuplicatePaths)
        );
    }

    #[test]
    fn rejects_traversal_and_non_data_paths() {
        let bad_paths = [
            "../evil.data",
            "data/../evil.data",
            "data\\evil.data",
            "/abs.data",
            "data/.hidden",
            "data/noext",
            "data//double.data",
        ];
        for bad in bad_paths {
            let mut m = sample_manifest();
            m.files = vec![DataFileEntry {
                path: bad.to_string(),
                content_hash: 0,
                byte_len: 0,
                entry_count: 0,
            }];
            assert_eq!(
                validate_manifest(&m),
                Err(ManifestError::InvalidPath(bad.to_string())),
                "{bad}"
            );
        }
        assert!(is_valid_data_path("data/armor.data"));
        assert!(is_valid_data_path("data/units.data"));
        assert!(is_valid_data_path("data/sub/maps/map1.data"));
    }

    #[test]
    fn rejects_non_canonical_and_reserved_windows_paths() {
        let bad_paths = [
            "data/Foo.data",
            "data/foo.DATA",
            "data/foo.json.data",
            "data/.. /evil.data",
            "data/.../x.data",
            "data/NUL.data",
            "data/CON.json",
            "data/con.data",
            "data/nul.data",
            "data/prn.data",
            "data/aux.data",
            "data/com1.data",
            "data/lpt9.data",
            "data/a\nb.data",
            "data/a\tb.data",
            "data/*.data",
            "data/a?.data",
            "data/trail .data",
            "data/.hidden.data",
            "data/.data",
            "data/-lead.data",
            "data/COM10.data",
            "data/foo.json/bar.data",
            "data/foo.data/bar.json",
            "data/foo.bar.data",
            "data/foo@bar.data",
        ];
        for bad in bad_paths {
            assert!(!is_valid_data_path(bad), "should reject {bad:?}");
        }
        // `com10` is not a reserved Windows device name and is valid lowercase canonical.
        assert!(is_valid_data_path("data/com10.data"));
        assert!(is_valid_data_path("data/com1_extra.data"));
        assert!(is_valid_data_path("data/sub_dir/map-1.json"));
        assert!(is_valid_data_path("data/_private/0.data"));

        // Case-varying duplicate paths are rejected outright by the path grammar.
        let mut m = sample_manifest();
        m.files[1].path = "data/Foo.data".to_string();
        assert_eq!(
            validate_manifest(&m),
            Err(ManifestError::InvalidPath("data/Foo.data".to_string()))
        );
        assert!(!is_valid_data_path("data/Foo.data"));
        assert!(is_valid_data_path("data/foo.data"));
    }
}
