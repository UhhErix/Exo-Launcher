include!("../../build_res.rs");

fn main() {
    embed_exe_resources(&[ExeResourceSpec {
        bin: "exo-power-guard",
        file_description: "Exo Launcher power guard",
        internal_name: "exo-power-guard",
        original_filename: "exo-power-guard.exe",
        manifest_name: "ExoLauncher.PowerGuard",
        dpi_aware: false,
    }]);
}
