include!("../../build_res.rs");

fn main() {
    embed_exe_resources(&[ExeResourceSpec {
        bin: "exo-stores",
        file_description: "Exo Launcher store helper",
        internal_name: "exo-stores",
        original_filename: "exo-stores.exe",
        manifest_name: "ExoLauncher.Stores",
        dpi_aware: false,
    }]);
}
