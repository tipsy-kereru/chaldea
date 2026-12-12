//! Standalone local child compiled by process.rs. Never calls an installed provider.
use std::io::{self, Read, Write};
use std::{env, fs, path::Path, thread, time::Duration};

fn main() {
    for key in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
        assert!(env::var_os(key).is_none(), "inherited {key}");
    }
    let args: Vec<_> = env::args().skip(1).collect();
    if args == ["--help"] {
        println!("--input-format --output-format --mode --model --effort --resume --sandbox --settings --disable-slash-commands --print-timeout");
        return;
    }
    assert_eq!(env::var("CHALDEA_MANAGED_TURN").as_deref(), Ok("1"));
    assert!(!args
        .iter()
        .any(|s| s.starts_with("--print=") || s.contains("Fix add")));
    if args.iter().any(|s| s == "--input-format") {
        assert!(!args.iter().any(|s| s == "-p"));
    }
    if Path::new("flood").exists() {
        io::stderr().write_all(&vec![b'e'; 131072]).unwrap();
        println!("{}", "x".repeat(131072));
    }
    if Path::new("prefix_only").exists() {
        io::stdin().read_exact(&mut [0]).unwrap();
        io::stdout()
            .write_all(&fs::read("response").unwrap())
            .unwrap();
        return;
    }
    let mut input = String::new();
    io::stdin().read_to_string(&mut input).unwrap();
    fs::write("received", input).unwrap();
    #[cfg(windows)]
    if Path::new("exit_ctrl_c").exists() {
        std::process::exit(0xc000_013a_u32 as i32);
    }
    if Path::new("hang").exists() {
        thread::sleep(Duration::from_secs(60));
    }
    io::stdout()
        .write_all(&fs::read("response").unwrap())
        .unwrap();
}
