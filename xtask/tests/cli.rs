use std::process::Command;

#[test]
fn no_arguments_lists_suites_and_plugins() {
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .output()
        .expect("run the xtask binary");
    assert!(
        output.status.success(),
        "xtask failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("xtask output is UTF-8");
    assert!(
        stdout.contains("fantastic (FantasticPlugins): "),
        "{stdout}"
    );
    assert!(stdout.contains("contour_eq"), "{stdout}");
}
