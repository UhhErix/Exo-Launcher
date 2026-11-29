include!("../../build_res.rs");

fn main() {
    embed_exe_resources(&[
        ExeResourceSpec {
            bin: "exo-shaders-service",
            file_description: "Exo Launcher shaders service",
            internal_name: "ExoShaders.Service",
            original_filename: "ExoShaders.Service.exe",
            manifest_name: "ExoLauncher.ShadersService",
            dpi_aware: false,
        },
        ExeResourceSpec {
            bin: "exo-shaders-bench",
            file_description: "Exo Launcher shaders benchmark",
            internal_name: "exo-shaders-bench",
            original_filename: "exo-shaders-bench.exe",
            manifest_name: "ExoLauncher.ShadersBench",
            dpi_aware: false,
        },
    ]);
}
