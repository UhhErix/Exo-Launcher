use std::process::ExitCode;

fn main() -> ExitCode {
    let code = exo_shaders::worker::run_worker_stdio();
    ExitCode::from(code as u8)
}
