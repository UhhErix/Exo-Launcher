include!("../../build_res.rs");

fn main() {
    embed_exe_resources(&[ExeResourceSpec {
        bin: "exo-thermal-bench",
        file_description: "Exo Launcher thermal benchmark",
        internal_name: "exo-thermal-bench",
        original_filename: "exo-thermal-bench.exe",
        manifest_name: "ExoLauncher.ThermalBench",
        dpi_aware: false,
    }]);
}
