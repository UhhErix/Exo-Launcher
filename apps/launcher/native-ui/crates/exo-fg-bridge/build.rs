include!("../../build_res.rs");

fn main() {
    embed_exe_resources(&[ExeResourceSpec {
        bin: "exo-fg-bridge-bench",
        file_description: "Exo Launcher frame generation benchmark",
        internal_name: "exo-fg-bridge-bench",
        original_filename: "exo-fg-bridge-bench.exe",
        manifest_name: "ExoLauncher.FgBridgeBench",
        dpi_aware: false,
    }]);
}
