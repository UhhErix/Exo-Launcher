include!("../../build_res.rs");

fn main() {
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bin=exo-ui=/STACK:8388608");
    }
    embed_exe_resources(&[ExeResourceSpec {
        bin: "exo-ui",
        file_description: "Exo Launcher",
        internal_name: "exo-ui",
        original_filename: "exo-ui.exe",
        manifest_name: "ExoLauncher.UI",
        dpi_aware: true,
    }]);
}
