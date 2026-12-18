#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::env;
use std::path::{Path, PathBuf};

use pet_core::species::SpeciesRegistry;
use pet_win::host::WindowsHost;

fn resolve_assets_dir(explicit: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(dir) = explicit {
        if dir.is_dir() {
            return Ok(dir);
        }
        return Err(format!("Assets directory not found: {}", dir.display()));
    }

    if let Ok(cwd) = env::current_dir() {
        let cand = cwd.join("assets");
        if cand.join("species").is_dir() {
            return Ok(cand);
        }
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(parent) = exe.parent() {
            for anc in [
                parent,
                parent.parent().unwrap_or(parent),
                parent.parent().and_then(|p| p.parent()).unwrap_or(parent),
            ] {
                let cand = anc.join("assets");
                if cand.join("species").is_dir() {
                    return Ok(cand);
                }
            }
        }
    }
    if let Some(root) = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
    {
        let cand = root.join("assets");
        if cand.join("species").is_dir() {
            return Ok(cand);
        }
    }
    Err("Could not locate 'assets/species' directory.".into())
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    let mut species = "cat".to_string();
    let mut skin: Option<String> = None;
    let mut assets_arg: Option<PathBuf> = None;
    let mut smoke_test = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--species" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    species = v.clone();
                }
            }
            "--skin" => {
                i += 1;
                skin = args.get(i).cloned();
            }
            "--pet" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    species = v.clone();
                    skin = None;
                }
            }
            "--assets" => {
                i += 1;
                assets_arg = args.get(i).map(PathBuf::from);
            }
            "--smoke-test" => {
                smoke_test = true;
            }
            other => return Err(format!("Unknown argument: {other}")),
        }
        i += 1;
    }

    let assets_dir = resolve_assets_dir(assets_arg)?;
    let mut registry = SpeciesRegistry::with_builtin_brains();
    registry.load_from_assets(&assets_dir)?;

    let mut host = WindowsHost::new(registry, &assets_dir, &species, skin.as_deref())?;

    if smoke_test {
        host.smoke_test()?;
    } else {
        host.run()?;
    }
    Ok(())
}

fn main() {
    let is_smoke_test = env::args().any(|arg| arg == "--smoke-test");
    if let Err(err) = run() {
        eprintln!("Error: {err}");
        if !is_smoke_test {
            pet_win::show_error_dialog("Desktop Pet", &err);
        }
        std::process::exit(1);
    }
}
