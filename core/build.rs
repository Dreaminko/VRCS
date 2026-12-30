use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(
        env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR must be set by Cargo"),
    );
    let dist_dir = manifest_dir
        .join("..")
        .join("apps")
        .join("desktop")
        .join("dist")
        .join("lan-display");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR must be set by Cargo"))
        .join("lan_display_web");

    println!("cargo::rerun-if-changed={}", dist_dir.display());

    let files = [
        ("index.html", "index.html"),
        ("assets/app.css", "app.css"),
        ("assets/app.js", "app.js"),
        ("assets/manifest.webmanifest", "manifest.webmanifest"),
        ("assets/icon.svg", "icon.svg"),
    ];

    fs::create_dir_all(&out_dir).expect("failed to create OUT_DIR/lan_display_web");

    for (src_rel, dst_name) in files {
        let src = dist_dir.join(src_rel);
        println!("cargo::rerun-if-changed={}", src.display());
        if !src.is_file() {
            panic!(
                "Missing built LAN display asset: {}\nRun `npm run build:lan-display` (or `npm run build:frontend`) from the repository root before building vrcs-core.",
                src.display()
            );
        }
        let dst = out_dir.join(dst_name);
        fs::copy(&src, &dst).unwrap_or_else(|err| {
            panic!(
                "failed to copy {} to {}: {err}",
                src.display(),
                dst.display()
            )
        });
    }
}
