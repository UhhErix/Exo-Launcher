include!("../../build_res.rs");

fn main() {
    embed_exe_resources(&[ExeResourceSpec {
        bin: "exo-gpu",
        file_description: "Exo Launcher GPU helper",
        internal_name: "exo-gpu",
        original_filename: "exo-gpu.exe",
        manifest_name: "ExoLauncher.Gpu",
        dpi_aware: false,
    }]);
}
