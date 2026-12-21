//! Exo Launcher Setup: Exo's setup window (crate `exo-setup`) told about Exo Launcher.
#![windows_subsystem = "windows"]

use exo_setup::Product;

static EXO_LAUNCHER: Product = Product {
    name: "Exo Launcher",
    id: "ExoLauncher",
    env: "EXO_LAUNCHER",
    version: env!("EXO_LABEL"),
    sentence: "Your games, friends and music in one place.",
    data: "Your games, accounts and settings",
    exe: "ExoLauncher.exe",
    required: &["ExoLauncher.exe"],
    parts: Some("--fetch-components"),
    root_arg: true,
    test_root: option_env!("EXO_SETUP_TEST_ROOT"),
    // ExoLauncher Helpers/WindowsRequirement.cs: the app's own check of the same build.
    min_windows: Some((22000, "Windows 11")),
    mark: exo_kit::exo_mark,
    app_icon: exo_kit::exo_app_icon,
};

fn main() {
    exo_setup::run(&EXO_LAUNCHER);
}
