//! Run the local Astropy reference scripts.

use std::env;
use std::path::Path;
use std::process::Command;

pub fn command(script: &str) -> Command {
    let python = env::var_os("ASTROPY_PYTHON").unwrap_or_else(|| "python".into());
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/astropy");
    let mut command = Command::new(python);
    command.arg(scripts.join(script));
    command
}

#[allow(dead_code, reason = "keywords.py needs a pipe")]
pub fn run(script: &str) -> String {
    let mut command = command(script);
    let output = command
        .output()
        .unwrap_or_else(|error| panic!("cannot run {command:?}: {error}"));
    assert!(
        output.status.success(),
        "{script} failed ({}): {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap_or_else(|error| panic!("{script}: {error}"))
}
