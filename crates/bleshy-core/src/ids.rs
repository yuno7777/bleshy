//! Stable, prefixed, strongly typed identifiers for all engine entities.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;
use uuid::Uuid;

/// Deterministic UUID v5 namespace for Bleshy named IDs.
pub const BLESHY_NAMESPACE: Uuid = Uuid::from_bytes([
    0x6b, 0x6c, 0x65, 0x73, 0x68, 0x79, 0x41, 0x31, 0x89, 0xab, 0xcd, 0xef, 0x01, 0x23, 0x45, 0x67,
]);

macro_rules! define_typed_id {
    ($name:ident, $prefix:literal, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(Uuid);

        impl $name {
            /// Prefix string used during formatting and JSON serialization.
            pub const PREFIX: &'static str = $prefix;

            /// Create a new random v4 identifier.
            pub fn new() -> Self {
                Self(Uuid::new_v4())
            }

            /// Create a deterministic v5 identifier from a stable human/agent name.
            pub fn deterministic(name: &str) -> Self {
                let mut input = String::with_capacity($prefix.len() + 1 + name.len());
                input.push_str($prefix);
                input.push(':');
                input.push_str(name);
                Self(Uuid::new_v5(&BLESHY_NAMESPACE, input.as_bytes()))
            }

            /// Wrap an existing UUID.
            pub const fn from_uuid(uuid: Uuid) -> Self {
                Self(uuid)
            }

            /// Access the inner UUID.
            pub const fn as_uuid(&self) -> Uuid {
                self.0
            }

            /// Short 8-character hex suffix suitable for compact log summaries.
            pub fn short(&self) -> String {
                let s = self.0.simple().to_string();
                format!("{}_{}", $prefix, &s[..8])
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}_{}", $prefix, self.0)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({}_{})", stringify!($name), $prefix, self.0)
            }
        }

        impl FromStr for $name {
            type Err = String;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                let expected = concat!($prefix, "_");
                let raw = s.strip_prefix(expected).ok_or_else(|| {
                    format!(
                        "expected identifier starting with '{}', got '{}'",
                        expected, s
                    )
                })?;
                let uuid =
                    Uuid::parse_str(raw).map_err(|e| format!("invalid UUID in '{}': {}", s, e))?;
                Ok(Self(uuid))
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(&self.to_string())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let s = String::deserialize(deserializer)?;
                s.parse::<Self>().map_err(serde::de::Error::custom)
            }
        }
    };
}

define_typed_id!(
    AssetId,
    "ast",
    "Stable identifier for a persisted Bleshy asset."
);
define_typed_id!(SceneId, "scn", "Stable identifier for a Bleshy scene.");
define_typed_id!(
    ObjectId,
    "obj",
    "Stable identifier for a scene graph object."
);
define_typed_id!(MeshId, "msh", "Stable identifier for a mesh resource.");
define_typed_id!(
    MaterialId,
    "mat",
    "Stable identifier for a material definition or instance."
);
define_typed_id!(
    TextureId,
    "tex",
    "Stable identifier for a texture resource."
);
define_typed_id!(
    OperationId,
    "op",
    "Stable identifier for a command execution."
);
define_typed_id!(
    CheckpointId,
    "chk",
    "Stable identifier for a transactional checkpoint."
);

/// Monotonic revision counter for resources and scenes.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub struct RevisionId(pub u64);

impl RevisionId {
    /// Initial revision (0).
    pub const ZERO: Self = Self(0);

    /// Increment and return the next revision.
    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }

    /// Raw numeric value.
    #[must_use]
    pub const fn value(self) -> u64 {
        self.0
    }
}

impl fmt::Display for RevisionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "rev:{}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_id_roundtrip_and_prefix_isolation() {
        let obj = ObjectId::deterministic("helmet_visor");
        let obj2 = ObjectId::deterministic("helmet_visor");
        assert_eq!(obj, obj2);

        let json = serde_json::to_string(&obj).expect("serialize");
        assert!(json.starts_with("\"obj_"));
        let decoded: ObjectId = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(obj, decoded);

        // Cross-type deserialization must fail cleanly.
        let wrong: Result<MaterialId, _> = serde_json::from_str(&json);
        assert!(wrong.is_err());
    }
}
