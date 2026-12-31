use std::io;
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    mobile_camera::network::prepare();
    let (input, output) = (io::stdin().lock(), io::stdout().lock());
    // OpenRecord starts the program in its data folder.
    match mobile_camera::plugin::run(input, output, Path::new(".")) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
