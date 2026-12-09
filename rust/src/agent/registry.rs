// v1: backend/abilities/_registry.py

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde_json::Value;

use super::ability::Ability;

pub type DynAbility = Arc<dyn Ability>;

/// v1 `_load` imports every non-underscore module in the abilities directory and
/// walks `Ability.__subclasses__()`; Rust has no runtime subclass walk, so the
/// caller hands the concrete abilities to `Registry::load` in that same
/// (sorted-by-module) order.
#[derive(Clone, Default)]
pub struct Registry {
    order: Vec<String>,
    by_name: HashMap<String, DynAbility>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryError {
    NoName {
        class: String,
    },
    DuplicateName {
        name: String,
        class: String,
        other: String,
    },
    NoCategory {
        name: String,
        class: String,
    },
    AliasCollision {
        existing: String,
        name: String,
        alias: String,
    },
}

impl std::fmt::Display for RegistryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoName { class } => write!(
                f,
                "Ability {class} has no valid NAME; must be a non-empty string"
            ),
            Self::DuplicateName { name, class, other } => {
                write!(f, "Duplicate ability NAME '{name}' in {class} and {other}")
            }
            Self::NoCategory { name, class } => write!(
                f,
                "Ability '{name}' ({class}) is DISCOVERABLE but declares no CATEGORY; every discoverable ability must set one so it renders under a heading in the find_tools menu"
            ),
            Self::AliasCollision {
                existing,
                name,
                alias,
            } => write!(
                f,
                "Ability alias collision: abilities '{existing}' and '{name}' both normalize to alias '{alias}'"
            ),
        }
    }
}

impl std::error::Error for RegistryError {}

impl Registry {
    pub fn load(abilities: impl IntoIterator<Item = DynAbility>) -> Result<Self, RegistryError> {
        let mut registry = Self::default();
        for ability in abilities {
            let name = ability.name();
            if name.is_empty() {
                return Err(RegistryError::NoName {
                    class: ability.class_name(),
                });
            }
            if let Some(existing) = registry.by_name.get(&name) {
                return Err(RegistryError::DuplicateName {
                    name,
                    class: ability.class_name(),
                    other: existing.class_name(),
                });
            }
            // A discoverable tool with no CATEGORY would render under no heading in
            // the find_tools menu while still being activatable by name.
            if ability.discoverable() && ability.category().is_none() {
                return Err(RegistryError::NoCategory {
                    name,
                    class: ability.class_name(),
                });
            }
            registry.order.push(name.clone());
            registry.by_name.insert(name, ability);
        }
        Ok(registry)
    }

    /// v1 raises KeyError on a miss; `None` is the same signal for a Rust caller.
    pub fn get(&self, name: &str) -> Option<&DynAbility> {
        self.by_name.get(name)
    }

    pub fn all(&self) -> Vec<DynAbility> {
        self.order
            .iter()
            .filter_map(|name| self.by_name.get(name).cloned())
            .collect()
    }

    /// v1 `is_watchable_delegate`.
    pub fn is_watchable_delegate(&self, name: &str) -> bool {
        self.by_name.get(name).is_some_and(|a| a.is_delegate())
    }

    pub fn discoverable_names(&self) -> HashSet<String> {
        self.order
            .iter()
            .filter(|name| self.by_name[*name].discoverable())
            .cloned()
            .collect()
    }

    pub fn discovery_aliases(&self) -> Result<HashMap<String, String>, RegistryError> {
        let mut out: HashMap<String, String> = HashMap::new();
        for name in &self.order {
            let ability = &self.by_name[name];
            if !ability.discoverable() {
                continue;
            }
            let canonical = ability.name();
            let aliases = std::iter::once(canonical.clone())
                .chain(ability.searchable_as())
                .collect::<Vec<String>>();
            for alias in aliases {
                let norm = normalize(&alias);
                if norm.is_empty() {
                    continue;
                }
                if let Some(existing) = out.get(&norm).filter(|e| **e != canonical) {
                    return Err(RegistryError::AliasCollision {
                        existing: existing.clone(),
                        name: canonical,
                        alias: norm,
                    });
                }
                out.insert(norm, canonical.clone());
            }
        }
        Ok(out)
    }

    /// v1 `build_tools` — `active_tools` is `mp.active_tools`, the live roster for
    /// this ACT turn; `mcp` stands in for the `_mcp_*` proxy ability (a later wave).
    pub fn build_tools(&self, active_tools: &[String], mcp: &dyn McpProxy) -> Vec<Value> {
        let mut seen: HashSet<String> = HashSet::new();
        let mut result = Vec::new();

        for name in active_tools {
            if !seen.insert(name.clone()) {
                continue;
            }

            if name.starts_with("_mcp_") {
                match mcp.input_schema(name) {
                    Some(schema) => result.push(schema),
                    None => {
                        laravel::report(laravel::Error::msg(format!(
                            "[AbilityRegistry.build_tools] No MCP schema for '{name}'"
                        )));
                    }
                }
                continue;
            }

            let Some(ability) = self.by_name.get(name) else {
                laravel::report(laravel::Error::msg(format!(
                    "[AbilityRegistry.build_tools] No ability registered for '{name}'"
                )));
                continue;
            };
            result.push(ability.get_input_schema());
        }

        result
    }
}

/// v1 instantiates a fresh `_MCPAbility(name, mp=mp)` per turn; it is a later wave,
/// so the proxy's finished input schema is handed in.
pub trait McpProxy: Send + Sync {
    fn input_schema(&self, name: &str) -> Option<Value>;
}

/// v1 `re.sub(r"[^a-z0-9]+", " ", alias.lower()).strip()`.
fn normalize(alias: &str) -> String {
    let mut out = String::new();
    for ch in alias.to_lowercase().chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() {
            out.push(ch);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.trim().to_string()
}
