use map_compiler::compile_map_str;
use std::env;
use std::fs;
use std::path::Path;
use std::process;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() != 3 {
        eprintln!("Usage: {} <input.map> <output.json>", args[0]);
        process::exit(1);
    }

    let input_path = Path::new(&args[1]);
    let output_path = Path::new(&args[2]);

    let source = match fs::read_to_string(input_path) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("Failed to read '{}': {}", input_path.display(), err);
            process::exit(1);
        }
    };

    let fallback_name = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("compiled_arena");

    let compiled = match compile_map_str(&source, fallback_name) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("Failed to compile '{}': {}", input_path.display(), err);
            process::exit(1);
        }
    };

    let json = match compiled.to_json_pretty() {
        Ok(j) => j,
        Err(err) => {
            eprintln!("Failed to serialize ArenaDefinition JSON: {err}");
            process::exit(1);
        }
    };

    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(err) = fs::create_dir_all(parent) {
                eprintln!(
                    "Failed to create output directory '{}': {}",
                    parent.display(),
                    err
                );
                process::exit(1);
            }
        }
    }

    if let Err(err) = fs::write(output_path, json) {
        eprintln!("Failed to write '{}': {}", output_path.display(), err);
        process::exit(1);
    }

    println!(
        "[map-compiler] compiled '{}' -> '{}' (arena=\"{}\", brushes={}, discarded={}, spawns={}, lights={}, landmarks={})",
        input_path.display(),
        output_path.display(),
        compiled.arena.name,
        compiled.arena.brushes.len(),
        compiled.discarded_brushes,
        compiled.spawns.len(),
        compiled.lights.len(),
        compiled.landmarks.len()
    );
}
