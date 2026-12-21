include!("../../build_res.rs");

fn main() {
    embed_exe_resources(&[ExeResourceSpec {
        bin: "exo-delta",
        file_description: "Exo Launcher delta packager",
        internal_name: "exo-delta",
        original_filename: "exo-delta.exe",
        manifest_name: "ExoLauncher.Delta",
        dpi_aware: false,
        extra: &[],
    }]);
}
