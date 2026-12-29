fn main() {
    let mut attributes = tauri_build::Attributes::new();
    // Data per app needs administrator rights. Debug builds go without, so tests and `tauri dev` run normally.
    if std::env::var("PROFILE").as_deref() == Ok("release") {
        let windows = tauri_build::WindowsAttributes::new().app_manifest(include_str!("admin.manifest"));
        attributes = attributes.windows_attributes(windows);
    }
    println!("cargo:rerun-if-changed=admin.manifest");
    tauri_build::try_build(attributes).expect("build script failed");
}
