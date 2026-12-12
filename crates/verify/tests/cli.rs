use std::process::Command;

#[test]
fn help_and_bad_options_exit_before_package_checks() {
    let dir = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_chaldea-verify"))
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap()
    };
    let help = run(&["--help"]);
    assert!(help.status.success());
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(
        text.contains("--source-links") && text.contains("--base BASE") && text.contains("d5538a3")
    );
    for (args, message) in [
        (&["--base"][..], "argument --base: expected one argument"),
        (
            &["--base", "--source-links"][..],
            "argument --base: expected one argument",
        ),
        (&["--unknown"][..], "unrecognized arguments: --unknown"),
    ] {
        let result = run(args);
        assert_eq!(result.status.code(), Some(2));
        assert!(String::from_utf8(result.stderr).unwrap().contains(message));
        assert!(result.stdout.is_empty());
    }
}
