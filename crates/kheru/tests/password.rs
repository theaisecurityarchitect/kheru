//! The command line with a password.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

fn dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kheru-password-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn kheru(dir: &PathBuf, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kheru"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn files_are_locked_and_opened_again() {
    let dir = dir();
    let put = |name: &str, text: &str| fs::write(dir.join(name), text).unwrap();
    put("a.json", r#"{"kheru": 1, "slides": [{"title": "Secret"}]}"#);
    put(
        "b.json",
        r#"{"kheru": 1, "edit": "a.pptx", "changes": [{"slide": 1, "title": "New"}]}"#,
    );
    put("pass.txt", "Schlüssel 7\r\n");
    put("other.txt", "wrong");
    put("two.txt", "a\nb");
    let lock = ["--password-file", "pass.txt"];
    let run = |args: &[&str]| {
        let out = kheru(&dir, args);
        (
            out.status.code().unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        )
    };
    let (code, said) = run(&["render", "a.json", "-o", "a.pptx", lock[0], lock[1]]);
    assert_eq!(code, 0, "{said}");
    let locked = fs::read(dir.join("a.pptx")).unwrap();
    assert!(office_lock::is_locked(&locked));
    let open = office_lock::unlock(&locked, "Schlüssel 7").unwrap();
    assert!(open.starts_with(b"PK"));

    let (code, said) = run(&["render", "b.json", "-o", "b.pptx", lock[0], lock[1]]);
    assert_eq!(code, 0, "{said}");
    assert!(office_lock::is_locked(
        &fs::read(dir.join("b.pptx")).unwrap()
    ));
    let (code, said) = run(&["check", "b.json"]);
    assert!(
        code == 1 && said.contains("protected with a password"),
        "{said}"
    );
    let (code, said) = run(&["check", "b.json", "--password-file", "other.txt"]);
    assert!(
        code == 2 && said.contains("does not open the file"),
        "{said}"
    );
    let (code, said) = run(&["check", "a.json", "--password-file", "two.txt"]);
    assert!(code == 2 && said.contains("on one line"), "{said}");
    fs::remove_dir_all(dir).unwrap();
}
