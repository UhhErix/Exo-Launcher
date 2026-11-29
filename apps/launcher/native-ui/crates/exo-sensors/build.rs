include!("../../build_res.rs");

fn main() {
    embed_exe_resources(&[ExeResourceSpec {
        bin: "exo-sensors",
        file_description: "Exo Launcher hardware sensors",
        internal_name: "exo-sensors",
        original_filename: "exo-sensors.exe",
        manifest_name: "ExoLauncher.Sensors",
        dpi_aware: false,
    }]);
}
