//! Parse unified, context, normal, and ed diffs the way GNU patch does.
//!
//! Hunks are stored in the same internal shape GNU patch uses: a `*` header,
//! the old lines, a `=` separator, the new lines, and a `^` stopper.

use crate::cli::ForcedDiff;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffKind {
    Unified,
    Context,
    NewContext,
    Normal,
    Ed,
    GitBinary,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HunkLine {
    pub ch: u8,
    pub text: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub old_first: i64,
    pub new_first: i64,
    pub ptrn_lines: i64,
    pub repl_lines: i64,
    pub prefix_context: i64,
    pub suffix_context: i64,
    pub lines: Vec<HunkLine>,
    /// Text after `@@`, including the leading space, without a newline.
    pub c_function: Vec<u8>,
}

impl Hunk {
    pub fn end(&self) -> i64 {
        self.lines.len() as i64 - 2
    }

    pub fn ch(&self, index: i64) -> u8 {
        self.lines
            .get(index as usize)
            .map(|line| line.ch)
            .unwrap_or(b'^')
    }

    pub fn text(&self, index: i64) -> &[u8] {
        self.lines
            .get(index as usize)
            .map(|line| line.text.as_slice())
            .unwrap_or(b"")
    }

    /// Swap old and new sides, matching `pch_swap`.
    ///
    /// Prefix and suffix context stay put, as they do in GNU patch.
    pub fn swap(&mut self) {
        std::mem::swap(&mut self.old_first, &mut self.new_first);

        let end = self.end();
        let mut swapped = Vec::new();
        let mut i = self.ptrn_lines + 1;
        let blank = self.ch(i) == b'\n';
        if blank {
            i += 1;
        }
        while i <= end {
            let mut ch = self.ch(i);
            if ch == b'+' {
                ch = b'-';
            }
            let mut text = self.text(i).to_vec();
            if swapped.is_empty() {
                ch = b'*';
                for byte in &mut text {
                    if *byte == b'-' {
                        *byte = b'*';
                    }
                }
            }
            swapped.push(HunkLine { ch, text });
            i += 1;
        }
        if blank {
            let at = self.ptrn_lines + 1;
            swapped.push(HunkLine {
                ch: self.ch(at),
                text: self.text(at).to_vec(),
            });
        }
        let mut old_i = 0i64;
        while swapped.len() as i64 <= end {
            let mut ch = self.ch(old_i);
            let mut text = self.text(old_i).to_vec();
            if old_i == 0 {
                ch = b'=';
                for byte in &mut text {
                    if *byte == b'*' {
                        *byte = b'-';
                    }
                }
            } else if ch == b'-' {
                ch = b'+';
            }
            swapped.push(HunkLine { ch, text });
            old_i += 1;
        }
        swapped.push(HunkLine {
            ch: b'^',
            text: Vec::new(),
        });
        std::mem::swap(&mut self.ptrn_lines, &mut self.repl_lines);
        self.lines = swapped;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePatch {
    pub kind: DiffKind,
    pub old_name: Option<String>,
    pub new_name: Option<String>,
    pub index_name: Option<String>,
    pub old_timestr: String,
    pub new_timestr: String,
    pub old_nonexistent: u8,
    pub new_nonexistent: u8,
    /// Timestamp seconds; -1 means absent. Epoch (0) marks `/dev/null`.
    pub old_stamp: i64,
    pub new_stamp: i64,
    pub old_mode: u32,
    pub new_mode: u32,
    pub git: bool,
    pub rename: bool,
    pub copy: bool,
    pub hunks: Vec<Hunk>,
    /// Ed script, without the `w`/`q` that patch appends itself.
    pub ed_script: Vec<u8>,
    /// Bytes before the first hunk, printed with a `|` when no file is chosen.
    pub leading: Vec<u8>,
    /// 1-based input line of the first hunk (or of the diff header).
    pub report_line: i64,
    /// Set when a later hunk in this file is malformed. Earlier hunks are
    /// still applied; GNU patch dies when it reads the bad hunk.
    pub parse_error: Option<String>,
    /// Drop a trailing CR from hunk lines. Cleared by `--binary`.
    pub strip_trailing_cr: bool,
    /// Columns that were in front of every line of the hunks.
    pub indent: i64,
    /// First word after `Prereq:`, the way GNU stores `revision`.
    pub prereq: Option<String>,
    /// How many `Prereq:` lines had more than one word.
    pub prereq_multi: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    pub files: Vec<FilePatch>,
    pub only_garbage: bool,
    pub trailing_garbage: bool,
}

#[derive(Clone, Debug)]
struct SrcLine {
    num: i64,
    raw: Vec<u8>,
    nl: bool,
}

/// `need_header` matches GNU `there_is_another_patch`: a bare ed or normal
/// script is garbage unless `-e`/`-n`, an explicit filename, or POSIX mode
/// already supplied the name. `forced` is `-u`, `-c`, `-n`, or `-e`.
pub fn parse_patch_ex(
    input: &[u8],
    need_header: bool,
    mut forced: ForcedDiff,
    binary: bool,
) -> Result<Parsed, String> {
    let lines = split_lines(input);
    if lines.is_empty() {
        return Ok(Parsed {
            files: Vec::new(),
            only_garbage: false,
            trailing_garbage: false,
        });
    }
    let mut files = Vec::new();
    let mut index = 0usize;
    while index < lines.len() {
        let need_header = need_header && !matches!(forced, ForcedDiff::Normal | ForcedDiff::Ed);
        if lines[index..].iter().all(|line| line.raw.is_empty()) {
            break;
        }
        let (file, next) = parse_one(&lines, index, need_header, forced, binary)?;
        if file.is_none() && files.is_empty() {
            return Ok(Parsed {
                files,
                only_garbage: true,
                trailing_garbage: false,
            });
        }
        if file.is_none() {
            return Ok(Parsed {
                files,
                only_garbage: false,
                trailing_garbage: true,
            });
        }
        let file = file.unwrap();
        let stop = file.parse_error.is_some();
        files.push(file);
        // `-u`, `-c`, `-n`, and `-e` name the format of the first diff only.
        forced = ForcedDiff::Unspecified;
        // GNU dies when it reads a bad hunk, so nothing after it is a new file.
        if stop || next <= index {
            break;
        }
        index = next;
    }
    Ok(Parsed {
        files,
        only_garbage: false,
        trailing_garbage: false,
    })
}

fn split_lines(input: &[u8]) -> Vec<SrcLine> {
    let mut lines = Vec::new();
    if input.is_empty() {
        return lines;
    }
    let mut start = 0usize;
    let mut num = 1i64;
    for (i, &byte) in input.iter().enumerate() {
        if byte == b'\n' {
            lines.push(SrcLine {
                num,
                raw: input[start..i].to_vec(),
                nl: true,
            });
            start = i + 1;
            num += 1;
        }
    }
    if start < input.len() {
        lines.push(SrcLine {
            num,
            raw: input[start..].to_vec(),
            nl: false,
        });
    }
    lines
}

fn line_str(line: &SrcLine) -> String {
    String::from_utf8_lossy(&line.raw).into_owned()
}

fn starts_with(line: &SrcLine, prefix: &str) -> bool {
    line.raw.starts_with(prefix.as_bytes())
}

pub fn parse_patch(input: &[u8]) -> Result<Parsed, String> {
    parse_patch_ex(input, false, ForcedDiff::Unspecified, false)
}

/// GNU `intuit_diff_type` only keeps a hunk whose kind matches `-u`/`-c`/`-n`/`-e`.
fn force_accepts(forced: ForcedDiff, kind: DiffKind) -> bool {
    match forced {
        ForcedDiff::Unspecified => true,
        ForcedDiff::Unified => matches!(kind, DiffKind::Unified | DiffKind::GitBinary),
        ForcedDiff::Context => matches!(kind, DiffKind::Context | DiffKind::NewContext),
        ForcedDiff::Normal => kind == DiffKind::Normal,
        ForcedDiff::Ed => kind == DiffKind::Ed,
    }
}

fn parse_one(
    lines: &[SrcLine],
    start: usize,
    mut need_header: bool,
    forced: ForcedDiff,
    binary: bool,
) -> Result<(Option<FilePatch>, usize), String> {
    let mut index = start;
    let mut old_name = None;
    let mut new_name = None;
    let mut index_name = None;
    let mut old_timestr = String::new();
    let mut new_timestr = String::new();
    let mut old_stamp = -1i64;
    let mut new_stamp = -1i64;
    let mut old_mode = 0u32;
    let mut new_mode = 0u32;
    let mut old_nonexistent = 0u8;
    let mut new_nonexistent = 0u8;
    let mut git = false;
    let mut rename = false;
    let mut copy = false;
    let mut extended = false;
    let mut kind = None;
    let mut hunks = Vec::new();
    let mut ed_script = Vec::new();
    // First ed command. GNU still returns an ed script at EOF under `-u`/`-c`/`-n`.
    let mut ed_at: Option<usize> = None;
    let mut prereq: Option<String> = None;
    let mut prereq_multi = 0u32;
    // GNU records this from Index, ---, +++, the first ed/normal command,
    // and the context range line. The last of those wins. `--binary` clears it.
    let mut strip_cr = false;

    while index < lines.len() {
        let line = &lines[index];
        let text = line_str(line);
        let trimmed = trim_indent(&text);

        if trimmed.starts_with("diff --git ") {
            // The patch before this one ends here if it has something to do.
            // Other headers seen so far were text, or a diff without hunks.
            if extended {
                break;
            }
            need_header = false;
            (old_name, new_name) = git_pair(trimmed.as_bytes()).unzip();
            old_timestr.clear();
            new_timestr.clear();
            old_stamp = -1;
            new_stamp = -1;
            git = true;
            index += 1;
            continue;
        }
        if git && trimmed.starts_with("index ") {
            if let Some((old_sha, new_sha, mode)) = parse_index(trimmed.as_bytes()) {
                old_nonexistent = sha_nonexistent(&old_sha);
                new_nonexistent = sha_nonexistent(&new_sha);
                if let Some(mode) = mode {
                    old_mode = mode;
                    new_mode = mode;
                }
                extended = true;
            }
            index += 1;
            continue;
        }
        if git {
            if let Some(rest) = trimmed.strip_prefix("new file mode ") {
                new_mode = fetch_mode(rest.as_bytes());
                old_nonexistent = 2;
                extended = true;
                index += 1;
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("deleted file mode ") {
                old_mode = fetch_mode(rest.as_bytes());
                new_nonexistent = 2;
                extended = true;
                index += 1;
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("old mode ") {
                old_mode = fetch_mode(rest.as_bytes());
                extended = true;
                index += 1;
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("new mode ") {
                new_mode = fetch_mode(rest.as_bytes());
                extended = true;
                index += 1;
                continue;
            }
        }
        if git && (trimmed.starts_with("rename from ") || trimmed.starts_with("rename to ")) {
            rename = true;
            extended = true;
            index += 1;
            continue;
        }
        if git && (trimmed.starts_with("copy from ") || trimmed.starts_with("copy to ")) {
            copy = true;
            extended = true;
            index += 1;
            continue;
        }
        if git && trimmed.starts_with("GIT binary patch") {
            kind = Some(DiffKind::GitBinary);
            index += 1;
            while index < lines.len() && !starts_with(&lines[index], "diff --git ") {
                index += 1;
            }
            break;
        }
        if let Some(rest) = trimmed.strip_prefix("Index:") {
            let (name, _) = fetch_name(rest.as_bytes());
            index_name = name;
            need_header = false;
            strip_cr = line_has_cr(line);
            index += 1;
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("Prereq:") {
            let (word, multi) = take_prereq(rest);
            if multi {
                prereq_multi += 1;
            }
            // An empty `Prereq:` clears a word seen earlier, as GNU does.
            prereq = word;
            index += 1;
            continue;
        }
        if is_minus_header(trimmed.as_bytes()) {
            if kind.is_some() || !hunks.is_empty() {
                break;
            }
            // `+++` is stored first and swapped when `@@` is seen, matching
            // GNU. A `---` line is the name that becomes the old name.
            let (name, timestr, stamp) = fetch_name_stamp(&trimmed.as_bytes()[4..]);
            new_name = name;
            new_timestr = timestr;
            new_stamp = stamp;
            need_header = false;
            strip_cr = line_has_cr(line);
            index += 1;
            continue;
        }
        if is_plus_header(trimmed.as_bytes()) {
            let (name, timestr, stamp) = fetch_name_stamp(&trimmed.as_bytes()[4..]);
            old_name = name;
            old_timestr = timestr;
            old_stamp = stamp;
            need_header = false;
            strip_cr = line_has_cr(line);
            index += 1;
            continue;
        }
        if is_star_header(trimmed.as_bytes()) {
            let (name, timestr, stamp) = fetch_name_stamp(&trimmed.as_bytes()[4..]);
            old_name = name;
            old_timestr = timestr;
            old_stamp = stamp;
            need_header = false;
            index += 1;
            continue;
        }
        if trimmed.starts_with("@@ -") {
            if need_header || !force_accepts(forced, DiffKind::Unified) {
                index += 1;
                continue;
            }
            std::mem::swap(&mut old_name, &mut new_name);
            std::mem::swap(&mut old_timestr, &mut new_timestr);
            std::mem::swap(&mut old_stamp, &mut new_stamp);
            kind = Some(DiffKind::Unified);
            note_range_nonexistent(
                trimmed.as_bytes(),
                old_stamp,
                new_stamp,
                &mut old_nonexistent,
                &mut new_nonexistent,
            );
            break;
        }
        if is_star_separator(&trimmed)
            && !need_header
            && force_accepts(forced, DiffKind::Context)
            && let Some(next) = lines.get(index + 1)
        {
            let (next_indent, _) = line_indent(&next.raw);
            let next_trim = trim_indent(&line_str(next));
            if next_indent == line_indent(line.raw.as_slice()).0
                && looks_like_context_range(next_trim.as_bytes())
            {
                // The range line, not the `---` header, decides for context.
                strip_cr = line_has_cr(next);
                kind = Some(DiffKind::Context);
                break;
            }
        }
        if !need_header
            && force_accepts(forced, DiffKind::Normal)
            && is_normal_command(trimmed.as_bytes())
        {
            // `3d2` is a normal command, not an ed command letter. A later
            // lone `.` must not select ed (GNU `first_ed_command_letter`).
            // Real ed commands are recognized below.
            let body = lines[index..(index + 7).min(lines.len())].to_vec();
            if looks_normal_body(&unindent(body, line_indent(&line.raw).0), 0) {
                strip_cr = line_has_cr(line);
                kind = Some(DiffKind::Normal);
                break;
            }
        }
        if !need_header && is_ed_command(trimmed.as_bytes()) {
            if ed_at.is_none() {
                ed_at = Some(index);
            }
            // `-e` accepts the first ed command. Without a force flag, a normal
            // command followed by a lone dot is not an ed script.
            if force_accepts(forced, DiffKind::Ed) {
                let forced_ed = matches!(forced, ForcedDiff::Ed);
                if forced_ed || looks_ed_body(lines, index) {
                    strip_cr = line_has_cr(line);
                    kind = Some(DiffKind::Ed);
                    break;
                }
            }
        }
        // Leading commentary before a real header.
        index += 1;
        if index - start > lines.len() {
            break;
        }
    }

    // A git diff can end without a hunk. The line behind it is not part of it.
    let has_hunk = kind.is_some() || ed_at.is_some();
    if kind.is_none() {
        if let Some(at) = ed_at.filter(|_| !matches!(forced, ForcedDiff::Unspecified)) {
            // `intuit_diff_type` returns ED_DIFF at EOF when an ed command was
            // seen, before the extended-header fallback, for every diff_type.
            strip_cr = line_has_cr(&lines[at]);
            index = at;
            kind = Some(DiffKind::Ed);
        } else if extended {
            // A git diff without hunks can still change a mode or a name.
            kind = Some(DiffKind::Unified);
        } else {
            return Ok((None, start));
        }
    }

    let mut kind = kind.unwrap();
    let hunk_at = index;
    let report_line = lines.get(hunk_at).or(lines.last()).map(|line| line.num).unwrap_or(1);
    let leading = join_lines(&lines[start..hunk_at.min(lines.len())]);
    // GNU takes the indent of the hunk header off every line that follows.
    // shortcut: this copies all lines per diff, CRs included; share the copy if
    // indented patches with thousands of files become slow.
    let indent = lines.get(hunk_at).filter(|_| has_hunk).map_or(0, |line| line_indent(&line.raw).0);
    let says_strip_cr = strip_cr && !binary;
    let unindented;
    let lines = if indent > 0 {
        let source = if says_strip_cr { strip_trailing_crs(lines) } else { lines.to_vec() };
        unindented = unindent(source, indent);
        strip_cr = false;
        &unindented[..]
    } else {
        lines
    };
    let mut parse_error = None;
    if binary {
        strip_cr = false;
    }
    // Hunk text is re-read with CRs removed. The scan above kept them, which
    // is how GNU decides whether to strip in the first place.
    let stripped;
    let src: &[SrcLine] = if strip_cr {
        stripped = strip_trailing_crs(lines);
        &stripped
    } else {
        lines
    };

    match kind {
        DiffKind::Unified => {
            while index < src.len() && line_str(&src[index]).trim_start().starts_with("@@ -") {
                match parse_unified_hunk(src, index) {
                    Ok((hunk, next)) => {
                        hunks.push(hunk);
                        index = next;
                    }
                    Err(err) => {
                        parse_error = Some(err);
                        break;
                    }
                }
            }
        }
        DiffKind::Context | DiffKind::NewContext => {
            let parsed = parse_context_hunks(src, index, old_stamp);
            hunks = parsed.hunks;
            index = parsed.index;
            if parsed.new_context {
                kind = DiffKind::NewContext;
            }
            parse_error = parsed.error;
            if parsed.old_nonexistent != 0 {
                old_nonexistent = parsed.old_nonexistent;
            }
            if parsed.new_deleted {
                new_nonexistent = 1 + u8::from(new_stamp == 0);
            }
        }
        DiffKind::Normal => {
            while index < src.len() && is_normal_command(line_str(&src[index]).as_bytes()) {
                match parse_normal_hunk(src, index) {
                    Ok((hunk, next)) => {
                        hunks.push(hunk);
                        index = next;
                    }
                    Err(err) => {
                        parse_error = Some(err);
                        break;
                    }
                }
            }
        }
        DiffKind::Ed => {
            // Follow GNU do_ed_script: copy a line in command position only
            // when it is an ed command, copy a/c/i text through the lone
            // ".", and stop on the first other line in command position.
            let mut in_text = false;
            while index < src.len() {
                let text = line_str(&src[index]);
                let trimmed = trim_indent(&text);
                if in_text {
                    push_raw(&mut ed_script, &src[index]);
                    index += 1;
                    if trimmed == "." {
                        in_text = false;
                    }
                    continue;
                }
                if (is_minus_header(trimmed.as_bytes()) || trimmed.starts_with("diff "))
                    && !ed_script.is_empty()
                {
                    break;
                }
                if let Some(letter) = ed_command_letter(trimmed.as_bytes()) {
                    push_raw(&mut ed_script, &src[index]);
                    index += 1;
                    if matches!(letter, b'a' | b'c' | b'i') {
                        in_text = true;
                    }
                    continue;
                }
                if ed_script.is_empty() {
                    index += 1;
                    continue;
                }
                // Leave the parser on this line, as GNU next_intuit_at does.
                break;
            }
        }
        DiffKind::GitBinary => {}
    }

    let mut file = finish(
        kind,
        old_name,
        new_name,
        index_name,
        old_timestr,
        new_timestr,
        old_nonexistent,
        new_nonexistent,
        old_stamp,
        new_stamp,
        old_mode,
        new_mode,
        git,
        rename,
        copy,
        hunks,
        ed_script,
        leading,
        report_line,
        says_strip_cr,
    );
    file.parse_error = parse_error;
    file.prereq = prereq;
    file.indent = indent;
    file.prereq_multi = prereq_multi;
    Ok((Some(file), index))
}

#[allow(clippy::too_many_arguments)]
fn finish(
    kind: DiffKind,
    old_name: Option<String>,
    new_name: Option<String>,
    index_name: Option<String>,
    old_timestr: String,
    new_timestr: String,
    old_nonexistent: u8,
    new_nonexistent: u8,
    old_stamp: i64,
    new_stamp: i64,
    old_mode: u32,
    new_mode: u32,
    git: bool,
    rename: bool,
    copy: bool,
    hunks: Vec<Hunk>,
    ed_script: Vec<u8>,
    leading: Vec<u8>,
    report_line: i64,
    strip_trailing_cr: bool,
) -> FilePatch {
    FilePatch {
        kind,
        old_name,
        new_name,
        index_name,
        old_timestr,
        new_timestr,
        old_nonexistent,
        new_nonexistent,
        old_stamp,
        new_stamp,
        old_mode,
        new_mode,
        git,
        rename,
        copy,
        hunks,
        ed_script,
        leading,
        report_line,
        parse_error: None,
        strip_trailing_cr,
        indent: 0,
        prereq: None,
        prereq_multi: 0,
    }
}

/// First word after `Prereq:`. A later word sets the multi-word flag.
/// Whitespace matches C `isspace` (space, tab, CR, LF, VT, FF).
fn take_prereq(rest: &str) -> (Option<String>, bool) {
    let bytes = rest.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && is_c_space(bytes[i]) {
        i += 1;
    }
    if i == bytes.len() {
        return (None, false);
    }
    let start = i;
    while i < bytes.len() && !is_c_space(bytes[i]) {
        i += 1;
    }
    let word = String::from_utf8_lossy(&bytes[start..i]).into_owned();
    while i < bytes.len() && is_c_space(bytes[i]) {
        i += 1;
    }
    (Some(word), i < bytes.len())
}

fn is_c_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

/// GNU `scan_input`: `rev` must be a whitespace-bounded word.
///
/// The search window stops where a match would end at EOF, so a word that
/// fills the file is missed. A match that ends on the second-to-last byte
/// does not require a following space (`s + 1 == limrev`).
pub(crate) fn revision_present(data: &[u8], rev: &[u8]) -> bool {
    if rev.is_empty() || rev.len() > data.len() {
        return false;
    }
    let limrev = data.len() - rev.len();
    let mut s = 0usize;
    while s < limrev {
        let Some(rel) = data[s..limrev].iter().position(|&byte| byte == rev[0]) else {
            break;
        };
        s += rel;
        let end = s + rev.len();
        let left_ok = s == 0 || is_c_space(data[s - 1]);
        let right_ok = s + 1 == limrev || is_c_space(data[end]);
        if data[s..end] == *rev && left_ok && right_ok {
            return true;
        }
        s += 1;
    }
    false
}

fn line_has_cr(line: &SrcLine) -> bool {
    line.nl && line.raw.last() == Some(&b'\r')
}

fn strip_trailing_crs(lines: &[SrcLine]) -> Vec<SrcLine> {
    lines
        .iter()
        .map(|line| {
            let mut raw = line.raw.clone();
            if line_has_cr(line) {
                raw.pop();
            }
            SrcLine {
                num: line.num,
                raw,
                nl: line.nl,
            }
        })
        .collect()
}

fn unindent(mut lines: Vec<SrcLine>, indent: i64) -> Vec<SrcLine> {
    for line in &mut lines {
        line.raw = strip_indent_cols(&line.raw, indent).to_vec();
    }
    lines
}

fn push_raw(buf: &mut Vec<u8>, line: &SrcLine) {
    buf.extend_from_slice(&line.raw);
    if line.nl {
        buf.push(b'\n');
    }
}

fn join_lines(lines: &[SrcLine]) -> Vec<u8> {
    let mut out = Vec::new();
    for line in lines {
        push_raw(&mut out, line);
    }
    out
}

fn trim_indent(text: &str) -> String {
    let (_, rest) = line_indent(text.as_bytes());
    String::from_utf8_lossy(&text.as_bytes()[rest..]).into_owned()
}

/// Visual indent of leading blanks and `X`, matching GNU `intuit_diff_type`.
fn line_indent(raw: &[u8]) -> (i64, usize) {
    let mut indent = 0i64;
    let mut index = 0usize;
    while index < raw.len() && matches!(raw[index], b' ' | b'\t' | b'X') {
        if raw[index] == b'\t' {
            indent = (indent + 8) & !7;
        } else {
            indent += 1;
        }
        index += 1;
    }
    (indent, index)
}

fn is_star_separator(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut stars = 0usize;
    while stars < bytes.len() && bytes[stars] == b'*' {
        stars += 1;
    }
    stars >= 8
}

/// Text after a `********` separator, including the leading blank, without a newline.
fn star_function(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut stars = 0usize;
    while stars < bytes.len() && bytes[stars] == b'*' {
        stars += 1;
    }
    if stars < bytes.len() && bytes[stars].is_ascii_whitespace() {
        bytes[stars..].to_vec()
    } else {
        Vec::new()
    }
}

struct ContextParse {
    hunks: Vec<Hunk>,
    index: usize,
    new_context: bool,
    error: Option<String>,
    old_nonexistent: u8,
    /// First hunk replaced nothing and started at line 1 (a deletion).
    new_deleted: bool,
}

fn parse_unified_hunk(lines: &[SrcLine], start: usize) -> Result<(Hunk, usize), String> {
    let header = line_str(&lines[start]);
    let header = trim_indent(&header);
    let bytes = header.as_bytes();
    if bytes.len() < 4 {
        return Err(malformed(lines, start));
    }
    let mut s = 4usize; // past "@@ -"
    let (old_first, next) = scan_linenum(bytes, s).ok_or_else(|| malformed(lines, start))?;
    s = next;
    let (mut old_first, ptrn_lines) = if s < bytes.len() && bytes[s] == b',' {
        let (count, next) = scan_linenum(bytes, s + 1).ok_or_else(|| malformed(lines, start))?;
        s = next;
        (old_first, count)
    } else {
        (old_first, 1)
    };
    if s < bytes.len() && bytes[s] == b' ' {
        s += 1;
    }
    if s >= bytes.len() || bytes[s] != b'+' {
        return Err(malformed(lines, start));
    }
    s += 1;
    let (new_first, next) = scan_linenum(bytes, s).ok_or_else(|| malformed(lines, start))?;
    s = next;
    let (mut new_first, repl_lines) = if s < bytes.len() && bytes[s] == b',' {
        let (count, next) = scan_linenum(bytes, s + 1).ok_or_else(|| malformed(lines, start))?;
        s = next;
        (new_first, count)
    } else {
        (new_first, 1)
    };
    if s < bytes.len() && bytes[s] == b' ' {
        s += 1;
    }
    if s >= bytes.len() || bytes[s] != b'@' {
        return Err(malformed(lines, start));
    }
    s += 1;
    let c_function = if s < bytes.len() && bytes[s] == b'@' {
        s += 1;
        if s < bytes.len() && bytes[s] == b' ' {
            bytes[s..].to_vec()
        } else {
            Vec::new()
        }
    } else if s < bytes.len() && bytes[s] == b'@' {
        Vec::new()
    } else {
        // A single `@` is enough for GNU after the counts; a second is usual.
        Vec::new()
    };
    if ptrn_lines == 0 {
        old_first = old_first
            .checked_add(1)
            .ok_or_else(|| malformed(lines, start))?;
    }
    if repl_lines == 0 {
        new_first = new_first
            .checked_add(1)
            .ok_or_else(|| malformed(lines, start))?;
    }

    if ptrn_lines == 0 && repl_lines == 0 {
        // GNU has built the line for the new side when it notices.
        return Err(format!(
            "malformed patch at line {}: --- {new_first},{} ----\n",
            lines[start].num,
            new_first - 1
        ));
    }

    let mut body: Vec<(u8, Vec<u8>, bool)> = Vec::new();
    let mut index = start + 1;
    let mut got_old = 0i64;
    let mut got_new = 0i64;
    let mut context_run = 0i64;
    let mut prefix_context = -1i64;
    let mut chopped_blank = false;
    while got_old < ptrn_lines || got_new < repl_lines {
        if index >= lines.len() {
            // GNU fills a chopped blank (" \n") while fewer than 4 replacement
            // lines remain (`p_max - filldst < 3`). A blank that does not fit,
            // or a hunk that is only those blanks, is `malformed` with that
            // buffer. A larger gap is a plain unexpected EOF.
            if repl_lines - got_new < 4 {
                if got_old >= ptrn_lines || got_new >= repl_lines {
                    return Err(malformed_blank(lines));
                }
                body.push((b' ', b"\n".to_vec(), true));
                got_old += 1;
                got_new += 1;
                context_run += 1;
                chopped_blank = true;
                continue;
            }
            return Err("unexpected end of file in patch".to_string());
        }
        let mut raw = lines[index].raw.clone();
        let nl = lines[index].nl;
        index += 1;
        if raw.first() == Some(&b'\\') {
            // GNU 2.8.1 treats "\ No newline" as a marker only when the
            // previous body line has text besides its newline (1 < chars_read).
            // An empty line leaves the marker for the normal malformed check.
            let has_text = body
                .last()
                .is_some_and(|last| last.1.last() == Some(&b'\n') && last.1.len() > 1);
            // Only the last line of a side can lack its newline.
            let side_ends = body.last().is_some_and(|(ch, _, on_old)| {
                (*on_old && got_old == ptrn_lines) || (*ch != b'-' && got_new == repl_lines)
            });
            if has_text && side_ends {
                body.last_mut().unwrap().1.pop();
                continue;
            }
            return Err(malformed(lines, index - 1));
        }
        let (ch, text) = if raw.is_empty() || raw[0] == b'\t' {
            (b' ', with_nl(raw, nl))
        } else {
            let ch = raw[0];
            raw.remove(0);
            if matches!(ch, b'-' | b'+' | b' ' | b'\\') {
                (ch, with_nl(raw, nl))
            } else {
                return Err(malformed(lines, index.saturating_sub(1)));
            }
        };
        let ch = if ch == b'=' { b' ' } else { ch };
        let is_context = ch == b' ';
        match ch {
            b'-' => {
                if got_old >= ptrn_lines {
                    return Err(malformed(lines, start));
                }
                body.push((b'-', text, true));
                got_old += 1;
            }
            b' ' => {
                if got_old >= ptrn_lines {
                    return Err(malformed(lines, start));
                }
                body.push((b' ', text, true));
                got_old += 1;
                got_new += 1;
            }
            b'+' => {
                if got_new >= repl_lines {
                    return Err(malformed(lines, start));
                }
                body.push((b'+', text, false));
                got_new += 1;
            }
            _ => return Err(malformed(lines, start)),
        }
        if is_context {
            context_run += 1;
        } else if prefix_context < 0 {
            prefix_context = context_run;
            context_run = 0;
        } else {
            context_run = 0;
        }
    }
    // A "\ No newline" marker that follows the line filling the hunk counts
    // is never reached by the loop above. GNU patch peeks at it with
    // incomplete_line while it stores the last line of the old or new side,
    // and drops that line's newline when the line has text besides the
    // newline (1 < chars_read). An empty last line does not peek, so the
    // marker stays for whatever follows the hunk, as before.
    if index < lines.len() && lines[index].raw.first() == Some(&b'\\') {
        let last_has_text = body
            .last()
            .is_some_and(|last| last.1.last() == Some(&b'\n') && last.1.len() > 1);
        if last_has_text {
            if let Some(last) = body.last_mut() {
                last.1.pop();
            }
            index += 1;
        }
    }
    if prefix_context < 0 {
        // A hunk of pure context is malformed. An empty pattern (creation)
        // records a prefix of 0 when the only lines are insertions.
        if ptrn_lines == 0 {
            prefix_context = 0;
        } else if chopped_blank {
            return Err(malformed_blank(lines));
        } else {
            return Err(malformed(lines, start));
        }
    }
    let suffix_context = context_run;

    let mut hunk_lines = Vec::new();
    hunk_lines.push(HunkLine {
        ch: b'*',
        text: format!(
            "*** {old_first},{end} ****\n",
            end = old_first + ptrn_lines - 1
        )
        .into_bytes(),
    });
    let mut new_lines = Vec::new();
    for (ch, text, on_old) in body {
        if on_old {
            if ch == b' ' {
                new_lines.push(HunkLine {
                    ch,
                    text: text.clone(),
                });
            }
            hunk_lines.push(HunkLine { ch, text });
        } else {
            new_lines.push(HunkLine { ch, text });
        }
    }
    hunk_lines.push(HunkLine {
        ch: b'=',
        text: format!(
            "--- {new_first},{end} ----\n",
            end = new_first + repl_lines - 1
        )
        .into_bytes(),
    });
    hunk_lines.extend(new_lines);
    hunk_lines.push(HunkLine {
        ch: b'^',
        text: Vec::new(),
    });

    Ok((
        Hunk {
            old_first,
            new_first,
            ptrn_lines,
            repl_lines,
            prefix_context,
            suffix_context,
            lines: hunk_lines,
            c_function,
        },
        index,
    ))
}

fn with_nl(mut text: Vec<u8>, nl: bool) -> Vec<u8> {
    if nl {
        text.push(b'\n');
    }
    text
}

fn malformed(lines: &[SrcLine], index: usize) -> String {
    let (num, text) = lines
        .get(index)
        .map(|line| (line.num, line_str(line)))
        .unwrap_or((0, String::new()));
    // GNU's patch buffer still holds the trailing newline, and `fatal`
    // appends another, so the message is followed by a blank line.
    format!("malformed patch at line {num}: {text}\n")
}

/// EOF while GNU is inventing chopped context. `patchbuf` is `" \n"`.
fn malformed_blank(lines: &[SrcLine]) -> String {
    let num = lines.last().map(|line| line.num).unwrap_or(0);
    format!("malformed patch at line {num}:  \n")
}

fn scan_linenum(bytes: &[u8], mut index: usize) -> Option<(i64, usize)> {
    if index >= bytes.len() || !bytes[index].is_ascii_digit() {
        return None;
    }
    let mut value = 0i64;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        value = value
            .saturating_mul(10)
            .saturating_add(i64::from(bytes[index] - b'0'));
        index += 1;
    }
    Some((value, index))
}

/// `last - first + 1` without wrapping. A delete such as `1,3d0` is
/// `0 - 1 + 1`, which fits. `0,i64::MAX` does not.
fn span_len(last: i64, first: i64) -> Option<i64> {
    let wide = i128::from(last) - i128::from(first) + 1;
    i64::try_from(wide).ok()
}

fn note_range_nonexistent(
    header: &[u8],
    old_stamp: i64,
    new_stamp: i64,
    old_nonexistent: &mut u8,
    new_nonexistent: &mut u8,
) {
    // header begins at "@@ -"
    let bytes = header;
    let mut s = 4usize;
    if s < bytes.len()
        && bytes[s] == b'0'
        && (s + 1 >= bytes.len() || !bytes[s + 1].is_ascii_digit())
    {
        *old_nonexistent = 1 + u8::from(old_stamp == 0);
    }
    while s < bytes.len() && bytes[s] != b' ' && bytes[s] != b'\n' {
        s += 1;
    }
    while s < bytes.len() && bytes[s] == b' ' {
        s += 1;
    }
    if s + 1 < bytes.len()
        && bytes[s] == b'+'
        && bytes[s + 1] == b'0'
        && (s + 2 >= bytes.len() || !bytes[s + 2].is_ascii_digit())
    {
        *new_nonexistent = 1 + u8::from(new_stamp == 0);
    }
}

fn parse_normal_hunk(lines: &[SrcLine], start: usize) -> Result<(Hunk, usize), String> {
    let header = trim_indent(&line_str(&lines[start]));
    let bytes = header.as_bytes();
    let (mut old_first, mut s) = scan_linenum(bytes, 0).ok_or_else(|| malformed(lines, start))?;
    let ptrn_lines = if s < bytes.len() && bytes[s] == b',' {
        let (last, next) = scan_linenum(bytes, s + 1).ok_or_else(|| malformed(lines, start))?;
        s = next;
        span_len(last, old_first).ok_or_else(|| malformed(lines, start))?
    } else if s < bytes.len() && bytes[s] == b'a' {
        0
    } else {
        1
    };
    let kind = *bytes.get(s).ok_or_else(|| malformed(lines, start))?;
    if kind == b'a' {
        old_first = old_first
            .checked_add(1)
            .ok_or_else(|| malformed(lines, start))?;
    }
    s += 1;
    let (mut new_first, next) = scan_linenum(bytes, s).ok_or_else(|| malformed(lines, start))?;
    s = next;
    let new_last = if s < bytes.len() && bytes[s] == b',' {
        let (last, _) = scan_linenum(bytes, s + 1).ok_or_else(|| malformed(lines, start))?;
        last
    } else {
        new_first
    };
    if kind == b'd' {
        new_first = new_first
            .checked_add(1)
            .ok_or_else(|| malformed(lines, start))?;
    }
    let repl_lines = span_len(new_last, new_first).ok_or_else(|| malformed(lines, start))?;
    let mut index = start + 1;
    let mut old_lines = Vec::new();
    for n in 0..ptrn_lines {
        if index >= lines.len() {
            return Err(format!(
                "unexpected end of file in patch at line {}",
                lines.last().map(|line| line.num).unwrap_or(0)
            ));
        }
        let raw = &lines[index].raw;
        if raw.len() < 2 || raw[0] != b'<' || !raw[1].is_ascii_whitespace() {
            return Err(format!(
                "'<' followed by space or tab expected at line {} of patch",
                lines[index].num
            ));
        }
        let mut text = raw[2..].to_vec();
        if lines[index].nl {
            text.push(b'\n');
        }
        if n + 1 == ptrn_lines {
            drop_incomplete(&mut text, lines, index);
        }
        old_lines.push(text);
        index += 1;
    }
    if kind == b'c' {
        if index >= lines.len() {
            let num = lines.last().map(|line| line.num).unwrap_or(0);
            return Err(format!("unexpected end of file in patch at line {num}"));
        }
        if !lines[index].raw.starts_with(b"-") {
            return Err(format!("'---' expected at line {} of patch", lines[index].num));
        }
        index += 1;
    }
    let mut new_lines = Vec::new();
    for n in 0..repl_lines {
        if index >= lines.len() {
            let num = lines.last().map(|line| line.num).unwrap_or(0);
            return Err(format!("unexpected end of file in patch at line {num}"));
        }
        let raw = &lines[index].raw;
        if raw.len() < 2 || raw[0] != b'>' || !raw[1].is_ascii_whitespace() {
            return Err(format!(
                "'>' followed by space or tab expected at line {} of patch",
                lines[index].num
            ));
        }
        let mut text = raw[2..].to_vec();
        if lines[index].nl {
            text.push(b'\n');
        }
        if n + 1 == repl_lines {
            drop_incomplete(&mut text, lines, index);
        }
        new_lines.push(text);
        index += 1;
    }
    let mut hunk_lines = vec![HunkLine {
        ch: b'*',
        text: format!("*** {old_first},{}\n", old_first + ptrn_lines - 1).into_bytes(),
    }];
    for text in old_lines {
        hunk_lines.push(HunkLine { ch: b'-', text });
    }
    hunk_lines.push(HunkLine {
        ch: b'=',
        text: format!("--- {new_first},{new_last}\n").into_bytes(),
    });
    for text in new_lines {
        hunk_lines.push(HunkLine { ch: b'+', text });
    }
    hunk_lines.push(HunkLine {
        ch: b'^',
        text: Vec::new(),
    });
    Ok((
        Hunk {
            old_first,
            new_first,
            ptrn_lines,
            repl_lines,
            prefix_context: 0,
            suffix_context: 0,
            lines: hunk_lines,
            c_function: Vec::new(),
        },
        index,
    ))
}

fn drop_incomplete(text: &mut Vec<u8>, lines: &[SrcLine], index: usize) {
    let Some(next) = lines.get(index + 1) else {
        return;
    };
    // GNU 2.8.1 uses 3 < chars_read: the two-character prefix plus text
    // besides the newline. An empty "< " / "> " line keeps its newline.
    if next.raw.first() == Some(&b'\\') && text.last() == Some(&b'\n') && text.len() > 1 {
        text.pop();
    }
}

fn parse_context_hunks(lines: &[SrcLine], mut index: usize, old_stamp: i64) -> ContextParse {
    let mut hunks = Vec::new();
    let mut new_context = false;
    let mut pending_function = Vec::new();
    let mut old_nonexistent = 0u8;
    let mut new_deleted = false;
    let mut saw = false;
    let mut error = None;
    let mut hunk_at = usize::MAX;
    let mut prev_prefix = 0i64;
    while index < lines.len() {
        let text = trim_indent(&line_str(&lines[index]));
        if is_star_separator(&text) {
            pending_function = star_function(&text);
            index += 1;
            if let Err(err) = check_context_start(lines, index) {
                error = Some(err);
                break;
            }
            hunk_at = index;
            continue;
        }
        if index != hunk_at {
            break;
        }
        match parse_context_hunk(lines, index, old_stamp, prev_prefix) {
            Ok(mut built) => {
                built.hunk.c_function = std::mem::take(&mut pending_function);
                new_context |= built.new_style;
                prev_prefix = built.hunk.prefix_context;
                if !saw {
                    old_nonexistent = built.old_nonexistent;
                    new_deleted = built.new_deleted;
                    saw = true;
                }
                hunks.push(built.hunk);
                index = built.next;
            }
            Err(err) => {
                return ContextParse {
                    hunks,
                    index,
                    new_context,
                    error: Some(err),
                    old_nonexistent,
                    new_deleted,
                };
            }
        }
    }
    ContextParse {
        hunks,
        index,
        new_context,
        error,
        old_nonexistent,
        new_deleted,
    }
}

/// A row of stars starts a hunk. Without this check the rest of a damaged
/// patch would count as text behind it, and be ignored.
fn check_context_start(lines: &[SrcLine], index: usize) -> Result<(), String> {
    let Some(line) = lines.get(index) else {
        return Err("unexpected end of file in patch".to_string());
    };
    let text = trim_indent(&line_str(line));
    if is_star_separator(&text) {
        return Err(format!("unexpected end of hunk at line {}", line.num));
    }
    if !text.starts_with("*** ") {
        return Err(malformed(lines, index));
    }
    Ok(())
}

struct BuiltContext {
    hunk: Hunk,
    next: usize,
    new_style: bool,
    old_nonexistent: u8,
    new_deleted: bool,
}

fn parse_context_hunk(
    lines: &[SrcLine],
    start: usize,
    old_stamp: i64,
    prev_prefix: i64,
) -> Result<BuiltContext, String> {
    let header_text = trim_indent(&line_str(&lines[start]));
    let header = header_text.as_bytes();
    let stars = header_text.contains("****");
    let indent = line_indent(lines[start].raw.as_slice()).0;
    let (old_first, ptrn_lines) = context_counts(header).ok_or_else(|| malformed(lines, start))?;
    let old_nonexistent = zero_range_says(header, old_stamp);
    let hunk_beg = lines[start].num;
    let mut slots = vec![Some(marked_line(b'*', header, true))];
    let mut index = start + 1;
    let mut context = 0i64;
    let mut ptrn_prefix = -1i64;
    let mut ptrn_suffix;
    let mut repl_prefix = -1i64;
    let mut ptrn_copiable = 0i64;
    let mut repl_copiable = 0i64;
    let mut some_context = false;
    let mut spaces_eaten = false;
    let mut repl_could_be_missing = true;
    let mut ptrn_missing = false;

    while index < lines.len() && !is_context_separator(&stripped(&lines[index], indent)) {
        let body = stripped(&lines[index], indent);
        if body.starts_with(b"********") {
            return Err(format!("unexpected end of hunk at line {}", lines[index].num));
        }
        if body.starts_with(b"*") {
            return Err(format!(
                "unexpected '***' at line {}: {}\n",
                lines[index].num,
                line_str(&lines[index])
            ));
        }
        let side = ContextSide {
            repl: false,
            could_miss: &mut repl_could_be_missing,
            spaces_eaten: &mut spaces_eaten,
            prefix: &mut ptrn_prefix,
            copiable: &mut ptrn_copiable,
            context: &mut context,
            some_context: &mut some_context,
            stars,
        };
        match take_context_line(&lines[index], &body, side)? {
            Take::Line(line) => slots.push(Some(line)),
            Take::Missing => break,
        }
        index += 1;
    }
    if index >= lines.len() {
        // `p_max` is still the hunk buffer here, so a short file is
        // "unexpected end of file", not "no '---' found".
        return Err("unexpected end of file in patch".to_string());
    }

    let at = slots.len();
    if ptrn_prefix < 0 {
        ptrn_prefix = context;
    }
    ptrn_suffix = context;
    let prev_newline = slots
        .last()
        .and_then(|slot| slot.as_ref())
        .is_some_and(|line| line.ch == b'\n');
    let expected = ptrn_lines as usize + 1 + usize::from(prev_newline);
    let mut fillsrc = 0i64;
    let mut filldst = 0i64;
    let mut fillcnt = 0i64;
    if at != expected {
        if at == 1 {
            ptrn_missing = true;
            while slots.len() < ptrn_lines as usize + 1 {
                slots.push(None);
            }
            ptrn_prefix = -1;
            ptrn_suffix = -1;
            filldst = 1;
            fillcnt = ptrn_lines;
            fillsrc = ptrn_lines + 2;
        } else {
            let which = if at <= ptrn_lines as usize {
                "Premature"
            } else {
                "Overdue"
            };
            return Err(format!(
                "{which} '---' at line {}; check line numbers at line {hunk_beg}",
                lines[index].num
            ));
        }
    }

    let dash = stripped(&lines[index], indent);
    let (new_first, repl_lines) = context_counts(&dash).ok_or_else(|| malformed(lines, index))?;
    let repl_beginning = slots.len();
    slots.push(Some(marked_line(b'=', &dash, lines[index].nl)));
    if fillcnt != 0 {
        fillsrc = repl_beginning as i64 + 1;
    }
    if repl_lines != ptrn_copiable && (prev_prefix != 0 || context != 0 || repl_lines != 1) {
        repl_could_be_missing = false;
    }
    context = 0;
    index += 1;
    let repl_at = index;
    let mut repl_missing = false;
    let mut got = 0i64;
    while got < repl_lines {
        if index >= lines.len() {
            if repl_could_be_missing {
                repl_missing = true;
                break;
            }
            // `p_max - p_end < 4`: invent the missing replacement lines as
            // chopped context (`"  \n"`). A larger gap is a plain EOF.
            // The copiable-count check below then reports `context mangled`
            // when those blanks do not balance the pattern.
            let gap = repl_lines - got;
            if gap < 4 {
                for _ in 0..gap {
                    slots.push(Some(HunkLine {
                        ch: b' ',
                        text: b"\n".to_vec(),
                    }));
                    repl_copiable += 1;
                    context += 1;
                    some_context = true;
                }
                break;
            }
            return Err("unexpected end of file in patch".to_string());
        }
        let body = stripped(&lines[index], indent);
        if body.starts_with(b"********") || body.starts_with(b"*** ") {
            if repl_could_be_missing {
                repl_missing = true;
                break;
            }
            if !body.starts_with(b"********") {
                return Err(format!(
                    "unexpected '***' at line {}: {}\n",
                    lines[index].num,
                    line_str(&lines[index])
                ));
            }
            return Err(format!(
                "unexpected end of hunk at line {}",
                lines[index].num
            ));
        }
        let side = ContextSide {
            repl: true,
            could_miss: &mut repl_could_be_missing,
            spaces_eaten: &mut spaces_eaten,
            prefix: &mut repl_prefix,
            copiable: &mut repl_copiable,
            context: &mut context,
            some_context: &mut some_context,
            stars,
        };
        match take_context_line(&lines[index], &body, side)? {
            Take::Line(line) => {
                slots.push(Some(line));
                got += 1;
                index += 1;
            }
            Take::Missing => {
                repl_missing = true;
                break;
            }
        }
    }
    if repl_missing {
        index = repl_at;
        fillsrc = 1;
        filldst = repl_beginning as i64 + 1;
        fillcnt = repl_lines;
        while slots.len() <= repl_beginning + repl_lines as usize {
            slots.push(None);
        }
    }

    if !ptrn_missing && !repl_missing && ptrn_copiable != repl_copiable {
        return Err(format!("context mangled in hunk at line {hunk_beg}"));
    }
    let mut ptrn_lines = ptrn_lines;
    let mut old_first = old_first;
    // GNU's null-hunk rewrite is the else of an omitted replacement. An
    // omitted one-line replacement is still filled, then rejected when the
    // pattern has no context line to copy.
    if !repl_missing && !some_context && fillcnt == 1 {
        old_first = old_first.checked_add(1).ok_or_else(|| {
            format!("replacement text or line numbers mangled in hunk at line {hunk_beg}")
        })?;
        ptrn_lines = 0;
        fillcnt = 0;
    }
    let prefix = if repl_prefix < 0 || (ptrn_prefix >= 0 && ptrn_prefix < repl_prefix) {
        ptrn_prefix
    } else {
        repl_prefix
    };
    let suffix = if ptrn_suffix >= 0 && ptrn_suffix < context {
        ptrn_suffix
    } else {
        context
    };
    if prefix < 0 || suffix < 0 {
        return Err(format!(
            "replacement text or line numbers mangled in hunk at line {hunk_beg}"
        ));
    }
    if fillcnt != 0 {
        fill_omitted(
            &mut slots,
            fillsrc,
            filldst,
            fillcnt,
            repl_beginning,
            hunk_beg,
        )?;
    }
    let mut hunk_lines: Vec<HunkLine> = slots.into_iter().flatten().collect();
    hunk_lines.push(HunkLine {
        ch: b'^',
        text: Vec::new(),
    });
    let new_style = stars || fillcnt != 0 || (old_first > 1 && prefix + suffix < ptrn_copiable);
    Ok(BuiltContext {
        hunk: Hunk {
            old_first,
            new_first,
            ptrn_lines,
            repl_lines,
            prefix_context: prefix,
            suffix_context: suffix,
            lines: hunk_lines,
            c_function: Vec::new(),
        },
        next: index,
        new_style,
        old_nonexistent,
        new_deleted: repl_lines == 0 && new_first == 1,
    })
}

struct ContextSide<'a> {
    repl: bool,
    could_miss: &'a mut bool,
    spaces_eaten: &'a mut bool,
    prefix: &'a mut i64,
    copiable: &'a mut i64,
    context: &'a mut i64,
    some_context: &'a mut bool,
    stars: bool,
}

enum Take {
    Line(HunkLine),
    Missing,
}

fn take_context_line(line: &SrcLine, body: &[u8], side: ContextSide<'_>) -> Result<Take, String> {
    let marker = body.first().copied();
    if matches!(marker, Some(b'+') | Some(b'!')) {
        *side.could_miss = false;
    }
    if matches!(marker, Some(b'+') | Some(b'!') | Some(b'-')) {
        if *side.prefix < 0 {
            *side.prefix = *side.context;
        }
        *side.context = 0;
        let (text, odd) = marker_payload(body, line.nl);
        if side.repl && odd && *side.could_miss {
            return Ok(Take::Missing);
        }
        return Ok(Take::Line(HunkLine {
            ch: marker.unwrap_or(b' '),
            text,
        }));
    }
    if marker.is_none() || marker == Some(b'\t') || marker == Some(b' ') {
        let eaten = marker.is_none() || marker == Some(b'\t');
        if side.repl && *side.could_miss && eaten && (!*side.spaces_eaten || side.stars) {
            return Ok(Take::Missing);
        }
        let (text, odd) = if eaten {
            eaten_payload(body, line.nl)
        } else {
            marker_payload(body, line.nl)
        };
        if side.repl && odd && *side.could_miss {
            return Ok(Take::Missing);
        }
        if eaten && side.repl {
            *side.spaces_eaten = true;
        }
        *side.some_context = true;
        *side.context += 1;
        *side.copiable += 1;
        return Ok(Take::Line(HunkLine { ch: b' ', text }));
    }
    if side.repl && *side.could_miss {
        return Ok(Take::Missing);
    }
    Err(malformed_at(line))
}

fn marker_payload(body: &[u8], nl: bool) -> (Vec<u8>, bool) {
    let mut start = 1usize;
    let odd = body.get(start).is_some_and(|byte| !is_blank(*byte));
    if body.get(start).is_some_and(|byte| is_blank(*byte)) {
        start += 1;
    }
    let mut text = body.get(start..).unwrap_or_default().to_vec();
    if nl {
        text.push(b'\n');
    }
    (text, odd)
}

fn eaten_payload(body: &[u8], nl: bool) -> (Vec<u8>, bool) {
    let start = usize::from(body.first() == Some(&b'\t'));
    let mut text = body.get(start..).unwrap_or_default().to_vec();
    if nl {
        text.push(b'\n');
    }
    (text, false)
}

fn fill_omitted(
    slots: &mut [Option<HunkLine>],
    mut fillsrc: i64,
    mut filldst: i64,
    mut fillcnt: i64,
    repl_beginning: usize,
    hunk_beg: i64,
) -> Result<(), String> {
    let repl = repl_beginning as i64;
    while fillcnt > 0 {
        while fillsrc < slots.len() as i64
            && fillsrc != repl
            && slots
                .get(fillsrc as usize)
                .and_then(|slot| slot.as_ref())
                .is_some_and(|line| line.ch != b' ')
        {
            fillsrc += 1;
        }
        if fillsrc >= slots.len() as i64 || fillsrc == repl {
            return Err(format!(
                "replacement text or line numbers mangled in hunk at line {hunk_beg}"
            ));
        }
        let source = slots[fillsrc as usize].clone();
        if let Some(slot) = slots.get_mut(filldst as usize) {
            *slot = source;
        }
        fillsrc += 1;
        filldst += 1;
        fillcnt -= 1;
    }
    while fillsrc < slots.len() as i64 && fillsrc != repl {
        if slots
            .get(fillsrc as usize)
            .and_then(|slot| slot.as_ref())
            .is_some_and(|line| line.ch == b' ')
        {
            return Err(format!(
                "replacement text or line numbers mangled in hunk at line {hunk_beg}"
            ));
        }
        fillsrc += 1;
    }
    Ok(())
}

fn is_context_separator(body: &[u8]) -> bool {
    body.len() >= 2 && body[0] == b'-' && body[1] == b'-'
}

fn stripped(line: &SrcLine, indent: i64) -> Vec<u8> {
    strip_indent_cols(&line.raw, indent).to_vec()
}

fn strip_indent_cols(raw: &[u8], indent: i64) -> &[u8] {
    let mut col = 0i64;
    let mut index = 0usize;
    while index < raw.len() && col < indent {
        match raw[index] {
            b' ' | b'X' => {
                col += 1;
                index += 1;
            }
            b'\t' => {
                col = (col + 8) & !7;
                index += 1;
            }
            _ => break,
        }
    }
    &raw[index..]
}

fn context_counts(bytes: &[u8]) -> Option<(i64, i64)> {
    let mut s = 0usize;
    while s < bytes.len() && !bytes[s].is_ascii_digit() {
        s += 1;
        if s > 16 {
            return None;
        }
    }
    let (mut first, next) = scan_linenum_blank(bytes, s)?;
    s = next;
    if s < bytes.len() && bytes[s] == b',' {
        let (last, _) = scan_linenum_blank(bytes, s + 1)?;
        if first == 0 && last == 0 {
            first = 1;
        }
        let count = span_len(last, first)?;
        if count < 0 {
            return None;
        }
        Some((first, count))
    } else if first == 0 {
        Some((1, 0))
    } else {
        Some((first, 1))
    }
}

fn scan_linenum_blank(bytes: &[u8], mut index: usize) -> Option<(i64, usize)> {
    while index < bytes.len() && is_blank(bytes[index]) {
        index += 1;
    }
    let (value, mut next) = scan_linenum(bytes, index)?;
    while next < bytes.len() && is_blank(bytes[next]) {
        next += 1;
    }
    Some((value, next))
}

fn zero_range_says(header: &[u8], stamp: i64) -> u8 {
    let mut s = 4.min(header.len());
    while s < header.len() && is_blank(header[s]) {
        s += 1;
    }
    if header.get(s) == Some(&b'0') && header.get(s + 1).is_none_or(|byte| !byte.is_ascii_digit()) {
        1 + u8::from(stamp == 0)
    } else {
        0
    }
}

fn marked_line(ch: u8, body: &[u8], nl: bool) -> HunkLine {
    let mut text = body.to_vec();
    if nl {
        text.push(b'\n');
    }
    HunkLine { ch, text }
}

fn malformed_at(line: &SrcLine) -> String {
    let mut text = String::from_utf8_lossy(&line.raw).into_owned();
    text.push('\n');
    format!("malformed patch at line {}: {text}", line.num)
}

fn is_blank(byte: u8) -> bool {
    byte == b' ' || byte == b'\t'
}

fn looks_like_context_range(bytes: &[u8]) -> bool {
    if !bytes.starts_with(b"*** ") {
        return false;
    }
    let mut index = 4usize;
    while index < bytes.len() && is_blank(bytes[index]) {
        index += 1;
    }
    index < bytes.len() && bytes[index].is_ascii_digit()
}

fn is_minus_header(bytes: &[u8]) -> bool {
    bytes.starts_with(b"--- ") && bytes.get(4).is_none_or(|b| !b.is_ascii_digit())
}

fn is_plus_header(bytes: &[u8]) -> bool {
    bytes.starts_with(b"+++ ")
}

fn is_star_header(bytes: &[u8]) -> bool {
    bytes.starts_with(b"*** ") && bytes.get(4).is_some_and(|b| !b.is_ascii_digit())
}

fn is_normal_command(bytes: &[u8]) -> bool {
    let bytes = without_trailing_cr(bytes);
    let mut s = 0usize;
    if s >= bytes.len() || !bytes[s].is_ascii_digit() {
        return false;
    }
    while s < bytes.len() && (bytes[s].is_ascii_digit() || bytes[s] == b',') {
        s += 1;
    }
    if s >= bytes.len() || !matches!(bytes[s], b'a' | b'c' | b'd') {
        return false;
    }
    s += 1;
    if s >= bytes.len() || !bytes[s].is_ascii_digit() {
        return false;
    }
    while s < bytes.len() && (bytes[s].is_ascii_digit() || bytes[s] == b',') {
        s += 1;
    }
    s == bytes.len()
}

fn without_trailing_cr(bytes: &[u8]) -> &[u8] {
    if bytes.last() == Some(&b'\r') {
        &bytes[..bytes.len() - 1]
    } else {
        bytes
    }
}

fn is_ed_command(bytes: &[u8]) -> bool {
    ed_command_letter(bytes).is_some()
}

/// GNU get_ed_command_letter: optional address or range, then a, c, d, i,
/// or s/.//, then optional blanks. a and i take no range.
fn ed_command_letter(bytes: &[u8]) -> Option<u8> {
    let bytes = without_trailing_cr(bytes);
    let mut s = 0usize;
    let mut pair = false;
    if s < bytes.len() && bytes[s].is_ascii_digit() {
        while s < bytes.len() && bytes[s].is_ascii_digit() {
            s += 1;
        }
        if s < bytes.len() && bytes[s] == b',' {
            pair = true;
            s += 1;
            if s >= bytes.len() || !bytes[s].is_ascii_digit() {
                return None;
            }
            while s < bytes.len() && bytes[s].is_ascii_digit() {
                s += 1;
            }
        }
    }
    if s >= bytes.len() {
        return None;
    }
    let letter = bytes[s];
    s += 1;
    match letter {
        b'a' | b'i' if pair => return None,
        b'a' | b'c' | b'd' | b'i' => {}
        b's' => {
            if !bytes[s..].starts_with(b"/.//") {
                return None;
            }
            s += 4;
        }
        _ => return None,
    }
    while s < bytes.len() && matches!(bytes[s], b' ' | b'\t') {
        s += 1;
    }
    if s == bytes.len() { Some(letter) } else { None }
}

fn looks_normal_body(lines: &[SrcLine], command: usize) -> bool {
    lines
        .get(command + 1)
        .is_some_and(|line| line.raw.starts_with(b"< ") || line.raw.starts_with(b"> "))
}

fn looks_ed_body(lines: &[SrcLine], command: usize) -> bool {
    lines
        .iter()
        .skip(command + 1)
        .take(40)
        .any(|line| line.raw == b"." || line.raw == b".\r")
}

/// The names of a `diff --git` line. With unquoted spaces it is not clear
/// where a name ends, so there is no name unless exactly two words follow.
fn git_pair(bytes: &[u8]) -> Option<(String, String)> {
    let rest = bytes.strip_prefix(b"diff --git ")?;
    let (old, next) = take_name_token(rest)?;
    let rest = trim_ascii_start(next);
    let (new, next) = take_name_token(rest)?;
    trim_ascii_start(next).is_empty().then_some((old, new))
}

fn take_name_token(bytes: &[u8]) -> Option<(String, &[u8])> {
    let bytes = trim_ascii_start(bytes);
    if bytes.first() == Some(&b'"') {
        let (name, next) = parse_c_string(bytes)?;
        return Some((name, next));
    }
    let mut end = 0usize;
    while end < bytes.len() && !bytes[end].is_ascii_whitespace() {
        end += 1;
    }
    if end == 0 {
        return None;
    }
    Some((
        String::from_utf8_lossy(&bytes[..end]).into_owned(),
        &bytes[end..],
    ))
}

fn trim_ascii_start(bytes: &[u8]) -> &[u8] {
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    &bytes[i..]
}

fn parse_index(bytes: &[u8]) -> Option<(String, String, Option<u32>)> {
    let rest = bytes.strip_prefix(b"index ")?;
    let (old, rest) = take_hex(rest)?;
    let rest = rest.strip_prefix(b"..")?;
    let (new, rest) = take_hex(rest)?;
    let rest = trim_ascii_start(rest);
    let mode = if rest.is_empty() {
        None
    } else {
        Some(fetch_mode(rest))
    };
    Some((old, new, mode))
}

fn take_hex(bytes: &[u8]) -> Option<(String, &[u8])> {
    let mut end = 0usize;
    while end < bytes.len() && bytes[end].is_ascii_hexdigit() {
        end += 1;
    }
    if end == 0 {
        return None;
    }
    Some((
        String::from_utf8_lossy(&bytes[..end]).into_owned(),
        &bytes[end..],
    ))
}

fn sha_nonexistent(sha: &str) -> u8 {
    if !sha.is_empty() && sha.bytes().all(|b| b == b'0') {
        return 2;
    }
    const EMPTY: &str = "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391";
    if EMPTY.starts_with(sha) { 1 } else { 0 }
}

fn fetch_mode(bytes: &[u8]) -> u32 {
    let mut mode = 0u32;
    let mut n = 0usize;
    for &byte in bytes {
        if n == 6 || !byte.is_ascii_digit() {
            break;
        }
        if byte > b'7' {
            return 0;
        }
        mode = (mode << 3) + u32::from(byte - b'0');
        n += 1;
    }
    if n == 6 { mode } else { 0 }
}

/// Fetch the file name of an `Index:` line the way GNU `fetchname` does when
/// it is not asked for a time: the name is the rest of the line, blanks included.
/// A name with a tab is not used.
fn fetch_name(bytes: &[u8]) -> (Option<String>, String) {
    let bytes = trim_ascii_start(bytes);
    if bytes.first() == Some(&b'"') {
        let (name, timestr, _stamp) = fetch_name_stamp(bytes);
        return (name, timestr);
    }
    let name = String::from_utf8_lossy(trim_newline(bytes)).into_owned();
    let usable = !name.is_empty() && name != "/dev/null" && !name.contains('\t');
    let name = usable.then_some(name);
    (name, String::new())
}

fn fetch_name_stamp(bytes: &[u8]) -> (Option<String>, String, i64) {
    let bytes = trim_ascii_start(bytes);
    if bytes.first() == Some(&b'"') {
        if let Some((name, rest)) = parse_c_string(bytes) {
            if name == "/dev/null" {
                return (None, String::new(), 0);
            }
            let timestr = String::from_utf8_lossy(trim_newline(rest)).into_owned();
            return (Some(name), timestr, -1);
        }
        return (None, String::new(), -1);
    }
    let mut end = 0usize;
    while end < bytes.len() && !bytes[end].is_ascii_whitespace() {
        end += 1;
    }
    // A tab starts the timestamp. Internal spaces are kept when a tab follows.
    if end < bytes.len()
        && bytes[end] != b'\t'
        && let Some(tab) = bytes.iter().position(|&b| b == b'\t')
    {
        end = tab;
    }
    let name = String::from_utf8_lossy(&bytes[..end]).into_owned();
    let timestr = String::from_utf8_lossy(trim_newline(&bytes[end..])).into_owned();
    if name == "/dev/null" {
        return (None, String::new(), 0);
    }
    if name.is_empty() {
        return (None, timestr, -1);
    }
    // A timestamp within -25h..+26h of the epoch is forced to 0, matching
    // fetchname. Only that zero-ness matters until file times are applied.
    let stamp = if epoch_window(&timestr) { 0 } else { -1 };
    (Some(name), timestr, stamp)
}

fn epoch_window(timestr: &str) -> bool {
    let bytes = timestr.trim_start_matches([' ', '\t']).as_bytes();
    if bytes.len() < 19 {
        return false;
    }
    let digit = |i: usize| bytes[i].is_ascii_digit();
    if !(digit(0)
        && digit(1)
        && digit(2)
        && digit(3)
        && bytes[4] == b'-'
        && digit(5)
        && digit(6)
        && bytes[7] == b'-'
        && digit(8)
        && digit(9))
    {
        return false;
    }
    if !matches!(bytes[10], b' ' | b'T') {
        return false;
    }
    if !(digit(11)
        && digit(12)
        && bytes[13] == b':'
        && digit(14)
        && digit(15)
        && bytes[16] == b':'
        && digit(17)
        && digit(18))
    {
        return false;
    }
    let num = |a: usize, b: usize| {
        std::str::from_utf8(&bytes[a..b])
            .ok()
            .and_then(|text| text.parse::<i64>().ok())
            .unwrap_or(i64::MAX)
    };
    let secs = civil_utc_secs(
        num(0, 4),
        num(5, 7),
        num(8, 10),
        num(11, 13),
        num(14, 16),
        num(17, 19),
    );
    (-25 * 3600..26 * 3600).contains(&secs)
}

/// Seconds since 1970-01-01 for a civil UTC date. Invalid months yield a
/// value far outside the epoch window.
fn civil_utc_secs(year: i64, month: i64, day: i64, hour: i64, min: i64, sec: i64) -> i64 {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return i64::MAX / 4;
    }
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    days * 86400 + hour * 3600 + min * 60 + sec
}

fn trim_newline(bytes: &[u8]) -> &[u8] {
    let mut end = bytes.len();
    if end > 0 && bytes[end - 1] == b'\n' {
        end -= 1;
    }
    if end > 0 && bytes[end - 1] == b'\r' {
        end -= 1;
    }
    &bytes[..end]
}

fn parse_c_string(bytes: &[u8]) -> Option<(String, &[u8])> {
    if bytes.first() != Some(&b'"') {
        return None;
    }
    let mut out = Vec::new();
    let mut i = 1usize;
    while i < bytes.len() {
        let c = bytes[i];
        i += 1;
        if c == b'"' {
            return Some((String::from_utf8_lossy(&out).into_owned(), &bytes[i..]));
        }
        if c != b'\\' {
            out.push(c);
            continue;
        }
        if i >= bytes.len() {
            return None;
        }
        let esc = bytes[i];
        i += 1;
        let value = match esc {
            b'a' => b'\x07',
            b'b' => b'\x08',
            b'f' => b'\x0c',
            b'n' => b'\n',
            b'r' => b'\r',
            b't' => b'\t',
            b'v' => b'\x0b',
            b'\\' | b'"' => esc,
            b'0'..=b'3' => {
                if i + 1 >= bytes.len() {
                    return None;
                }
                let b1 = bytes[i];
                let b2 = bytes[i + 1];
                if !(b'0'..=b'7').contains(&b1) || !(b'0'..=b'7').contains(&b2) {
                    return None;
                }
                let acc = ((esc - b'0') << 6) | ((b1 - b'0') << 3) | (b2 - b'0');
                if acc == 0 {
                    return None;
                }
                i += 2;
                acc
            }
            _ => return None,
        };
        out.push(value);
    }
    None
}

impl FilePatch {
    /// GNU `fetchname` reads no time when `-p` leaves nothing of the name, so
    /// an epoch time there does not mean that the file is absent.
    pub fn forget_times_of_dropped_names(&mut self, strip: i64) {
        for (name, time, stamp, nonexistent) in [
            (
                &self.old_name,
                &mut self.old_timestr,
                &mut self.old_stamp,
                &mut self.old_nonexistent,
            ),
            (
                &self.new_name,
                &mut self.new_timestr,
                &mut self.new_stamp,
                &mut self.new_nonexistent,
            ),
        ] {
            if name.as_deref().is_some_and(|name| strip_name(name, strip).is_none()) {
                time.clear();
                *stamp = -1;
                if !self.git {
                    *nonexistent = (*nonexistent).min(1);
                }
            }
        }
    }
}

/// Strip leading path components the way GNU `strip_leading_slashes` does.
pub fn strip_name(name: &str, strip: i64) -> Option<String> {
    let bytes = name.as_bytes();
    let mut n = 0usize;
    let mut s = strip;
    let mut p = 0usize;
    while p < bytes.len() {
        if bytes[p] == b'/' {
            while p + 1 < bytes.len() && bytes[p + 1] == b'/' {
                p += 1;
            }
            if strip < 0 || {
                s -= 1;
                s >= 0
            } {
                n = p + 1;
            }
        }
        p += 1;
    }
    if (strip < 0 || s <= 0) && n < bytes.len() {
        Some(String::from_utf8_lossy(&bytes[n..]).into_owned())
    } else {
        None
    }
}

pub fn name_is_safe(name: &str) -> bool {
    if name.starts_with('/') {
        return false;
    }
    for component in name.split('/') {
        if component == ".." {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_index_line_name_may_hold_blanks() {
        let patch = b"Index: my file\n=====\n@@ -1 +1 @@\n-a\n+b\n";
        let name = parse_patch(patch).unwrap().files[0].index_name.clone();
        assert_eq!(name.as_deref(), Some("my file"));
        assert_eq!(fetch_name(b"\n").0, None);
        assert_eq!(fetch_name(b" /dev/null\n").0, None);
        assert_eq!(fetch_name(b" f\tx\n").0, None);
    }

    #[test]
    fn strip_matches_gnu_components() {
        assert_eq!(strip_name("a/b/c", 1).as_deref(), Some("b/c"));
        assert_eq!(strip_name("a/b/c", -1).as_deref(), Some("c"));
        assert_eq!(strip_name("file", -1).as_deref(), Some("file"));
        assert_eq!(strip_name("file", 1), None);
        assert_eq!(strip_name("a/file", 0).as_deref(), Some("a/file"));
    }

    #[test]
    fn indented_diffs() {
        const DIFF: &str = "--- f\n+++ f\n@@ -1,2 +1,2 @@ x\n-a\n+b\n  c\n";
        let plain = parse_patch(DIFF.as_bytes()).unwrap().files.remove(0);
        assert_eq!(plain.indent, 0);
        for (prefix, end, indent) in [("  ", "\n", 2), ("\t", "\n", 8), ("X", "\n", 1), (" ", "\r\n", 1)] {
            let text: String = DIFF.lines().map(|line| format!("{prefix}{line}{end}")).collect();
            let file = parse_patch(text.as_bytes()).unwrap().files.remove(0);
            assert_eq!(file.indent, indent, "{text}");
            assert_eq!(file.strip_trailing_cr, end == "\r\n", "{text}");
            assert_eq!(file.hunks, plain.hunks, "{text}");
        }
        let normal = parse_patch(b"  1c1\n  < a\n  ---\n  > b\n").unwrap().files.remove(0);
        assert_eq!((normal.kind, normal.hunks.len()), (DiffKind::Normal, 1));
        assert_eq!(normal.hunks[0].text(1), b"a\n");
        // The indent of the next diff says nothing about a diff without hunks.
        let git = b"diff --git a/f b/f\nold mode 100644\nnew mode 100755\n  diff --git a/g b/g\n  --- a/g\n  +++ b/g\n  @@ -1 +1 @@\n  -a\n  +b\n";
        let indents: Vec<_> = parse_patch(git).unwrap().files.iter().map(|file| file.indent).collect();
        assert_eq!(indents, [0, 2]);
    }

    #[test]
    fn parses_unified_creation_and_edit() {
        let parsed = parse_patch(b"--- a/foo\n+++ b/foo\n@@ -1 +1 @@\n-old\n+new\n").unwrap();
        assert_eq!(parsed.files.len(), 1);
        let file = &parsed.files[0];
        assert_eq!(file.old_name.as_deref(), Some("a/foo"));
        assert_eq!(file.new_name.as_deref(), Some("b/foo"));
        assert_eq!(file.hunks.len(), 1);
        assert_eq!(file.hunks[0].ptrn_lines, 1);
        assert_eq!(file.hunks[0].repl_lines, 1);
        assert_eq!(file.hunks[0].text(1), b"old\n");
    }

    #[test]
    fn c_string_filename_unquotes_tab() {
        let (name, _) = fetch_name(br#""\t \040""#);
        assert_eq!(name.as_deref(), Some("\t  "));
    }

    #[test]
    fn dev_null_is_not_a_name() {
        let (name, _, stamp) = fetch_name_stamp(b"/dev/null\n");
        assert!(name.is_none());
        assert_eq!(stamp, 0);
    }

    #[test]
    fn git_names_with_spaces_are_not_guessed() {
        let parsed = parse_patch(
            b"diff --git a/my file b/my file\nold mode 100644\nnew mode 100755\n\
              diff --git \"a/my file\" b/f\nold mode 100644\nnew mode 100755\n",
        )
        .unwrap();
        let names = |i: usize| (parsed.files[i].old_name.as_deref(), parsed.files[i].new_name.as_deref());
        assert_eq!(names(0), (None, None));
        assert_eq!(names(1), (Some("a/my file"), Some("b/f")));
    }

    #[test]
    fn git_diff_after_header_like_text() {
        const DIFF: &str = "diff --git a/f b/f\nindex 1..2 100644\n--- a/f\n+++ b/f\n@@ -1 +1 @@\n-a\n+b\n";
        for text in ["+++ x\n", "Text\n--- one line\nmore\n", "Index: x\n", "diff --git a/g b/g\n"] {
            let parsed = parse_patch_ex(format!("{text}{DIFF}").as_bytes(), true, ForcedDiff::Unspecified, false).unwrap();
            assert_eq!(parsed.files.len(), 1, "{text}");
            assert_eq!(parsed.files[0].old_name.as_deref(), Some("a/f"), "{text}");
            assert_eq!(parsed.files[0].hunks.len(), 1, "{text}");
        }
        // Names alone change nothing.
        let parsed = parse_patch(b"diff --git a/f b/f\n--- a/f\n+++ b/f\n").unwrap();
        assert!(parsed.only_garbage);
    }

    #[test]
    fn forced_format_is_for_the_first_diff() {
        let context = "*** f\n--- f\n***************\n*** 1 ****\n! a\n--- 1 ----\n! b\n";
        let unified = "--- g\n+++ g\n@@ -1 +1 @@\n-a\n+b\n";
        let parsed =
            parse_patch_ex(format!("{context}{unified}").as_bytes(), true, ForcedDiff::Context, false).unwrap();
        let kinds: Vec<_> = parsed.files.iter().map(|file| file.kind).collect();
        assert_eq!(kinds, [DiffKind::NewContext, DiffKind::Unified]);
    }

    #[test]
    fn parses_context_normal_and_ed() {
        let context =
            parse_patch(b"*** foo\n--- foo\n***************\n*** 1 ***\n! old\n--- 1 ---\n! new\n")
                .unwrap();
        assert_eq!(context.files[0].kind, DiffKind::Context);
        assert_eq!(context.files[0].hunks[0].text(1), b"old\n");
        assert_eq!(context.files[0].hunks[0].ch(1), b'!');

        let normal = parse_patch(b"1c1\n< old\n---\n> new\n").unwrap();
        assert_eq!(normal.files[0].kind, DiffKind::Normal);
        assert_eq!(normal.files[0].hunks[0].text(1), b"old\n");
        assert_eq!(normal.files[0].hunks[0].ch(1), b'-');

        let ed = parse_patch(b"1c\nnew\n.\n").unwrap();
        assert_eq!(ed.files[0].kind, DiffKind::Ed);
        assert_eq!(ed.files[0].ed_script, b"1c\nnew\n.\n");
    }

    #[test]
    fn empty_input_is_not_garbage() {
        let parsed = parse_patch(b"").unwrap();
        assert!(parsed.files.is_empty());
        assert!(!parsed.only_garbage);
    }

    #[test]
    fn empty_line_before_no_newline_marker() {
        let unified =
            parse_patch(b"--- f\n+++ f\n@@ -1 +1 @@\n-\n\\ No newline at end of file\n+b\n")
                .unwrap();
        let err = unified.files[0].parse_error.as_deref().unwrap();
        assert!(
            err.contains("malformed patch at line 5: \\ No newline at end of file"),
            "{err}"
        );

        let normal = parse_patch(b"1c1\n< x\n---\n> \n\\ No newline at end of file\n").unwrap();
        let added = normal.files[0].hunks[0]
            .lines
            .iter()
            .find(|line| line.ch == b'+')
            .unwrap();
        assert_eq!(added.text, b"\n");

        let empty_add =
            parse_patch(b"--- f\n+++ f\n@@ -1 +1 @@\n-x\n+\n\\ No newline at end of file\n")
                .unwrap();
        assert!(empty_add.files[0].parse_error.is_none());
        let plus = empty_add.files[0].hunks[0]
            .lines
            .iter()
            .find(|line| line.ch == b'+')
            .unwrap();
        assert_eq!(plus.text, b"\n");

        let empty_remove =
            parse_patch(b"1c1\n< \n\\ No newline at end of file\n---\n> y\n").unwrap();
        let err = empty_remove.files[0].parse_error.as_deref().unwrap();
        assert!(err.contains("'---' expected at line 3"), "{err}");
    }

    #[test]
    fn prose_is_only_garbage() {
        let parsed = parse_patch(b"hello\n").unwrap();
        assert!(parsed.only_garbage);
    }

    #[test]
    fn normal_command_then_dot_is_garbage() {
        let parsed = parse_patch(b"3d2\n.\n").unwrap();
        assert!(parsed.files.is_empty());
        assert!(parsed.only_garbage);
        let forced = parse_patch_ex(b"3d2\n.\n", false, crate::cli::ForcedDiff::Ed, false).unwrap();
        assert!(forced.files.is_empty());
        assert!(forced.only_garbage);
    }

    #[test]
    fn max_normal_line_numbers_are_malformed() {
        // i64::MAX in a normal header used to overflow in debug and wrap in
        // release. Each of these is a clean malformed patch instead.
        let samples: &[&[u8]] = &[
            b"9223372036854775807a1\n> x\n",
            b"0,9223372036854775807c1\n< x\n",
            b"1d9223372036854775807\n< x\n",
            b"1c0,9223372036854775807\n< x\n---\n> y\n",
        ];
        for input in samples {
            let parsed = parse_patch(input).unwrap();
            let err = parsed.files[0].parse_error.as_deref().unwrap_or("");
            assert!(
                err.contains("malformed patch"),
                "{} -> {err}",
                String::from_utf8_lossy(input)
            );
        }
    }

    fn assert_garbage(input: &[u8], forced: ForcedDiff) {
        let parsed = parse_patch_ex(input, false, forced, false).unwrap();
        assert!(parsed.files.is_empty(), "{forced:?} parsed a file");
        assert!(parsed.only_garbage, "{forced:?}");
    }

    /// `-u`/`-c`/`-n`/`-e` keep their own plain format and reject the others.
    /// GNU 2.8.1 still treats an ed script as an ed script under `-u`, `-c`, and `-n`.
    #[test]
    fn forced_diff_accepts_only_its_plain_format() {
        let unified = b"--- a.txt\n+++ a.txt\n@@ -1,3 +1,3 @@\n one\n-two\n+TWO\n three\n";
        let context = b"*** foo\n--- foo\n***************\n*** 1 ***\n! old\n--- 1 ---\n! new\n";
        let normal = b"2c2\n< two\n---\n> TWO\n";
        let ed = b"2c\nTWO\n.\nw\nq\n";

        let unified_parsed = parse_patch_ex(unified, false, ForcedDiff::Unified, false).unwrap();
        assert_eq!(unified_parsed.files[0].kind, DiffKind::Unified);
        assert!(!unified_parsed.files[0].hunks.is_empty());
        assert_garbage(context, ForcedDiff::Unified);
        assert_garbage(normal, ForcedDiff::Unified);
        let ed_as_unified = parse_patch_ex(ed, false, ForcedDiff::Unified, false).unwrap();
        assert_eq!(ed_as_unified.files[0].kind, DiffKind::Ed);

        let context_parsed = parse_patch_ex(context, false, ForcedDiff::Context, false).unwrap();
        assert!(matches!(
            context_parsed.files[0].kind,
            DiffKind::Context | DiffKind::NewContext
        ));
        assert_garbage(unified, ForcedDiff::Context);
        assert_garbage(normal, ForcedDiff::Context);
        let ed_as_context = parse_patch_ex(ed, false, ForcedDiff::Context, false).unwrap();
        assert_eq!(ed_as_context.files[0].kind, DiffKind::Ed);

        let normal_parsed = parse_patch_ex(normal, false, ForcedDiff::Normal, false).unwrap();
        assert_eq!(normal_parsed.files[0].kind, DiffKind::Normal);
        assert!(!normal_parsed.files[0].hunks.is_empty());
        assert_garbage(unified, ForcedDiff::Normal);
        assert_garbage(context, ForcedDiff::Normal);
        let ed_as_normal = parse_patch_ex(ed, false, ForcedDiff::Normal, false).unwrap();
        assert_eq!(ed_as_normal.files[0].kind, DiffKind::Ed);

        let ed_parsed = parse_patch_ex(ed, false, ForcedDiff::Ed, false).unwrap();
        assert_eq!(ed_parsed.files[0].kind, DiffKind::Ed);
        assert!(!ed_parsed.files[0].ed_script.is_empty());
        assert_garbage(unified, ForcedDiff::Ed);
        assert_garbage(context, ForcedDiff::Ed);
        assert_garbage(normal, ForcedDiff::Ed);

        // No force flag still accepts every plain format.
        assert_eq!(parse_patch(unified).unwrap().files[0].kind, DiffKind::Unified);
        assert_eq!(parse_patch(context).unwrap().files[0].kind, DiffKind::Context);
        assert_eq!(parse_patch(normal).unwrap().files[0].kind, DiffKind::Normal);
        assert_eq!(parse_patch(ed).unwrap().files[0].kind, DiffKind::Ed);
    }

    #[test]
    fn prereq_keeps_one_word_and_matches_like_gnu() {
        let multi = parse_patch(b"Prereq: zzz extra\n--- a.txt\n+++ a.txt\n@@ -1 +1 @@\n-a\n+b\n")
            .unwrap();
        assert_eq!(multi.files[0].prereq.as_deref(), Some("zzz"));
        assert_eq!(multi.files[0].prereq_multi, 1);

        let one = parse_patch(b"Prereq: one\n--- a.txt\n+++ a.txt\n@@ -1 +1 @@\n-a\n+b\n").unwrap();
        assert_eq!(one.files[0].prereq.as_deref(), Some("one"));
        assert_eq!(one.files[0].prereq_multi, 0);

        let cleared =
            parse_patch(b"Prereq: one\nPrereq:\n--- a.txt\n+++ a.txt\n@@ -1 +1 @@\n-a\n+b\n")
                .unwrap();
        assert!(cleared.files[0].prereq.is_none());

        let body = b"one\ntwo\nthree\n";
        assert!(revision_present(body, b"one"));
        assert!(revision_present(body, b"two"));
        assert!(!revision_present(body, b"zzz"));
        assert!(!revision_present(body, b"on"));
        assert!(!revision_present(b"azzzb", b"zzz"));
        // A word that fills the buffer is not a match. One that ends on the
        // second-to-last byte is, even when the last byte is not space.
        assert!(!revision_present(b"zzz", b"zzz"));
        assert!(revision_present(b" zzzY", b"zzz"));
    }

    fn parse_error_of(input: &[u8]) -> String {
        let parsed = parse_patch(input).expect("parse");
        assert!(!parsed.files.is_empty(), "expected a recognized diff");
        parsed.files[0]
            .parse_error
            .clone()
            .expect("expected a parse error")
    }

    /// GNU 2.8.1: a unified hunk that ends on `-two` is `malformed` with the
    /// chopped-blank buffer `" \n"`, numbered at the last real line.
    #[test]
    fn truncated_unified_body_is_malformed_blank() {
        let input = b"--- a.txt\n+++ a.txt\n@@ -1,3 +1,3 @@\n one\n-two\n";
        assert_eq!(parse_error_of(input), "malformed patch at line 5:  \n");
    }

    /// GNU 2.8.1: `@@ -1,3 +1,3 @@` with no body is the same malformed blank.
    #[test]
    fn truncated_unified_header_is_malformed_blank() {
        let input = b"--- a.txt\n+++ a.txt\n@@ -1,3 +1,3 @@\n";
        assert_eq!(parse_error_of(input), "malformed patch at line 3:  \n");
    }

    #[test]
    fn damaged_unified_hunks_are_malformed() {
        let error = |body: &str| {
            let patch = format!("--- f\n+++ f\n{body}");
            parse_patch(patch.as_bytes()).unwrap().files[0].parse_error.clone()
        };
        // The marker belongs behind the last line of a side.
        let marker = "\\ No newline at end of file\n";
        assert_eq!(
            error(&format!("@@ -1,2 +1 @@\n-a\n{marker}-b\n+x\n")).as_deref(),
            Some("malformed patch at line 5: \\ No newline at end of file\n")
        );
        assert_eq!(error(&format!("@@ -1 +1,2 @@\n-a\n{marker}+x\n+y\n{marker}")), None);
        // A hunk has at least one line.
        assert_eq!(
            error("@@ -3,0 +3,0 @@\n@@ -4 +4 @@\n-d\n+x\n").as_deref(),
            Some("malformed patch at line 3: --- 4,3 ----\n")
        );
    }

    #[test]
    fn stars_must_start_a_context_hunk() {
        let error = |rest: &str| {
            let hunk = "***************\n*** 1 ****\n! a\n--- 1 ----\n! x\n";
            let patch = format!("*** f\n--- f\n{hunk}{rest}");
            let parsed = parse_patch(patch.as_bytes()).unwrap();
            assert_eq!(parsed.files[0].hunks.len(), 1);
            parsed.files[0].parse_error.clone()
        };
        let second = "*** 3 ****\n! c\n--- 3 ----\n! y\n";
        let stars = "***************\n";
        assert_eq!(error("text\n"), None);
        assert_eq!(
            error(&format!("{stars}text\n{second}")).as_deref(),
            Some("malformed patch at line 9: text\n")
        );
        assert_eq!(
            error(&format!("{stars}{stars}{second}")).as_deref(),
            Some("unexpected end of hunk at line 9")
        );
        assert_eq!(error(stars).as_deref(), Some("unexpected end of file in patch"));
    }

    #[test]
    fn normal_command_needs_a_line_behind_it() {
        let parsed = parse_patch(b"10a11\n1c1\n< a\n---\n> y\n").unwrap();
        assert_eq!(parsed.files[0].hunks.len(), 1);
        assert_eq!(parsed.files[0].hunks[0].old_first, 1);
        assert_eq!(
            parse_patch(b"1c1\n< a\n").unwrap().files[0].parse_error.as_deref(),
            Some("unexpected end of file in patch at line 2")
        );
    }

    /// GNU 2.8.1: a normal change that never reaches `> ` names that line.
    #[test]
    fn truncated_normal_hunk_names_the_line() {
        let input = b"2c2\n< two\n---\n";
        assert_eq!(
            parse_error_of(input),
            "unexpected end of file in patch at line 3"
        );
    }

    /// GNU 2.8.1: EOF before the context `---` is a bare unexpected EOF.
    /// `p_max` is still the hunk buffer, so this is not `no '---' found`.
    #[test]
    fn truncated_context_before_separator_is_unexpected_eof() {
        let input = b"*** a.txt\n--- a.txt\n***************\n*** 1,3 ****\n one\n! two\n";
        assert_eq!(parse_error_of(input), "unexpected end of file in patch");
    }

    /// GNU 2.8.1: a short replacement after a complete pattern is
    /// `context mangled`, at the `*** 1,3 ****` line.
    #[test]
    fn truncated_context_replacement_is_mangled() {
        let input = concat!(
            "*** a.txt\n",
            "--- a.txt\n",
            "***************\n",
            "*** 1,3 ****\n",
            " one\n",
            "! two\n",
            " three\n",
            "--- 1,3 ----\n",
            " one\n",
        );
        assert_eq!(
            parse_error_of(input.as_bytes()),
            "context mangled in hunk at line 4"
        );
        // The same hunk without the third pattern line is a different
        // 2.8.1 failure: the `---` arrives before the pattern count is met.
        let early = b"*** a.txt\n--- a.txt\n***************\n*** 1,3 ****\n one\n! two\n--- 1,3 ----\n one\n";
        assert_eq!(
            parse_error_of(early),
            "Premature '---' at line 7; check line numbers at line 4"
        );
    }

    fn ed_script_forced(input: &[u8]) -> Vec<u8> {
        let parsed = parse_patch_ex(input, false, ForcedDiff::Ed, false).unwrap();
        parsed.files[0].ed_script.clone()
    }

    #[test]
    fn ed_script_stops_at_non_ed_command() {
        assert_eq!(ed_script_forced(b"2d
!echo hi > marker
"), b"2d
");
    }

    #[test]
    fn ed_script_stops_at_w_r_e_shell_lines() {
        for line in ["w !touch marker", "r !echo hi", "e !touch marker"] {
            let input = format!("2d
{line}
");
            assert_eq!(ed_script_forced(input.as_bytes()), b"2d
", "{line}");
        }
    }

    #[test]
    fn ed_script_keeps_bang_text_inside_change_body() {
        assert_eq!(
            ed_script_forced(b"1c
ONE
!echo hi
.
"),
            b"1c
ONE
!echo hi
.
"
        );
    }

    #[test]
    fn ed_script_accepts_s_dot_slash_slash() {
        assert_eq!(ed_script_forced(b"s/.//
"), b"s/.//
");
        assert_eq!(ed_script_forced(b"2d
!echo hi
"), b"2d
");
    }
}
