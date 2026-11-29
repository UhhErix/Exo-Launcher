include!("../../build_res.rs");

fn main() {
    embed_exe_resources(&[ExeResourceSpec {
        bin: "exo-flow",
        file_description: "Exo Launcher flow helper",
        internal_name: "exo-flow",
        original_filename: "exo-flow.exe",
        manifest_name: "ExoLauncher.Flow",
        dpi_aware: true,
    }]);
}
