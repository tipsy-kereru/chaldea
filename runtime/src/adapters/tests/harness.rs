//! Standalone local child compiled by process.rs. Never calls an installed provider.
use std::io::{self, Read, Write};
use std::{env, fs, path::Path, thread, time::Duration};

fn main() {
    for key in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
        assert!(env::var_os(key).is_none(), "inherited {key}");
    }
    let args: Vec<_> = env::args().skip(1).collect();
    if args == ["--descendant"] {
        thread::sleep(Duration::from_secs(12));
        return;
    }
    if args == ["--version"] {
        println!("omp/19.6.1");
        return;
    }
    if args.last().is_some_and(|arg| arg == "--help") && Path::new("help").exists() {
        if Path::new(".git/late-floor.json").is_file() {
            if Path::new(".git/probed").exists() {
                fs::rename(".git/late-floor.json", ".chaldea-settings.json").unwrap();
            } else {
                fs::write(".git/probed", "").unwrap();
            }
        }
        println!("{}", fs::read_to_string("help").unwrap());
        return;
    }
    if args == ["--help"] {
        println!("--input-format --output-format --mode --model --effort --resume --sandbox --settings --disable-slash-commands --print-timeout");
        return;
    }
    if Path::new(".git/probed").exists() {
        fs::write(".git/spawned", "").unwrap();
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
    if args.iter().any(|a| a == "--mode=json") {
        let role = if input.contains("independent READ-ONLY") {
            "reviewer"
        } else {
            "worker"
        };
        let tools = if role == "reviewer" || input.contains("Read-only assignment:") {
            "--tools=read,grep,glob"
        } else {
            "--tools=read,grep,glob,edit,write"
        };
        assert!(args.iter().any(|a| a == "--no-tools"));
        assert_eq!(
            args.iter()
                .filter(|a| a.starts_with("--tools="))
                .collect::<Vec<_>>(),
            [tools]
        );
        let dir = args
            .iter()
            .find_map(|a| a.strip_prefix("--session-dir="))
            .unwrap();
        assert!(dir.ends_with(role));
        assert!(!Path::new(dir).starts_with(env::current_dir().unwrap()));
        let sid = args
            .iter()
            .find_map(|a| {
                a.strip_prefix("--session-id=")
                    .or_else(|| a.strip_prefix("--resume="))
            })
            .unwrap();
        println!(r#"{{"type":"session","id":"{sid}","version":3}}"#);
        if role == "worker" && input.contains("Goal: timer-") {
            if input.contains("continue from the preserved edits") {
                assert!(!args.iter().any(|a| a.starts_with("--resume=")));
                assert_eq!(fs::read_to_string("calc.rs").unwrap(), "preserved\n");
                fs::write("calc.rs", "continued\n").unwrap();
            } else if input.contains("timer-active") {
                fs::write("calc.rs", "in progress\n").unwrap();
                thread::sleep(Duration::from_millis(1450));
                fs::write("calc.rs", "finished\n").unwrap();
            } else if input.contains("timer-index") {
                assert!(std::process::Command::new("git")
                    .args(["add", "help"])
                    .status()
                    .unwrap()
                    .success());
                thread::sleep(Duration::from_secs(15));
            } else if input.contains("timer-tree") {
                let child = std::process::Command::new(env::current_exe().unwrap())
                    .arg("--descendant")
                    .spawn()
                    .unwrap();
                fs::write("calc.rs", child.id().to_string()).unwrap();
                thread::sleep(Duration::from_secs(15));
            } else if input.contains("timer-noise") {
                for _ in 0..29 {
                    eprintln!("still running");
                    thread::sleep(Duration::from_millis(100));
                }
            } else if input.contains("timer-hard") {
                // A hard stop during the next write must not truncate prior progress.
                let mut progress = fs::File::create("calc.rs").unwrap();
                for i in 0..40 {
                    writeln!(progress, "step {i}").unwrap();
                    thread::sleep(Duration::from_millis(100));
                }
            } else if !input.contains("timer-accounted") {
                let path = if input.contains("timer-scope") {
                    "outside.rs"
                } else {
                    "calc.rs"
                };
                fs::write(path, "preserved\n").unwrap();
                thread::sleep(Duration::from_secs(15));
            }
        }
        let text = if role == "reviewer" {
            "VERDICT: PASS"
        } else {
            "Report"
        };
        println!(
            r#"{{"type":"message_end","message":{{"role":"assistant","content":[{{"type":"text","text":"{text}"}}],"stopReason":"stop","usage":{{"input":17,"output":4,"cost":{{"total":0.02}}}}}}}}"#
        );
        println!(r#"{{"type":"agent_end","messages":[]}}"#);
        if input.contains("timer-accounted") {
            io::stdout().flush().unwrap();
            thread::sleep(Duration::from_secs(15));
        }
        return;
    }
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
