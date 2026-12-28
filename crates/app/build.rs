fn main() {
    // Lets Rust build before the interface does (`npm run build` in `ui`).
    std::fs::create_dir_all("ui/dist").expect("creating ui/dist");
    println!("cargo::rerun-if-changed=ui/dist");
    tauri_build::build();
}
