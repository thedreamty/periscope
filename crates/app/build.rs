use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let manifest_dir =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set"));
    let data_dir = manifest_dir.join("data");
    let ui_src_dir = data_dir.join("ui");
    let ui_out_dir = out_dir.join("ui");

    fs::create_dir_all(&ui_out_dir).expect("failed to create OUT_DIR/ui");

    let blp_files = [
        "window.blp",
        "devices_view.blp",
        "session_view.blp",
        "wireless_dialog.blp",
        "preferences_dialog.blp",
    ];

    for file in &blp_files {
        println!("cargo:rerun-if-changed=data/ui/{file}");
    }
    println!("cargo:rerun-if-changed=data/style.css");
    println!("cargo:rerun-if-changed=data/io.github.thedreamty.Periscope.svg");
    println!("cargo:rerun-if-changed=data/github-symbolic.svg");
    println!("cargo:rerun-if-changed=data/resources.gresource.xml");

    let blp_inputs: Vec<PathBuf> = blp_files.iter().map(|f| ui_src_dir.join(f)).collect();
    let status = Command::new("blueprint-compiler")
        .arg("batch-compile")
        .arg(&ui_out_dir)
        .arg(&ui_src_dir)
        .args(&blp_inputs)
        .status()
        .expect("failed to run blueprint-compiler (is it installed?)");
    assert!(status.success(), "blueprint-compiler failed");

    let gresource_out = out_dir.join("periscope.gresource");
    let status = Command::new("glib-compile-resources")
        .arg(format!("--sourcedir={}", data_dir.display()))
        .arg(format!("--sourcedir={}", out_dir.display()))
        .arg(format!("--target={}", gresource_out.display()))
        .arg(data_dir.join("resources.gresource.xml"))
        .status()
        .expect("failed to run glib-compile-resources (is glib2 installed?)");
    assert!(status.success(), "glib-compile-resources failed");
}
