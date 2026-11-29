include!("../../build_res.rs");

fn main() {
    println!("cargo:rerun-if-changed=exo_apo.def");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
        println!("cargo:rustc-cdylib-link-arg=/DEF:{dir}\\exo_apo.def");
    }
    embed_exe_resources(&[
        ExeResourceSpec {
            bin: "exo-apo-helper",
            file_description: "Exo Launcher audio helper",
            internal_name: "exo-apo-helper",
            original_filename: "exo-apo-helper.exe",
            manifest_name: "ExoLauncher.AudioHelper",
            dpi_aware: false,
        },
        ExeResourceSpec {
            bin: "exo-audio-apo-bench",
            file_description: "Exo Launcher audio benchmark",
            internal_name: "exo-audio-apo-bench",
            original_filename: "exo-audio-apo-bench.exe",
            manifest_name: "ExoLauncher.AudioBench",
            dpi_aware: false,
        },
    ]);
}
