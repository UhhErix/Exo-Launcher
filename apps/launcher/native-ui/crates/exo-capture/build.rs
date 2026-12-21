include!("../../build_res.rs");

fn main() {
    embed_exe_resources(&[
        ExeResourceSpec {
            bin: "exo-capture",
            file_description: "Exo Launcher capture",
            internal_name: "exo-capture",
            original_filename: "exo-capture.exe",
            manifest_name: "ExoLauncher.Capture",
            dpi_aware: true,
            extra: &[],
        },
        ExeResourceSpec {
            bin: "exo-capture-bench",
            file_description: "Exo Launcher capture benchmark",
            internal_name: "exo-capture-bench",
            original_filename: "exo-capture-bench.exe",
            manifest_name: "ExoLauncher.CaptureBench",
            dpi_aware: false,
            extra: &[],
        },
    ]);
}
