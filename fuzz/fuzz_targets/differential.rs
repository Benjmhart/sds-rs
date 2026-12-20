//! Differential fuzz target: feed arbitrary bytes to both the safe Rust port
//! and the pinned C reference (the same hex-framed subprocess oracle used by
//! `tests/`) and assert that `sdscatrepr` and `sdssplitargs` agree.

#![no_main]

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Mutex, OnceLock};

use sds_rs::{Sds, SdsType};

struct Oracle {
    stdin: ChildStdin,
    stdout: BufReader<std::process::ChildStdout>,
    _child: Child,
}

impl Oracle {
    fn start(root: &Path) -> Self {
        let binary = root.join("target/c-oracle");
        let mut child = Command::new(binary)
            .arg("run")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("start C oracle");
        let stdin = child.stdin.take().expect("oracle stdin");
        let stdout = BufReader::new(child.stdout.take().expect("oracle stdout"));
        Oracle {
            stdin,
            stdout,
            _child: child,
        }
    }

    fn query(&mut self, command: &str) -> String {
        writeln!(self.stdin, "{command}").expect("write to C oracle");
        self.stdin.flush().expect("flush C oracle");
        let mut line = String::new();
        let read = self.stdout.read_line(&mut line).expect("read from C oracle");
        assert_ne!(read, 0, "C oracle exited unexpectedly for {command}");
        line.trim_end_matches(['\n', '\r']).to_owned()
    }
}

fn hex(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return "-".to_owned();
    }
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(DIGITS[(byte >> 4) as usize] as char);
        output.push(DIGITS[(byte & 15) as usize] as char);
    }
    output
}

fn snapshot(value: &Sds) -> String {
    format!(
        "O {} {} {} {} {} {}",
        match value.kind() {
            SdsType::Type5 => 0,
            SdsType::Type8 => 1,
            SdsType::Type16 => 2,
            SdsType::Type32 => 3,
            SdsType::Type64 => 4,
        },
        value.len(),
        value.alloc(),
        value.avail(),
        value.alloc_size(),
        hex(value.as_c_bytes())
    )
}

fn run_repr(input: &[u8]) -> String {
    let mut value = Sds::empty();
    value.cat_repr(input);
    snapshot(&value)
}

fn run_args(input: &[u8]) -> String {
    match Sds::split_args(input) {
        Some(tokens) => {
            let mut output = format!("S {}", tokens.len());
            for token in tokens {
                output.push('|');
                output.push_str(&snapshot(&token));
            }
            output
        }
        None => "E args".into(),
    }
}

fn oracle() -> &'static Mutex<Oracle> {
    static ORACLE: OnceLock<Mutex<Oracle>> = OnceLock::new();
    ORACLE.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("fuzz crate has a parent");
        let status = Command::new("make")
            .args(["-C"])
            .arg(root)
            .args(["-j", "2", "target/c-oracle"])
            .status()
            .expect("run make for the C oracle");
        assert!(status.success(), "failed to build the C oracle");
        Mutex::new(Oracle::start(root))
    })
}

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let input = data;
    let mut oracle = oracle().lock().expect("oracle lock");
    let encoded = hex(input);

    let expected = oracle.query(&format!("repr {encoded}"));
    let actual = run_repr(input);
    assert_eq!(actual, expected, "repr input={input:?}");

    let expected = oracle.query(&format!("args {encoded}"));
    let actual = run_args(input);
    assert_eq!(actual, expected, "args input={input:?}");
});
