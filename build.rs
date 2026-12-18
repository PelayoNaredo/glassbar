//! Embeds the application manifest (see `packaging/glassbar.manifest`).

use std::path::Path;

fn main() {
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    let manifest = Path::new(&var("CARGO_MANIFEST_DIR")).join("packaging").join("glassbar.manifest");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", manifest.display());
    match var("CARGO_CFG_TARGET_ENV").as_str() {
        "msvc" => {
            println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
            println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:NO");
            println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());
        }
        // GCC links a `default-manifest.o` of its own: ours takes its place. `windres` comes with the
        // MinGW that links; without it the app works the same, with more memory
        "gnu" => {
            let out = var("OUT_DIR");
            let (rc, obj) = (Path::new(&out).join("glassbar.rc"), Path::new(&out).join("default-manifest.o"));
            let text = format!("1 24 \"{}\"\n", manifest.display().to_string().replace('\\', "/"));
            let done = std::fs::write(&rc, text).is_ok() && std::process::Command::new("windres").arg(&rc).arg("-O").arg("coff").arg("-o").arg(&obj).status().is_ok_and(|s| s.success());
            if done { println!("cargo:rustc-link-arg-bins=-B{out}"); } else { println!("cargo:warning=windres not found: the manifest is not embedded"); }
        }
        _ => {}
    }
}
