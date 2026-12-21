include!("../../build_res.rs");

fn main() {
    embed_exe_resources(&[ExeResourceSpec {
        bin: "exo-installer",
        file_description: "Exo Launcher Setup",
        internal_name: "exo-installer",
        original_filename: "exo-installer.exe",
        manifest_name: "ExoLauncher.Installer",
        dpi_aware: true,
        extra: &[],
    }]);
}
