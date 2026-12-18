pub mod corgi;
pub mod manifest;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

use crate::atlas::LoadedSkin;
use crate::behaviors::AudioCommand;
pub use manifest::*;

/// Optional per-species custom logic hook. Most species use `DefaultBrain` via `species.toml`.
pub trait SpeciesBrain: Send + Sync {
    fn id(&self) -> &str;

    fn on_user_return(&self) -> Option<(String, Option<AudioCommand>)> {
        None
    }
}

pub struct DefaultBrain {
    species_id: String,
}

impl DefaultBrain {
    pub fn new(species_id: impl Into<String>) -> Self {
        Self {
            species_id: species_id.into(),
        }
    }
}

impl SpeciesBrain for DefaultBrain {
    fn id(&self) -> &str {
        &self.species_id
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetVariant {
    pub id: String,
    pub species_id: String,
    pub skin_id: String,
    pub display_name: String,
}

#[derive(Clone)]
pub struct SkinEntry {
    pub id: String,
    pub dir: PathBuf,
}

pub struct SpeciesEntry {
    pub manifest: SpeciesManifest,
    pub dir: PathBuf,
    pub brain: Arc<dyn SpeciesBrain>,
    skins: Mutex<Vec<SkinEntry>>,
    skin_cache: Mutex<BTreeMap<String, Weak<LoadedSkin>>>,
    #[allow(dead_code)]
    pinned_skins: Mutex<Vec<Arc<LoadedSkin>>>,
}

impl SpeciesEntry {
    pub fn variant_display_name(&self, skin_id: &str) -> String {
        if let Some(name) = self.manifest.skin_names.get(skin_id) {
            return name.clone();
        }
        if self.list_skins().len() <= 1 {
            return self.manifest.display_name.clone();
        }
        format!("{} ({})", self.manifest.display_name, skin_id)
    }

    pub fn list_skins(&self) -> Vec<SkinEntry> {
        if self.dir.as_os_str().is_empty() {
            return self
                .skins
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
        }
        let found = discover_skins(&self.dir, &self.manifest.default_skin);
        if let Ok(mut guard) = self.skins.lock() {
            *guard = found.clone();
        }
        found
    }

    pub fn load_skin(&self, skin_id: Option<&str>) -> Result<(String, Arc<LoadedSkin>), String> {
        let skins = self.list_skins();
        if skins.is_empty() {
            return Err(format!(
                "No baked skins found under {}/skins",
                self.dir.display()
            ));
        }
        let target = match skin_id {
            Some(id) => skins
                .iter()
                .find(|s| s.id == id)
                .ok_or_else(|| format!("Skin '{id}' not found for species '{}'", self.manifest.id))?,
            None => skins
                .iter()
                .find(|s| s.id == self.manifest.default_skin)
                .unwrap_or(&skins[0]),
        };

        if let Ok(cache) = self.skin_cache.lock() {
            if let Some(weak) = cache.get(&target.id) {
                if let Some(loaded) = weak.upgrade() {
                    return Ok((target.id.clone(), loaded));
                }
            }
        }

        let loaded = Arc::new(LoadedSkin::load(&target.dir)?);
        if let Ok(mut cache) = self.skin_cache.lock() {
            cache.insert(target.id.clone(), Arc::downgrade(&loaded));
        }
        Ok((target.id.clone(), loaded))
    }
}

pub struct SpeciesRegistry {
    entries: BTreeMap<String, Arc<SpeciesEntry>>,
    custom_brains: BTreeMap<String, Arc<dyn SpeciesBrain>>,
}

impl SpeciesRegistry {
    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
            custom_brains: BTreeMap::new(),
        }
    }

    pub fn with_builtin_brains() -> Self {
        let mut reg = Self::new();
        reg.register_brain(Arc::new(corgi::CorgiBrain));
        reg
    }

    pub fn register_brain(&mut self, brain: Arc<dyn SpeciesBrain>) {
        self.custom_brains.insert(brain.id().to_string(), brain);
    }

    pub fn load_from_assets(&mut self, assets_dir: &Path) -> Result<(), String> {
        let species_root = assets_dir.join("species");
        if !species_root.is_dir() {
            return Err(format!(
                "Missing species directory: {}",
                species_root.display()
            ));
        }
        let read_dir = fs::read_dir(&species_root)
            .map_err(|e| format!("Cannot read {}: {e}", species_root.display()))?;

        for entry in read_dir.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let manifest_path = dir.join("species.toml");
            if !manifest_path.is_file() {
                continue;
            }
            let text = fs::read_to_string(&manifest_path)
                .map_err(|e| format!("Failed reading {}: {e}", manifest_path.display()))?;
            let manifest: SpeciesManifest = toml::from_str(&text)
                .map_err(|e| format!("Invalid {}: {e}", manifest_path.display()))?;
            let brain = self
                .custom_brains
                .get(&manifest.id)
                .cloned()
                .unwrap_or_else(|| Arc::new(DefaultBrain::new(manifest.id.clone())));
            let skins = discover_skins(&dir, &manifest.default_skin);
            self.entries.insert(
                manifest.id.clone(),
                Arc::new(SpeciesEntry {
                    manifest,
                    dir,
                    brain,
                    skins: Mutex::new(skins),
                    skin_cache: Mutex::new(BTreeMap::new()),
                    pinned_skins: Mutex::new(Vec::new()),
                }),
            );
        }
        if self.entries.is_empty() {
            return Err(format!(
                "No valid species manifests found in {}",
                species_root.display()
            ));
        }
        Ok(())
    }

    pub fn register_in_memory(&mut self, manifest: SpeciesManifest, skin: Arc<LoadedSkin>) {
        let id = manifest.id.clone();
        let default_skin = manifest.default_skin.clone();
        let brain = self
            .custom_brains
            .get(&id)
            .cloned()
            .unwrap_or_else(|| Arc::new(DefaultBrain::new(id.clone())));
        let mut cache = BTreeMap::new();
        cache.insert(default_skin.clone(), Arc::downgrade(&skin));
        self.entries.insert(
            id,
            Arc::new(SpeciesEntry {
                manifest,
                dir: PathBuf::new(),
                brain,
                skins: Mutex::new(vec![SkinEntry {
                    id: default_skin,
                    dir: PathBuf::new(),
                }]),
                skin_cache: Mutex::new(cache),
                pinned_skins: Mutex::new(vec![skin]),
            }),
        );
    }

    pub fn get(&self, id: &str) -> Option<&Arc<SpeciesEntry>> {
        self.entries.get(id)
    }

    pub fn all(&self) -> impl Iterator<Item = &Arc<SpeciesEntry>> {
        self.entries.values()
    }

    pub fn list_variants(&self) -> Vec<PetVariant> {
        let mut variants = Vec::new();
        for sp in self.entries.values() {
            for skin in sp.list_skins() {
                variants.push(PetVariant {
                    id: format!("{}/{}", sp.manifest.id, skin.id),
                    species_id: sp.manifest.id.clone(),
                    skin_id: skin.id.clone(),
                    display_name: sp.variant_display_name(&skin.id),
                });
            }
        }
        variants
    }

    pub fn resolve_variant(
        &self,
        variant_or_species: &str,
        explicit_skin: Option<&str>,
    ) -> Result<(Arc<SpeciesEntry>, String, Arc<LoadedSkin>), String> {
        let (species_id, skin_id) = if let Some((sp, sk)) = variant_or_species.split_once('/') {
            (sp, Some(sk))
        } else {
            (variant_or_species, explicit_skin)
        };
        let species = self
            .get(species_id)
            .ok_or_else(|| format!("Không tìm thấy loài '{species_id}'"))?
            .clone();
        let (resolved_skin_id, loaded_skin) = species.load_skin(skin_id)?;
        Ok((species, resolved_skin_id, loaded_skin))
    }
}

impl Default for SpeciesRegistry {
    fn default() -> Self {
        Self::new()
    }
}

fn discover_skins(species_dir: &Path, default_skin: &str) -> Vec<SkinEntry> {
    let skins_dir = species_dir.join("skins");
    let Ok(rd) = fs::read_dir(&skins_dir) else {
        return Vec::new();
    };
    let mut list: Vec<SkinEntry> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.is_dir() && p.join("atlas.png").is_file() && p.join("atlas.toml").is_file() {
                let id = p.file_name()?.to_string_lossy().to_string();
                Some(SkinEntry { id, dir: p })
            } else {
                None
            }
        })
        .collect();
    list.sort_by(|a, b| {
        let ad = a.id != default_skin;
        let bd = b.id != default_skin;
        ad.cmp(&bd).then_with(|| a.id.to_lowercase().cmp(&b.id.to_lowercase()))
    });
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cat_manifest_and_arbitrary_new_species_toml() {
        let cat_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("assets")
            .join("species")
            .join("cat")
            .join("species.toml");
        let text = fs::read_to_string(&cat_path).expect("cat species.toml exists");
        let cat: SpeciesManifest = toml::from_str(&text).expect("valid cat species.toml");
        assert_eq!(cat.id, "cat");
        assert!(cat.capabilities.has("climb_wall"));
        assert_eq!(cat.personality.toys.len(), 2);

        let custom_toml = r#"
id = "corgi"
display_name = "Chó Corgi"
default_skin = "classic"
base_size = [150, 130]

[capabilities]
locomotion = ["walk", "run", "jump_window"]
can_pounce_laser = true

[personality]
quips = ["Gâu gâu!"]
"#;
        let corgi: SpeciesManifest = toml::from_str(custom_toml).expect("valid dog manifest");
        assert_eq!(corgi.id, "corgi");
        assert!(corgi.capabilities.has("run"));
        assert!(!corgi.capabilities.has("climb_wall"));
    }

    #[test]
    fn loads_real_corgi_species_and_both_skins() {
        let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("assets");
        let mut reg = SpeciesRegistry::with_builtin_brains();
        reg.load_from_assets(&assets).expect("load assets");
        let corgi = reg.get("corgi").expect("corgi species registered");
        assert_eq!(corgi.manifest.display_name, "Chó Corgi");
        let skins = corgi.list_skins();
        assert!(skins.iter().any(|s| s.id == "classic"));
        assert!(skins.iter().any(|s| s.id == "tricolor"));
        assert!(corgi.load_skin(Some("classic")).is_ok());
        assert!(corgi.load_skin(Some("tricolor")).is_ok());
    }

    #[test]
    fn flat_variant_catalog_lists_and_resolves_across_species() {
        let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("assets");
        let mut reg = SpeciesRegistry::with_builtin_brains();
        reg.load_from_assets(&assets).expect("load assets");
        let variants = reg.list_variants();
        assert_eq!(variants.len(), 4);
        assert!(variants.iter().any(|v| v.id == "cat/meo_01" && v.display_name == "Mèo 01"));
        assert!(variants.iter().any(|v| v.id == "cat/master_sheet" && v.display_name == "Mèo Cam"));
        assert!(variants.iter().any(|v| v.id == "corgi/classic" && v.display_name == "Corgi Vàng"));
        assert!(variants.iter().any(|v| v.id == "corgi/tricolor" && v.display_name == "Corgi 3 Màu"));

        let (sp, skin_id, _) = reg.resolve_variant("corgi/tricolor", None).expect("resolve corgi/tricolor");
        assert_eq!(sp.manifest.id, "corgi");
        assert_eq!(skin_id, "tricolor");
    }
}
