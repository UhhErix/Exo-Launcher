include!("../../build_res.rs");

fn main() {
    embed_exe_resources(&[ExeResourceSpec {
        bin: "exo-launcher-setup",
        file_description: "Exo Launcher Setup",
        internal_name: "ExoSetup",
        original_filename: "ExoSetup.exe",
        manifest_name: "ExoLauncher.Setup",
        dpi_aware: true,
        // Exo's installer treats a running Setup that says this as one that takes the install lock
        // through its engine (exo-installer processes.rs).
        extra: &[("InstallLockProtocol", "owned")],
    }]);
    // The version as people read it, from apps/launcher/VERSION: 0.x shows as "Beta 0.x".
    let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let path = std::path::Path::new(&manifest).join("../../../VERSION");
    let version = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .trim()
        .to_string();
    let parts = parse_version_parts(&version);
    let label = if parts[0] == 0 && (parts[1] > 0 || parts[2] > 0) {
        format!("Beta {version}")
    } else {
        version
    };
    println!("cargo:rustc-env=EXO_LABEL={label}");
    println!("cargo:rerun-if-env-changed=EXO_LAUNCHER_SETUP_TEST_ROOT");
    if let Ok(root) = std::env::var("EXO_LAUNCHER_SETUP_TEST_ROOT") {
        println!("cargo:rustc-env=EXO_SETUP_TEST_ROOT={root}");
    }
}
