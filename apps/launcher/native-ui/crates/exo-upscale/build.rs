include!("../../build_res.rs");

fn main() {
    embed_exe_resources(&[ExeResourceSpec {
        bin: "exo-upscale",
        file_description: "Exo Launcher upscaler helper",
        internal_name: "exo-upscale",
        original_filename: "exo-upscale.exe",
        manifest_name: "ExoLauncher.Upscale",
        dpi_aware: false,
    }]);
}
