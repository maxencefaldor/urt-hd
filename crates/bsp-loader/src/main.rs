use bsp_loader::{load_map_file_with_options, BspLoadOptions, DEFAULT_PATCH_SUBDIV};
use std::env;
use std::fs;
use std::path::Path;
use std::process;

fn print_usage(program: &str) {
    eprintln!(
        "Usage: {program} <input.bsp|input.pk3> <output.json> [--map <name>] [--patch-subdiv <n>] [--pretty]"
    );
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        print_usage(&args[0]);
        process::exit(1);
    }

    let input_path = Path::new(&args[1]);
    let output_path = Path::new(&args[2]);
    let mut map_filter: Option<String> = None;
    let mut patch_subdiv: usize = DEFAULT_PATCH_SUBDIV;
    let mut pretty = false;

    let mut i = 3;
    while i < args.len() {
        match args[i].as_str() {
            "--map" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("Missing value for --map");
                    process::exit(1);
                }
                map_filter = Some(args[i].clone());
            }
            "--patch-subdiv" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("Missing value for --patch-subdiv");
                    process::exit(1);
                }
                patch_subdiv = match args[i].parse::<usize>() {
                    Ok(v) if v >= 1 => v,
                    _ => {
                        eprintln!("Invalid --patch-subdiv value '{}': expected integer >= 1", args[i]);
                        process::exit(1);
                    }
                };
            }
            "--pretty" => {
                pretty = true;
            }
            other => {
                eprintln!("Unknown argument: {other}");
                print_usage(&args[0]);
                process::exit(1);
            }
        }
        i += 1;
    }

    let options = BspLoadOptions {
        patch_subdivisions: patch_subdiv,
    };

    let loaded = match load_map_file_with_options(input_path, map_filter.as_deref(), options) {
        Ok(m) => m,
        Err(err) => {
            eprintln!("Failed to load '{}': {err}", input_path.display());
            process::exit(1);
        }
    };

    let json = if pretty {
        serde_json::to_string_pretty(&loaded)
    } else {
        serde_json::to_string(&loaded)
    };
    let json = match json {
        Ok(s) => s,
        Err(err) => {
            eprintln!("Failed to serialize LoadedBspMap JSON: {err}");
            process::exit(1);
        }
    };

    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(err) = fs::create_dir_all(parent) {
                eprintln!(
                    "Failed to create output directory '{}': {err}",
                    parent.display()
                );
                process::exit(1);
            }
        }
    }

    if let Err(err) = fs::write(output_path, &json) {
        eprintln!("Failed to write '{}': {err}", output_path.display());
        process::exit(1);
    }

    let s = &loaded.stats;
    println!(
        "[bsp-loader] '{}' -> '{}' (map=\"{}\", brushes={}/{}, liquids={}, push={}, tris={}, verts={}, meshes={}, shaders={}, patches={}, spawns={}, teleporters={}, hurt_triggers={}, lightmaps={}/{} atlas={}x{} png_b64={}B, json_bytes={})",
        input_path.display(),
        output_path.display(),
        loaded.map_name,
        s.collision_brushes,
        s.world_raw_brushes,
        s.liquid_volume_count,
        s.push_trigger_count,
        s.total_triangles,
        s.total_vertices,
        s.render_mesh_batches,
        loaded.shader_names.len(),
        s.patch_faces,
        s.spawn_count,
        s.teleporter_count,
        s.hurt_trigger_count,
        s.lightmap_used_pages,
        s.lightmap_count,
        loaded.lightmap_atlas_width,
        loaded.lightmap_atlas_height,
        loaded.lightmap_atlas_png_b64.len(),
        json.len()
    );
}
