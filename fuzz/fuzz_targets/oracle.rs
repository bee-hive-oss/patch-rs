//! C vs Rust differential oracle for the cargo-fuzz target (darkcomb #136).
//!
//! For each input the target runs GNU patch 2.8.1 and patch-rs with the same
//! staging as the C AFL fuzzer and darkcomb's #119 corpus loader: the three
//! originals from `containers/gnu-patch-seeds/orig` in the work directory, the
//! input on stdin, `patch --dry-run -p0`, argv[0] `patch`, and `LC_ALL=C`.
//! patch-rs runs in process, in a forked child with its own stdin, stdout,
//! stderr and work directory, through the same `cli::parse` and `run::run`
//! calls as the patch-rs binary. Exit code, stdout, stderr and the files left
//! in the work directory are compared after darkcomb's normalization of temp
//! names, tool paths and timestamps (`darkcomb/diff/compare.py`).
//!
//! A disagreement aborts the process, which libFuzzer records as a crash
//! artifact holding the raw input bytes, so #119's loader reads it as it is.
//! Known divergences do not abort: the issue 19 and issue 75 inputs, matched
//! by SHA-256, and any signature listed in the known file, which uses
//! darkcomb's signature (#127). The known file and extra known inputs are read
//! from the private corpus checkout (`PATCH_RS_FUZZ_KNOWN`, else
//! `$DARKCOMB_CORPUS/targets/patch/oracle-known.txt`, else
//! `fuzz/oracle-known.txt` beside this crate), never written anywhere.

use std::collections::BTreeMap;
use std::ffi::CString;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// The originals staged beside the C fuzzer's stdin.
const ORIGINALS: [(&str, &[u8]); 3] = [
    ("note.txt", include_bytes!("seeds/note.txt")),
    ("tale.txt", include_bytes!("seeds/tale.txt")),
    ("verse.txt", include_bytes!("seeds/verse.txt")),
];

/// SHA-256 of the issue 19 input (the GNU hang bytes). The bytes themselves
/// stay in the private corpus.
const ISSUE_19: [u8; 32] = [
    0x49, 0xc8, 0x1f, 0x0f, 0x66, 0x32, 0x5b, 0x2e, 0x41, 0x7b, 0x4a, 0xf4, 0xbf, 0x95, 0xee, 0x0b,
    0xb7, 0xe9, 0xc2, 0x9c, 0xdd, 0x35, 0xed, 0x93, 0x4c, 0x9c, 0x13, 0xe6, 0xfd, 0xcc, 0x4a, 0xf9,
];

/// SHA-256 of the issue 75 input (the approved dry-run bytes).
const ISSUE_75: [u8; 32] = [
    0x8f, 0x3e, 0xe3, 0xd3, 0x3d, 0x89, 0x61, 0xf5, 0xd0, 0x57, 0x43, 0xf7, 0x34, 0x7e, 0x6d, 0xe1,
    0x4f, 0xd2, 0x42, 0x9c, 0x89, 0xf2, 0xf6, 0x83, 0xa0, 0xb6, 0xed, 0x2c, 0x70, 0x4c, 0x2c, 0xa2,
];

/// Seconds one side may run before it counts as a hang.
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Run {
    timeout: bool,
    exit_code: Option<i32>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    files: BTreeMap<String, Vec<u8>>,
}

struct Oracle {
    gnu: PathBuf,
    known_hashes: Vec<[u8; 32]>,
    known_signatures: Vec<String>,
}

static ORACLE: OnceLock<Option<Oracle>> = OnceLock::new();

/// Compare one input. Abort on a new mismatch. Does nothing when no GNU
/// patch 2.8.1 binary is found.
pub fn check(data: &[u8]) {
    let Some(oracle) = ORACLE.get_or_init(Oracle::start) else {
        return;
    };
    let gnu = run_gnu(&oracle.gnu, data);
    let port = run_port(data);
    if let Some(signal) = port.exit_code.filter(|code| *code < 0 && !port.timeout) {
        // patch-rs died on a signal in the child: a crash of its own.
        eprintln!("patch-rs fuzz oracle: patch-rs died on signal {}", -signal);
        std::process::abort();
    }
    let fields = differences(&gnu, &port);
    if fields.is_empty() {
        return;
    }
    let digest = sha256(data);
    if digest == ISSUE_19 || digest == ISSUE_75 || oracle.known_hashes.contains(&digest) {
        return;
    }
    let signature = signature(&gnu, &port, &fields);
    if oracle
        .known_signatures
        .iter()
        .any(|known| *known == signature)
    {
        return;
    }
    eprintln!("patch-rs fuzz oracle: C vs Rust mismatch: {signature}");
    std::process::abort();
}

impl Oracle {
    fn start() -> Option<Oracle> {
        let gnu = match find_gnu() {
            Some(path) => path,
            None => {
                eprintln!(
                    "patch-rs fuzz oracle: no GNU patch 2.8.1 found (set PATCH_RS_FUZZ_GNU); \
                     the C vs Rust check is off"
                );
                return None;
            }
        };
        let mut known_hashes = Vec::new();
        let mut known_signatures = Vec::new();
        if let Some(path) = known_file() {
            if let Ok(text) = fs::read_to_string(&path) {
                for line in text.lines() {
                    let line = line.trim();
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    if let Some(hex) = line.strip_prefix("sha256:") {
                        if let Some(hash) = parse_hex(hex.trim()) {
                            known_hashes.push(hash);
                        }
                    } else {
                        known_signatures.push(line.to_string());
                    }
                }
            }
        }
        if let Ok(dir) = std::env::var("PATCH_RS_FUZZ_KNOWN_INPUTS") {
            if let Ok(entries) = fs::read_dir(dir) {
                for entry in entries.flatten() {
                    if let Ok(bytes) = fs::read(entry.path()) {
                        known_hashes.push(sha256(&bytes));
                    }
                }
            }
        }
        Some(Oracle {
            gnu,
            known_hashes,
            known_signatures,
        })
    }
}

fn known_file() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("PATCH_RS_FUZZ_KNOWN") {
        return Some(PathBuf::from(path));
    }
    if let Ok(corpus) = std::env::var("DARKCOMB_CORPUS") {
        let path = Path::new(&corpus).join("targets/patch/oracle-known.txt");
        if path.is_file() {
            return Some(path);
        }
    }
    let local = Path::new(env!("CARGO_MANIFEST_DIR")).join("oracle-known.txt");
    local.is_file().then_some(local)
}

fn find_gnu() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    for name in ["PATCH_RS_FUZZ_GNU", "DARKCOMB_GNU_BINARY", "GNU_PATCH"] {
        if let Ok(path) = std::env::var(name) {
            if !path.is_empty() {
                candidates.push(PathBuf::from(path));
            }
        }
    }
    candidates.push(PathBuf::from("/usr/local/bin/patch"));
    candidates.push(PathBuf::from("/opt/gnu/patch-2.8.1/bin/patch"));
    if let Ok(path) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path) {
            candidates.push(dir.join("patch"));
        }
    }
    candidates.into_iter().find(|path| is_gnu_281(path))
}

fn is_gnu_281(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let Ok(output) = Command::new(path)
        .arg("--version")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return false;
    };
    output
        .stdout
        .split(|byte| *byte == b'\n')
        .next()
        .is_some_and(|line| line == b"GNU patch 2.8.1")
}

/// A fresh work directory holding the staged originals.
struct WorkDir(PathBuf);

impl WorkDir {
    fn new() -> WorkDir {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("patch-rs-fuzz-oracle-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("oracle work directory");
        for (name, bytes) in ORIGINALS {
            fs::write(dir.join(name), bytes).expect("oracle staged original");
        }
        WorkDir(dir)
    }

    fn snapshot(&self) -> BTreeMap<String, Vec<u8>> {
        let mut files = BTreeMap::new();
        snapshot_into(&self.0, &self.0, &mut files);
        files
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn snapshot_into(root: &Path, dir: &Path, files: &mut BTreeMap<String, Vec<u8>>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            snapshot_into(root, &path, files);
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .into_owned();
        if meta.is_symlink() {
            let mut target = b"symlink:".to_vec();
            if let Ok(link) = fs::read_link(&path) {
                target.extend_from_slice(link.as_os_str().as_bytes());
            }
            files.insert(rel, target);
        } else if let Ok(bytes) = fs::read(&path) {
            files.insert(rel, bytes);
        }
    }
}

fn run_gnu(gnu: &Path, data: &[u8]) -> Run {
    let work = WorkDir::new();
    let input = work.0.join(".oracle-input");
    fs::write(&input, data).expect("oracle input");
    let stdin = fs::File::open(&input).expect("oracle input");
    let out = work.0.join(".oracle-stdout");
    let err = work.0.join(".oracle-stderr");
    let mut child = Command::new(gnu)
        .arg0("patch")
        .args(["--dry-run", "-p0"])
        .current_dir(&work.0)
        .env("LC_ALL", "C")
        .stdin(Stdio::from(stdin))
        .stdout(Stdio::from(fs::File::create(&out).expect("oracle stdout")))
        .stderr(Stdio::from(fs::File::create(&err).expect("oracle stderr")))
        .spawn()
        .expect("start GNU patch");
    let started = Instant::now();
    let mut timeout = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if started.elapsed() > TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    timeout = true;
                    break None;
                }
                std::thread::sleep(Duration::from_micros(200));
            }
            Err(_) => break None,
        }
    };
    let exit_code = status.map(|status| {
        status
            .code()
            .unwrap_or_else(|| -status.signal().unwrap_or(0))
    });
    let stdout = fs::read(&out).unwrap_or_default();
    let stderr = fs::read(&err).unwrap_or_default();
    let _ = fs::remove_file(&input);
    let _ = fs::remove_file(&out);
    let _ = fs::remove_file(&err);
    Run {
        timeout,
        exit_code,
        stdout,
        stderr,
        files: work.snapshot(),
    }
}

/// Run patch-rs in process inside a forked child, staged like GNU.
fn run_port(data: &[u8]) -> Run {
    let work = WorkDir::new();
    let input = work.0.join(".oracle-input");
    fs::write(&input, data).expect("oracle input");
    let out = work.0.join(".oracle-stdout");
    let err = work.0.join(".oracle-stderr");
    let c_dir = cstring(work.0.as_os_str().as_bytes());
    let c_in = cstring(input.as_os_str().as_bytes());
    let c_out = cstring(out.as_os_str().as_bytes());
    let c_err = cstring(err.as_os_str().as_bytes());
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        panic!("patch-rs fuzz oracle: fork failed");
    }
    if pid == 0 {
        // Child: only async-signal-safe libc calls before patch-rs runs.
        unsafe {
            let fd_in = libc::open(c_in.as_ptr(), libc::O_RDONLY);
            let fd_out = libc::open(
                c_out.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC,
                0o600,
            );
            let fd_err = libc::open(
                c_err.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC,
                0o600,
            );
            if fd_in < 0 || fd_out < 0 || fd_err < 0 || libc::chdir(c_dir.as_ptr()) != 0 {
                libc::_exit(125);
            }
            libc::dup2(fd_in, 0);
            libc::dup2(fd_out, 1);
            libc::dup2(fd_err, 2);
            libc::setenv(c"LC_ALL".as_ptr(), c"C".as_ptr(), 1);
        }
        let argv = vec![
            "patch".to_string(),
            "--dry-run".to_string(),
            "-p0".to_string(),
        ];
        let code = match patch::cli::parse(&argv) {
            Ok(options) => patch::run::run(&options),
            Err(stop) => patch::cli::report(stop),
        };
        unsafe {
            libc::fflush(std::ptr::null_mut());
            libc::_exit(code);
        }
    }
    let started = Instant::now();
    let mut timeout = false;
    let mut status: libc::c_int = 0;
    loop {
        let waited = unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) };
        if waited == pid {
            break;
        }
        if started.elapsed() > TIMEOUT {
            unsafe {
                libc::kill(pid, libc::SIGKILL);
                libc::waitpid(pid, &mut status, 0);
            }
            timeout = true;
            break;
        }
        std::thread::sleep(Duration::from_micros(200));
    }
    let exit_code = if timeout {
        None
    } else if libc::WIFEXITED(status) {
        Some(libc::WEXITSTATUS(status))
    } else if libc::WIFSIGNALED(status) {
        Some(-libc::WTERMSIG(status))
    } else {
        None
    };
    let stdout = fs::read(&out).unwrap_or_default();
    let stderr = fs::read(&err).unwrap_or_default();
    let _ = fs::remove_file(&input);
    let _ = fs::remove_file(&out);
    let _ = fs::remove_file(&err);
    Run {
        timeout,
        exit_code,
        stdout,
        stderr,
        files: work.snapshot(),
    }
}

fn cstring(bytes: &[u8]) -> CString {
    CString::new(bytes).expect("path without NUL")
}

fn differences(gnu: &Run, port: &Run) -> Vec<&'static str> {
    let mut found = Vec::new();
    if gnu.timeout || port.timeout {
        found.push("timeout");
    }
    if gnu.exit_code != port.exit_code {
        found.push("exit_code");
    }
    if normalize(&gnu.stdout) != normalize(&port.stdout) {
        found.push("stdout");
    }
    if normalize(&gnu.stderr) != normalize(&port.stderr) {
        found.push("stderr");
    }
    let files = |run: &Run| {
        run.files
            .iter()
            .map(|(name, data)| {
                (
                    String::from_utf8_lossy(&normalize(name.as_bytes())).into_owned(),
                    data.clone(),
                )
            })
            .collect::<Vec<_>>()
    };
    if files(gnu) != files(port) {
        found.push("files");
    }
    found
}

/// darkcomb's divergence signature (#127):
/// `gnu=<exit>|port=<exit>|fields=<fields>|msg=<template>`.
fn signature(gnu: &Run, port: &Run, fields: &[&str]) -> String {
    let exit = |run: &Run| {
        if run.timeout {
            "timeout".to_string()
        } else {
            run.exit_code
                .map_or("None".to_string(), |code| code.to_string())
        }
    };
    let template = {
        let text = if !gnu.stderr.is_empty() {
            &gnu.stderr
        } else {
            &gnu.stdout
        };
        let text = if text.is_empty() {
            if !port.stderr.is_empty() {
                &port.stderr
            } else {
                &port.stdout
            }
        } else {
            text
        };
        message_template(text)
    };
    format!(
        "gnu={}|port={}|fields={}|msg={template}",
        exit(gnu),
        exit(port),
        fields.join(",")
    )
}

fn message_template(text: &[u8]) -> String {
    let normalized = normalize(text);
    let text = String::from_utf8_lossy(&normalized);
    for line in text.split('\n') {
        let stripped = line.trim();
        if stripped.is_empty() {
            continue;
        }
        let mut out = String::new();
        let mut in_digits = false;
        for ch in stripped.chars() {
            if ch.is_ascii_digit() {
                if !in_digits {
                    out.push('N');
                }
                in_digits = true;
            } else {
                in_digits = false;
                out.push(ch);
            }
        }
        return out.chars().take(160).collect();
    }
    String::new()
}

/// Replace temp names, work directory names, tool paths and timestamps, as
/// `darkcomb/diff/compare.py` does before comparing.
fn normalize(data: &[u8]) -> Vec<u8> {
    let mut out = replace_tool_path(data);
    out = replace_temp_dir(&out);
    out = replace_temp_suffix(&out);
    out = replace_literal_prefix(&out, b"darkcomb-diff-", b"darkcomb-diff-XXXX", is_word);
    out = replace_iso_time(&out);
    replace_ctime(&out)
}

fn is_alnum(b: u8) -> bool {
    b.is_ascii_alphanumeric()
}

fn is_word(b: u8) -> bool {
    is_alnum(b) || b == b'_'
}

fn is_path_char(b: u8) -> bool {
    is_word(b) || matches!(b, b'.' | b'+' | b'@' | b'=' | b'-')
}

/// `(?:/[\w.+@=-]+)+/patch\b` -> `patch`
fn replace_tool_path(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        if data[i] == b'/' {
            // Greedy: the longest run of `/segment` groups ending in `/patch`.
            let mut j = i;
            let mut end = None;
            while j < data.len() && data[j] == b'/' {
                let start = j + 1;
                let mut k = start;
                while k < data.len() && is_path_char(data[k]) {
                    k += 1;
                }
                if k == start {
                    break;
                }
                if &data[start..k] == b"patch" {
                    end = Some(k);
                }
                j = k;
            }
            if let Some(mut e) = end {
                // \b: the match may not end inside a word.
                while e > i && e < data.len() && is_word(data[e]) && is_word(data[e - 1]) {
                    e -= 1;
                }
                if e > i && &data[e - 5..e] == b"patch" {
                    out.extend_from_slice(b"patch");
                    i = e;
                    continue;
                }
            }
        }
        out.push(data[i]);
        i += 1;
    }
    out
}

/// `(?:/tmp|/var/tmp)/p([peor])[A-Za-z0-9]{6}(?![A-Za-z0-9])`
fn replace_temp_dir(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    'outer: while i < data.len() {
        for prefix in [&b"/var/tmp/p"[..], &b"/tmp/p"[..]] {
            if data[i..].starts_with(prefix) {
                let p = i + prefix.len();
                if p + 7 <= data.len()
                    && matches!(data[p], b'p' | b'e' | b'o' | b'r')
                    && data[p + 1..p + 7].iter().all(|b| is_alnum(*b))
                    && !(p + 7 < data.len() && is_alnum(data[p + 7]))
                {
                    out.extend_from_slice(prefix);
                    out.push(data[p]);
                    out.extend_from_slice(b"XXXXXX");
                    i = p + 7;
                    continue 'outer;
                }
            }
        }
        out.push(data[i]);
        i += 1;
    }
    out
}

/// `\.([peor])[A-Za-z0-9]{6}(?![A-Za-z0-9])`
fn replace_temp_suffix(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        if data[i] == b'.'
            && i + 8 <= data.len()
            && matches!(data[i + 1], b'p' | b'e' | b'o' | b'r')
            && data[i + 2..i + 8].iter().all(|b| is_alnum(*b))
            && !(i + 8 < data.len() && is_alnum(data[i + 8]))
        {
            out.push(b'.');
            out.push(data[i + 1]);
            out.extend_from_slice(b"XXXXXX");
            i += 8;
            continue;
        }
        out.push(data[i]);
        i += 1;
    }
    out
}

fn replace_literal_prefix(
    data: &[u8],
    prefix: &[u8],
    replacement: &[u8],
    tail: fn(u8) -> bool,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        if data[i..].starts_with(prefix) {
            let mut k = i + prefix.len();
            let start = k;
            while k < data.len() && tail(data[k]) {
                k += 1;
            }
            if k > start {
                out.extend_from_slice(replacement);
                i = k;
                continue;
            }
        }
        out.push(data[i]);
        i += 1;
    }
    out
}

/// `\d{4}-\d{2}-\d{2}[ T]\d{2}:\d{2}:\d{2}(?:\.\d+)?(?: ?[+-]\d{2}:?\d{2})?`
fn replace_iso_time(data: &[u8]) -> Vec<u8> {
    let d = |s: &[u8], n: usize| s.len() >= n && s[..n].iter().all(|b| b.is_ascii_digit());
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        let s = &data[i..];
        if s.len() >= 19
            && d(s, 4)
            && s[4] == b'-'
            && d(&s[5..], 2)
            && s[7] == b'-'
            && d(&s[8..], 2)
            && (s[10] == b' ' || s[10] == b'T')
            && d(&s[11..], 2)
            && s[13] == b':'
            && d(&s[14..], 2)
            && s[16] == b':'
            && d(&s[17..], 2)
        {
            let mut e = 19;
            if e < s.len() && s[e] == b'.' && e + 1 < s.len() && s[e + 1].is_ascii_digit() {
                e += 1;
                while e < s.len() && s[e].is_ascii_digit() {
                    e += 1;
                }
            }
            let mut z = e;
            if z < s.len() && s[z] == b' ' {
                z += 1;
            }
            if z + 3 <= s.len() && (s[z] == b'+' || s[z] == b'-') && d(&s[z + 1..], 2) {
                let mut y = z + 3;
                if y < s.len() && s[y] == b':' {
                    y += 1;
                }
                if y + 2 <= s.len() && d(&s[y..], 2) {
                    e = y + 2;
                } else if z + 3 <= s.len() {
                    e = z + 3;
                }
            }
            out.extend_from_slice(b"TIMESTAMP");
            i += e;
            continue;
        }
        out.push(data[i]);
        i += 1;
    }
    out
}

/// `(?:Sun|...) (?:Jan|...) +\d{1,2} \d{2}:\d{2}:\d{2} \d{4}`
fn replace_ctime(data: &[u8]) -> Vec<u8> {
    const DAYS: [&[u8]; 7] = [b"Sun", b"Mon", b"Tue", b"Wed", b"Thu", b"Fri", b"Sat"];
    const MONTHS: [&[u8]; 12] = [
        b"Jan", b"Feb", b"Mar", b"Apr", b"May", b"Jun", b"Jul", b"Aug", b"Sep", b"Oct", b"Nov",
        b"Dec",
    ];
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    'outer: while i < data.len() {
        let s = &data[i..];
        if s.len() >= 24 && DAYS.iter().any(|day| s.starts_with(day)) && s[3] == b' ' {
            if MONTHS.iter().any(|month| s[4..].starts_with(month)) && s[7] == b' ' {
                let mut k = 8;
                while k < s.len() && s[k] == b' ' {
                    k += 1;
                }
                let day_start = k;
                while k < s.len() && s[k].is_ascii_digit() && k - day_start < 2 {
                    k += 1;
                }
                if k > day_start
                    && k + 9 <= s.len()
                    && s[k] == b' '
                    && s[k + 1..k + 3].iter().all(|b| b.is_ascii_digit())
                    && s[k + 3] == b':'
                    && s[k + 4..k + 6].iter().all(|b| b.is_ascii_digit())
                    && s[k + 6] == b':'
                    && s[k + 7..k + 9].iter().all(|b| b.is_ascii_digit())
                    && s[k + 9] == b' '
                    && k + 14 <= s.len()
                    && s[k + 10..k + 14].iter().all(|b| b.is_ascii_digit())
                {
                    out.extend_from_slice(b"TIMESTAMP");
                    i += k + 14;
                    continue 'outer;
                }
            }
        }
        out.push(data[i]);
        i += 1;
    }
    out
}

fn parse_hex(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, chunk) in hex.as_bytes().chunks(2).enumerate() {
        let text = std::str::from_utf8(chunk).ok()?;
        out[i] = u8::from_str_radix(text, 16).ok()?;
    }
    Some(out)
}

/// SHA-256, so the fuzz crate needs no extra dependency for two hashes.
fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[4 * i],
                block[4 * i + 1],
                block[4 * i + 2],
                block[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, value) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(value);
        }
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}
