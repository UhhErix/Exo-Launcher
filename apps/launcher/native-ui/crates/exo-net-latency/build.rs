include!("../../build_res.rs");

fn main() {
    embed_exe_resources(&[ExeResourceSpec {
        bin: "exo-net-latency-bench",
        file_description: "Exo Launcher network latency benchmark",
        internal_name: "exo-net-latency-bench",
        original_filename: "exo-net-latency-bench.exe",
        manifest_name: "ExoLauncher.NetLatencyBench",
        dpi_aware: false,
    }]);
}
