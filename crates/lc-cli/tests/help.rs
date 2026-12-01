#![allow(clippy::unwrap_used)]
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_leafcanvas"))
        .args(args)
        .output()
        .unwrap()
}

fn read_stdout(args: &[&str]) -> String {
    let output = run(args);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    String::from_utf8(output.stdout).unwrap()
}

const COMMANDS: [&str; 7] = [
    "info",
    "dump",
    "text",
    "export",
    "edit",
    "verify",
    "media-check",
];

#[test]
fn help_and_version_exit_successfully_on_stdout() {
    let help = read_stdout(&["--help"]);
    assert!(help.lines().any(|line| line == "명령"));
    for command in COMMANDS {
        assert!(
            help.lines()
                .any(|line| line.split_whitespace().next() == Some(command)),
            "{command}"
        );
    }
    assert_eq!(read_stdout(&["-h"]), help);
    assert_eq!(read_stdout(&["help"]), help);

    let expected = format!("leafcanvas {}", env!("CARGO_PKG_VERSION"));
    assert_eq!(read_stdout(&["--version"]).trim_end(), expected);
    assert_eq!(read_stdout(&["-V"]).trim_end(), expected);
}

#[test]
fn command_help_describes_supported_options_and_examples() {
    for command in COMMANDS {
        let help = read_stdout(&["help", command]);
        assert!(help.starts_with(&format!("사용법: leafcanvas {command} ")));
        assert!(help.contains("fixtures/synthetic/text.numbers"));
    }

    let dump_help = read_stdout(&["dump", "--help"]);
    assert_eq!(dump_help, read_stdout(&["help", "dump"]));
    assert!(dump_help.contains("출발 형식 ID"));
    assert!(dump_help.contains("숫자 경로의 앞부분"));

    let edit_help = read_stdout(&["edit", "-h"]);
    assert_eq!(edit_help, read_stdout(&["help", "edit"]));
    assert!(edit_help.contains("원본을 덮어쓰려면 -o 없이 --in-place"));
}

#[test]
fn invalid_help_requests_and_missing_arguments_keep_usage_errors() {
    for args in [
        &[][..],
        &["info"][..],
        &["help", "unknown"][..],
        &["help", "info", "extra"][..],
        &["--version", "extra"][..],
        &["dump", "--help", "extra"][..],
    ] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8(output.stderr).unwrap().contains("사용법"));
    }

    let output = run(&["edit", "--help", "--json"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stderr.is_empty());
    let error: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(error["코드"], "usage");
    assert_eq!(error["종료코드"], 2);
}
