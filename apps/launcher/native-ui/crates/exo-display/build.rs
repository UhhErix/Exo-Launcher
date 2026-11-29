include!("../../build_res.rs");

fn main() {
    embed_exe_resources(&[ExeResourceSpec {
        bin: "exo-display-bench",
        file_description: "Exo Launcher display benchmark",
        internal_name: "exo-display-bench",
        original_filename: "exo-display-bench.exe",
        manifest_name: "ExoLauncher.DisplayBench",
        dpi_aware: false,
    }]);
}
