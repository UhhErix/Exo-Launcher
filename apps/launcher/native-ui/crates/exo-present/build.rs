include!("../../build_res.rs");

fn main() {
    embed_exe_resources(&[ExeResourceSpec {
        bin: "exo-present-bench",
        file_description: "Exo Launcher present benchmark",
        internal_name: "exo-present-bench",
        original_filename: "exo-present-bench.exe",
        manifest_name: "ExoLauncher.PresentBench",
        dpi_aware: false,
    }]);
}
