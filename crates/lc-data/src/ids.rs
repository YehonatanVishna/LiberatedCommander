// SPDX-License-Identifier: GPL-3.0-or-later
//! Typed string identifier newtypes for `.data` schemas.

use std::fmt;

use serde::{Deserialize, Serialize};

macro_rules! string_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn new(raw: impl Into<String>) -> Self {
                Self(raw.into())
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self(value.to_string())
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self(value)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

string_id!(
    /// Object template identifier (e.g. `CoalitionMBT`).
    TemplateId
);
string_id!(
    /// Weapon template identifier (e.g. `Wep_CoalitionCannon`).
    WeaponId
);
string_id!(
    /// Armor profile identifier (e.g. `ArmorStructure`).
    ArmorId
);
string_id!(
    /// Locomotor profile identifier (e.g. `LocoTank`).
    LocomotorId
);
string_id!(
    /// Player upgrade identifier (e.g. `Upgrade_CoalitionRadar`).
    UpgradeId
);
string_id!(
    /// Science identifier (e.g. `SCIENCE_COA_RECON`).
    ScienceId
);
string_id!(
    /// Special power identifier (e.g. `SP_OrbitalBeam`).
    PowerId
);
string_id!(
    /// ObjectCreationList identifier (e.g. `OCL_ParadropCoalition`).
    OclId
);
string_id!(
    /// FXList identifier (e.g. `FX_ExplosionLarge`).
    FxListId
);
string_id!(
    /// CommandSet identifier (e.g. `CS_CoalitionHQ`).
    CommandSetId
);
string_id!(
    /// CommandButton identifier (e.g. `Command_Sell`).
    CommandButtonId
);
string_id!(
    /// Localization string key (e.g. `OBJECT:CoalitionMBT`).
    StringKey
);
string_id!(
    /// Free-form string key/identifier reference (not necessarily in strings_en.data).
    StringKeyLike
);
string_id!(
    /// Canonical lowercase map identifier (e.g. `emerald_crossing`).
    MapId
);
string_id!(
    /// Audio event key (e.g. `sfx_cannon_heavy`).
    AudioEventId
);
string_id!(
    /// Mapped image name (e.g. `Cam_SH_Flag`).
    MappedImageId
);
string_id!(
    /// Damage type key (e.g. `ARMOR_PIERCING`).
    DamageTypeId
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newtypes_roundtrip_and_display() {
        let id = TemplateId::new("CoalitionMBT");
        assert_eq!(id.as_str(), "CoalitionMBT");
        assert_eq!(id.to_string(), "CoalitionMBT");
        assert_eq!(id, TemplateId::from("CoalitionMBT"));
        assert_eq!(id, TemplateId::from("CoalitionMBT".to_string()));
        let json = serde_json::to_string(&id).map_err(|e| e.to_string());
        assert_eq!(json.as_deref(), Ok("\"CoalitionMBT\""));
        let parsed: Result<TemplateId, _> = serde_json::from_str("\"CoalitionMBT\"");
        assert_eq!(parsed.ok(), Some(id));
    }
}
