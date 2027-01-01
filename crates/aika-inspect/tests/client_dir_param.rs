//! End-to-end checks that `--client-dir` is the only way to select a client.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn unique_temp_dir(label: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "aika_inspect_{label}_{}_{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp directory");
    dir
}

fn inspect(cwd: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_aika-inspect"));
    command.current_dir(cwd);
    command
}

fn run_list(cwd: &Path, client: &Path, flag_first: bool) -> Output {
    let mut command = inspect(cwd);
    if flag_first {
        command.arg("--client-dir").arg(client).arg("list");
    } else {
        command.arg("list").arg("--client-dir").arg(client);
    }
    command
        .env("AIKA_CLIENT_DIR", client)
        .env_remove("AIKA_TEST_CLIENT_DIR")
        .output()
        .expect("run aika-inspect")
}

#[test]
fn client_dir_flag_is_the_only_client_selector() {
    let client = unique_temp_dir("client");
    let cwd = unique_temp_dir("cwd");
    fs::write(client.join("sample.txt"), b"sample").expect("write sample asset");
    // An invalid config in the working directory must not affect resolution.
    fs::write(cwd.join("aika.toml"), "this is not valid toml {{{").expect("write decoy config");

    for flag_first in [true, false] {
        let output = run_list(&cwd, &client, flag_first);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "stderr: {stderr}");
        assert!(
            stdout.contains("sample.txt"),
            "missing asset in output: {stdout}"
        );
    }

    // Without the parameter the command fails, even with AIKA_CLIENT_DIR set.
    let output = inspect(&cwd)
        .arg("list")
        .env("AIKA_CLIENT_DIR", &client)
        .env_remove("AIKA_TEST_CLIENT_DIR")
        .output()
        .expect("run aika-inspect");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "missing client dir must fail");
    assert!(
        stderr.contains("--client-dir"),
        "error should point at the parameter: {stderr}"
    );

    let _ = fs::remove_dir_all(&client);
    let _ = fs::remove_dir_all(&cwd);
}
