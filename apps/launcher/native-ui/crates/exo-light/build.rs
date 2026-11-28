include!("../../build_res.rs");

fn main() {
    embed_exe_resources(&[ExeResourceSpec {
        bin: "exo-light-bench",
        file_description: "Exo Launcher lighting benchmark",
        internal_name: "exo-light-bench",
        original_filename: "exo-light-bench.exe",
        manifest_name: "ExoLauncher.LightBench",
        dpi_aware: false,
    }]);
}
