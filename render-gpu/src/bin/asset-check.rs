//! Check kit pieces against the asset spec (`ASSETS.md`).
//!
//! ```text
//! asset-check [--kind <kind>] [--quiet] <file.glb or folder>...
//! ```
//!
//! Folders are searched for `.glb` files (not recursively). `--kind` checks
//! budgets as that kind where a piece has no sidecar to say (tree, palm,
//! shrub, groundcover, rock, prop, roadside, building-module, building).
//! `--quiet` prints only pieces with errors. Exits 1 if any piece fails.

use render_gpu::assets::{Kind, Piece, Sidecar, check};
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut files: Vec<PathBuf> = Vec::new();
    let mut as_kind = None;
    let mut quiet = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--kind" => {
                let k = args.next().unwrap_or_default();
                match serde_json::from_value::<Kind>(serde_json::Value::String(k.clone())) {
                    Ok(k) => as_kind = Some(k),
                    Err(_) => {
                        eprintln!("unknown kind {k}");
                        return ExitCode::from(2);
                    }
                }
            }
            "--quiet" => quiet = true,
            "-h" | "--help" => {
                eprintln!("asset-check [--kind <kind>] [--quiet] <file.glb or folder>...");
                return ExitCode::SUCCESS;
            }
            _ => {
                let p = PathBuf::from(&a);
                if p.is_dir() {
                    let mut found: Vec<PathBuf> = std::fs::read_dir(&p)
                        .map(|d| d.flatten().map(|e| e.path()).collect())
                        .unwrap_or_default();
                    found.retain(|f| f.extension().is_some_and(|x| x.eq_ignore_ascii_case("glb")));
                    found.sort();
                    files.extend(found);
                } else {
                    files.push(p);
                }
            }
        }
    }
    if files.is_empty() {
        eprintln!("no .glb files given");
        return ExitCode::from(2);
    }

    let (mut passed, mut failed, mut warned) = (0, 0, 0);
    for f in &files {
        let piece = match Piece::load(f) {
            Ok(p) => p,
            Err(e) => {
                println!("{}: FAIL\n  error: {e}", f.display());
                failed += 1;
                continue;
            }
        };
        let side = Sidecar::read(f);
        let r = check::check(&piece, &side, as_kind);
        if r.ok() {
            passed += 1;
        } else {
            failed += 1;
        }
        if !r.warnings.is_empty() {
            warned += 1;
        }
        if quiet && r.ok() {
            continue;
        }
        let verdict = match (r.ok(), r.warnings.is_empty()) {
            (false, _) => "FAIL",
            (true, false) => "ok, with warnings",
            (true, true) => "ok",
        };
        println!("{}: {verdict}", piece.name);
        for l in &r.levels {
            println!("  {l}");
        }
        for e in &r.errors {
            println!("  error: {e}");
        }
        for w in &r.warnings {
            println!("  warning: {w}");
        }
    }
    println!(
        "\n{} pieces: {passed} pass, {failed} fail, {warned} with warnings",
        files.len()
    );
    if failed > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
