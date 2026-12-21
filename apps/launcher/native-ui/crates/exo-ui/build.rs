include!("../../build_res.rs");

const DELAYLOAD_DLLS: &[&str] = &[
    "uiautomationcore.dll",
    "mfplat.dll",
    "winhttp.dll",
    "wevtapi.dll",
    "pdh.dll",
    "setupapi.dll",
    "propsys.dll",
    "powrprof.dll",
    "iphlpapi.dll",
    "comctl32.dll",
    "shell32.dll",
    "ole32.dll",
    "oleaut32.dll",
    "d3d11.dll",
    "dxgi.dll",
    "dwrite.dll",
    "ws2_32.dll",
];

fn main() {
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bin=exo-ui=/STACK:8388608");
        println!("cargo:rustc-link-arg-bin=exo-ui=/IGNORE:4199");
        println!("cargo:rustc-link-lib=delayimp");
        for dll in DELAYLOAD_DLLS {
            println!("cargo:rustc-link-arg-bin=exo-ui=/DELAYLOAD:{dll}");
        }
    }
    embed_exe_resources(&[ExeResourceSpec {
        bin: "exo-ui",
        file_description: "Exo Launcher",
        internal_name: "exo-ui",
        original_filename: "exo-ui.exe",
        manifest_name: "ExoLauncher.UI",
        dpi_aware: true,
        extra: &[],
    }]);
}
