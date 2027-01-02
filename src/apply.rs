//! Locate and apply hunks, including offset search and fuzz.
//!
//! The search follows GNU patch's `locate_hunk` / `patch_match` /
//! `apply_hunk`. Input lines are 1-based and keep their trailing newline
//! when the file had one.

use crate::diff::{DiffKind, Hunk};
use std::cmp::Ordering;
use std::io::{self, Write};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectStyle {
    Unified,
    /// `new_style` selects ` ****` / ` ----` markers. Old context and normal
    /// diffs use a blank star marker and ` -----`.
    Context {
        new_style: bool,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct RejectNames<'a> {
    pub index: Option<&'a str>,
    pub old_name: &'a str,
    pub new_name: &'a str,
    pub old_time: &'a str,
    pub new_time: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplyError {
    Misordered,
    /// `old` and `new` are hunk-relative line indexes, as GNU reports them.
    Mangled {
        old: i64,
        new: i64,
    },
}

#[derive(Clone, Debug)]
pub struct Applied {
    pub output: Vec<u8>,
    pub where_line: i64,
    pub fuzz: i64,
    pub offset: i64,
}

/// Lines of the input file. Each line includes its `\n` when present.
pub fn split_file(data: &[u8]) -> Vec<Vec<u8>> {
    if data.is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut start = 0usize;
    for (i, &byte) in data.iter().enumerate() {
        if byte == b'\n' {
            lines.push(data[start..=i].to_vec());
            start = i + 1;
        }
    }
    if start < data.len() {
        lines.push(data[start..].to_vec());
    }
    lines
}

pub fn join_lines(lines: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    for line in lines {
        out.extend_from_slice(line);
    }
    out
}

fn ifetch(lines: &[Vec<u8>], number: i64) -> &[u8] {
    if number <= 0 {
        return b"";
    }
    lines
        .get((number as usize) - 1)
        .map(Vec::as_slice)
        .unwrap_or(b"")
}

fn patch_match(
    hunk: &Hunk,
    lines: &[Vec<u8>],
    base: i64,
    offset: i64,
    prefix_fuzz: i64,
    suffix_fuzz: i64,
    ignore_ws: bool,
) -> bool {
    let pat_lines = hunk.ptrn_lines - suffix_fuzz;
    let mut pline = 1 + prefix_fuzz;
    while pline <= pat_lines {
        let file = ifetch(lines, pline - 1 + base + offset);
        let pattern = hunk.text(pline);
        if ignore_ws {
            if !similar(file, pattern) {
                return false;
            }
        } else if file != pattern {
            return false;
        }
        pline += 1;
    }
    true
}

fn similar(a: &[u8], b: &[u8]) -> bool {
    let mut a = if a.last() == Some(&b'\n') {
        &a[..a.len() - 1]
    } else {
        a
    };
    let mut b = if b.last() == Some(&b'\n') {
        &b[..b.len() - 1]
    } else {
        b
    };
    loop {
        if b.is_empty() || b[0] == b' ' || b[0] == b'\t' {
            while !b.is_empty() && (b[0] == b' ' || b[0] == b'\t') {
                b = &b[1..];
            }
            if !a.is_empty() {
                if a[0] != b' ' && a[0] != b'\t' {
                    return false;
                }
                while !a.is_empty() && (a[0] == b' ' || a[0] == b'\t') {
                    a = &a[1..];
                }
            }
            if a.is_empty() || b.is_empty() {
                return a.is_empty() && b.is_empty();
            }
        } else if a.is_empty() || a[0] != b[0] {
            return false;
        } else {
            a = &a[1..];
            b = &b[1..];
        }
    }
}

/// Return the 1-based input line where `hunk` matches, and the fuzz used.
///
/// `in_offset` is updated the way GNU patch updates it: later hunks keep
/// the accumulated shift.
pub fn locate_hunk(
    hunk: &Hunk,
    lines: &[Vec<u8>],
    fuzz: i64,
    in_offset: &mut i64,
    last_frozen: i64,
    ignore_ws: bool,
) -> Option<i64> {
    let input_lines = lines.len() as i64;
    let first_guess = hunk.old_first + *in_offset;
    let pat_lines = hunk.ptrn_lines;
    let prefix_context = hunk.prefix_context;
    let suffix_context = hunk.suffix_context;
    let context = prefix_context.max(suffix_context);
    let mut prefix_fuzz = fuzz + prefix_context - context;
    let suffix_fuzz = fuzz + suffix_context - context;
    let max_where = input_lines - (pat_lines - suffix_fuzz) + 1;
    let min_where = last_frozen + 1;
    let max_pos_offset = max_where - first_guess;
    let mut max_neg_offset = first_guess - min_where;
    let max_offset = max_pos_offset.max(max_neg_offset);

    // A zero-length pattern is not an instant match at first_guess. That
    // shortcut spins on a huge offset (CVE-2026-56289). The search below
    // still matches an empty pattern, and it starts near the end of the file
    // when the guess is past the input.
    if first_guess <= max_neg_offset {
        max_neg_offset = first_guess - 1;
    }

    if prefix_fuzz < 0 && hunk.old_first <= 1 {
        if suffix_fuzz < 0 && (pat_lines != input_lines || prefix_context < last_frozen) {
            return None;
        }
        let offset = 1 - first_guess;
        if last_frozen <= prefix_context
            && offset <= max_pos_offset
            && patch_match(
                hunk,
                lines,
                first_guess,
                offset,
                0,
                suffix_fuzz.max(0),
                ignore_ws,
            )
        {
            *in_offset += offset;
            return Some(first_guess + offset);
        }
        return None;
    } else if prefix_fuzz < 0 {
        prefix_fuzz = 0;
    }

    if suffix_fuzz < 0 {
        let offset = first_guess - (input_lines - pat_lines + 1);
        if offset <= max_neg_offset
            && patch_match(hunk, lines, first_guess, -offset, prefix_fuzz, 0, ignore_ws)
        {
            *in_offset -= offset;
            return Some(first_guess - offset);
        }
        return None;
    }

    let min_offset = if max_pos_offset < 0 {
        first_guess - max_where
    } else if max_neg_offset < 0 {
        first_guess - min_where
    } else {
        0
    };
    let mut offset = min_offset;
    while offset <= max_offset {
        if offset <= max_pos_offset
            && patch_match(
                hunk,
                lines,
                first_guess,
                offset,
                prefix_fuzz,
                suffix_fuzz,
                ignore_ws,
            )
        {
            *in_offset += offset;
            return Some(first_guess + offset);
        }
        if offset <= max_neg_offset
            && patch_match(
                hunk,
                lines,
                first_guess,
                -offset,
                prefix_fuzz,
                suffix_fuzz,
                ignore_ws,
            )
        {
            *in_offset -= offset;
            return Some(first_guess - offset);
        }
        offset += 1;
    }
    None
}

struct OutState {
    buf: Vec<u8>,
    after_newline: bool,
    frozen: i64,
}

fn copy_till(out: &mut OutState, lines: &[Vec<u8>], last: i64) -> bool {
    if out.frozen > last {
        let mut stdout = io::stdout().lock();
        let _ = stdout.write_all(b"misordered hunks! output would be garbled\n");
        let _ = stdout.flush();
        return false;
    }
    while out.frozen < last {
        out.frozen += 1;
        let line = ifetch(lines, out.frozen);
        if !line.is_empty() {
            if !out.after_newline {
                out.buf.push(b'\n');
            }
            out.buf.extend_from_slice(line);
            out.after_newline = line.last() == Some(&b'\n');
        }
    }
    true
}

fn write_hunk_line(out: &mut OutState, text: &[u8]) {
    if !text.is_empty() {
        if !out.after_newline {
            out.buf.push(b'\n');
        }
        out.buf.extend_from_slice(text);
        out.after_newline = text.last() == Some(&b'\n');
    }
}

/// `#ifdef` / `#ifndef` / `#else` / `#endif` placement, matching `apply_hunk`
/// in GNU patch when `-D NAME` is set.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DefState {
    Outside,
    InIfndef,
    InIfdef,
    InElse,
}

fn put_named(out: &mut OutState, keyword: &str, name: &str) {
    if !out.after_newline {
        out.buf.push(b'\n');
    }
    out.buf.extend_from_slice(keyword.as_bytes());
    out.buf.extend_from_slice(name.as_bytes());
    out.buf.push(b'\n');
    out.after_newline = true;
}

fn put_plain(out: &mut OutState, text: &str) {
    if !out.after_newline {
        out.buf.push(b'\n');
    }
    out.buf.extend_from_slice(text.as_bytes());
    out.after_newline = true;
}

fn open_define(out: &mut OutState, state: &mut DefState, name: &str, added: bool) {
    match (*state, added) {
        (DefState::Outside, false) => {
            put_named(out, "#ifndef ", name);
            *state = DefState::InIfndef;
        }
        (DefState::InIfdef, false) | (DefState::InIfndef, true) => {
            put_plain(out, "#else\n");
            *state = DefState::InElse;
        }
        (DefState::Outside, true) => {
            put_named(out, "#ifdef ", name);
            *state = DefState::InIfdef;
        }
        _ => {}
    }
}

fn close_define(out: &mut OutState, state: &mut DefState) {
    if *state != DefState::Outside {
        put_plain(out, "#endif\n");
        *state = DefState::Outside;
    }
}

/// Apply `hunk` at 1-based `where`, appending to `output` which already holds
/// the lines copied before this hunk. `frozen` is the last input line copied.
///
/// `ifdef` is the `-D NAME` symbol. `None` writes the patched file unchanged.
pub fn apply_hunk(
    hunk: &Hunk,
    lines: &[Vec<u8>],
    where_line: i64,
    output: &mut Vec<u8>,
    frozen: &mut i64,
    ifdef: Option<&str>,
) -> Result<(), ApplyError> {
    let mut out = OutState {
        buf: std::mem::take(output),
        after_newline: true,
        frozen: *frozen,
    };
    // `output` was moved into `out.buf`, so the newline state comes from those bytes.
    out.after_newline = out.buf.is_empty() || out.buf.last() == Some(&b'\n');

    let mut old = 1i64;
    let lastline = hunk.ptrn_lines;
    let mut new = lastline + 1;
    let pat_end = hunk.end();
    let mut where_line = where_line;
    let mut def_state = DefState::Outside;
    where_line -= 1;
    while hunk.ch(new) == b'=' || hunk.ch(new) == b'\n' {
        new += 1;
    }
    while old <= lastline {
        if hunk.ch(old) == b'-' {
            if !copy_till(&mut out, lines, where_line + old - 1) {
                *output = out.buf;
                *frozen = out.frozen;
                return Err(ApplyError::Misordered);
            }
            if let Some(name) = ifdef {
                open_define(&mut out, &mut def_state, name, false);
                write_hunk_line(&mut out, hunk.text(old));
            }
            out.frozen += 1;
            old += 1;
        } else if new > pat_end {
            break;
        } else if hunk.ch(new) == b'+' {
            if !copy_till(&mut out, lines, where_line + old - 1) {
                *output = out.buf;
                *frozen = out.frozen;
                return Err(ApplyError::Misordered);
            }
            if let Some(name) = ifdef {
                open_define(&mut out, &mut def_state, name, true);
            }
            write_hunk_line(&mut out, hunk.text(new));
            new += 1;
        } else if hunk.ch(new) != hunk.ch(old) {
            *output = out.buf;
            *frozen = out.frozen;
            return Err(ApplyError::Mangled { old, new });
        } else if hunk.ch(new) == b'!' {
            if !copy_till(&mut out, lines, where_line + old - 1) {
                *output = out.buf;
                *frozen = out.frozen;
                return Err(ApplyError::Misordered);
            }
            if let Some(name) = ifdef {
                // GNU asserts `after_newline` here and always skips the
                // leading newline of the `#ifndef` string.
                put_named(&mut out, "#ifndef ", name);
                def_state = DefState::InIfndef;
            }
            while hunk.ch(old) == b'!' {
                if ifdef.is_some() {
                    write_hunk_line(&mut out, hunk.text(old));
                }
                out.frozen += 1;
                old += 1;
            }
            if ifdef.is_some() {
                put_plain(&mut out, "#else\n");
                def_state = DefState::InElse;
            }
            while hunk.ch(new) == b'!' {
                write_hunk_line(&mut out, hunk.text(new));
                new += 1;
            }
        } else {
            old += 1;
            new += 1;
            if ifdef.is_some() {
                close_define(&mut out, &mut def_state);
            }
        }
    }
    if new <= pat_end && hunk.ch(new) == b'+' {
        if !copy_till(&mut out, lines, where_line + old - 1) {
            *output = out.buf;
            *frozen = out.frozen;
            return Err(ApplyError::Misordered);
        }
        if let Some(name) = ifdef {
            open_define(&mut out, &mut def_state, name, true);
        }
        while new <= pat_end && hunk.ch(new) == b'+' {
            write_hunk_line(&mut out, hunk.text(new));
            new += 1;
        }
    }
    if ifdef.is_some() {
        close_define(&mut out, &mut def_state);
    }
    *output = out.buf;
    *frozen = out.frozen;
    Ok(())
}

/// Copy any input lines not yet consumed.
///
/// A merged hunk past the end of the file leaves `frozen` above the input,
/// which is not a misordered hunk.
pub fn spew_rest(lines: &[Vec<u8>], output: &mut Vec<u8>, frozen: &mut i64) -> bool {
    let last = lines.len() as i64;
    *frozen >= last || apply_tail(lines, output, frozen, last)
}

fn apply_tail(lines: &[Vec<u8>], output: &mut Vec<u8>, frozen: &mut i64, last: i64) -> bool {
    let mut out = OutState {
        buf: std::mem::take(output),
        after_newline: true,
        frozen: *frozen,
    };
    out.after_newline = out.buf.is_empty() || out.buf.last() == Some(&b'\n');
    let ok = copy_till(&mut out, lines, last);
    *output = out.buf;
    *frozen = out.frozen;
    ok
}

pub fn different_line_endings(hunk: &Hunk, lines: &[Vec<u8>], where_line: i64) -> bool {
    let patch = hunk.text(1);
    if patch.len() < 2 {
        return false;
    }
    let patch_crlf =
        patch.len() >= 2 && patch[patch.len() - 2] == b'\r' && patch[patch.len() - 1] == b'\n';
    if lines.is_empty() {
        return false;
    }
    let mut where_line = where_line;
    if where_line > lines.len() as i64 {
        where_line = lines.len() as i64;
    }
    if where_line < 1 {
        where_line = 1;
    }
    let line = ifetch(lines, where_line);
    if line.is_empty() {
        return false;
    }
    let input_crlf =
        line.len() >= 2 && line[line.len() - 2] == b'\r' && line[line.len() - 1] == b'\n';
    patch_crlf != input_crlf
}

pub fn unified_reject_hunk(
    hunk: &Hunk,
    out_offset: i64,
    old_name: &str,
    new_name: &str,
    old_time: &str,
    new_time: &str,
    header: bool,
) -> Vec<u8> {
    let mut out = Vec::new();
    if header {
        push_header(&mut out, b"--- ", old_name, old_time);
        push_header(&mut out, b"+++ ", new_name, new_time);
    }
    out.extend_from_slice(b"@@ -");
    push_range(&mut out, hunk.old_first + out_offset, hunk.ptrn_lines);
    out.extend_from_slice(b" +");
    push_range(&mut out, hunk.new_first + out_offset, hunk.repl_lines);
    out.extend_from_slice(b" @@");
    out.extend_from_slice(&hunk.c_function);
    out.push(b'\n');
    let mut old = 1i64;
    let lastline = hunk.ptrn_lines;
    let mut new = lastline + 1;
    while hunk.ch(new) == b'=' || hunk.ch(new) == b'\n' {
        new += 1;
    }
    loop {
        while hunk.ch(old) == b'-' {
            out.push(b'-');
            out.extend_from_slice(hunk.text(old));
            old += 1;
        }
        while hunk.ch(new) == b'+' {
            out.push(b'+');
            out.extend_from_slice(hunk.text(new));
            new += 1;
        }
        if old > lastline {
            break;
        }
        out.push(b' ');
        out.extend_from_slice(hunk.text(old));
        old += 1;
        new += 1;
    }
    out
}

fn push_header(out: &mut Vec<u8>, tag: &[u8], name: &str, timestr: &str) {
    out.extend_from_slice(tag);
    if name.is_empty() {
        out.extend_from_slice(b"/dev/null");
    } else {
        out.extend_from_slice(name.as_bytes());
    }
    out.extend_from_slice(timestr.as_bytes());
    out.push(b'\n');
}

/// Render one failed hunk the way GNU `abort_hunk` does.
///
/// `header` is true only for the first failed hunk of the file. Names are
/// already in apply order (swapped when `-R` is in effect).
pub fn format_reject_hunk(
    hunk: &Hunk,
    kind: DiffKind,
    style: RejectStyle,
    out_offset: i64,
    names: &RejectNames<'_>,
    header: bool,
) -> Vec<u8> {
    let mut hunk = hunk.clone();
    match style {
        RejectStyle::Unified => {
            if kind != DiffKind::Unified {
                normalize_unified(&mut hunk);
            }
            format_unified_reject(&hunk, out_offset, names, header)
        }
        RejectStyle::Context { new_style } => {
            if kind == DiffKind::Unified {
                normalize_context(&mut hunk);
            }
            format_context_reject(&hunk, new_style, out_offset, names, header)
        }
    }
}

fn normalize_unified(hunk: &mut Hunk) {
    let last = hunk.ptrn_lines;
    let end = hunk.end();
    let mut new = last + 1;
    while hunk.ch(new) == b'=' || hunk.ch(new) == b'\n' {
        new += 1;
    }
    let mut old = 1i64;
    while old <= last {
        if hunk.ch(old) == b'!' {
            hunk.lines[old as usize].ch = b'-';
        }
        old += 1;
    }
    while new <= end {
        if hunk.ch(new) == b'!' {
            hunk.lines[new as usize].ch = b'+';
        }
        new += 1;
    }
}

fn normalize_context(hunk: &mut Hunk) {
    let last = hunk.ptrn_lines;
    let end = hunk.end();
    let mut old = 1i64;
    let mut new = last + 1;
    while hunk.ch(new) == b'=' || hunk.ch(new) == b'\n' {
        new += 1;
    }
    while old <= last {
        if hunk.ch(old) == b'-' {
            if new <= end && hunk.ch(new) == b'+' {
                while old <= last && hunk.ch(old) == b'-' {
                    hunk.lines[old as usize].ch = b'!';
                    old += 1;
                }
                while new <= end && hunk.ch(new) == b'+' {
                    hunk.lines[new as usize].ch = b'!';
                    new += 1;
                }
            } else {
                while old <= last && hunk.ch(old) == b'-' {
                    old += 1;
                }
            }
        } else if new <= end && hunk.ch(new) == b'+' {
            while new <= end && hunk.ch(new) == b'+' {
                new += 1;
            }
        } else {
            old += 1;
            new += 1;
        }
    }
}

fn format_unified_reject(
    hunk: &Hunk,
    out_offset: i64,
    names: &RejectNames<'_>,
    header: bool,
) -> Vec<u8> {
    let mut out = Vec::new();
    if header {
        if let Some(index) = names.index {
            out.extend_from_slice(b"Index: ");
            out.extend_from_slice(index.as_bytes());
            out.push(b'\n');
        }
        push_header(&mut out, b"--- ", names.old_name, names.old_time);
        push_header(&mut out, b"+++ ", names.new_name, names.new_time);
    }
    out.extend_from_slice(b"@@ -");
    push_range(&mut out, hunk.old_first + out_offset, hunk.ptrn_lines);
    out.extend_from_slice(b" +");
    push_range(&mut out, hunk.new_first + out_offset, hunk.repl_lines);
    out.extend_from_slice(b" @@");
    out.extend_from_slice(&hunk.c_function);
    out.push(b'\n');
    let mut old = 1i64;
    let lastline = hunk.ptrn_lines;
    let mut new = lastline + 1;
    while hunk.ch(new) == b'=' || hunk.ch(new) == b'\n' {
        new += 1;
    }
    loop {
        while hunk.ch(old) == b'-' {
            out.push(b'-');
            out.extend_from_slice(hunk.text(old));
            old += 1;
        }
        while hunk.ch(new) == b'+' {
            out.push(b'+');
            out.extend_from_slice(hunk.text(new));
            new += 1;
        }
        if old > lastline {
            break;
        }
        out.push(b' ');
        out.extend_from_slice(hunk.text(old));
        old += 1;
        new += 1;
    }
    out
}

fn format_context_reject(
    hunk: &Hunk,
    new_style: bool,
    out_offset: i64,
    names: &RejectNames<'_>,
    header: bool,
) -> Vec<u8> {
    let (stars, minuses) = if new_style {
        (" ****", " ----")
    } else {
        ("", " -----")
    };
    let mut out = Vec::new();
    if header {
        if let Some(index) = names.index {
            out.extend_from_slice(b"Index: ");
            out.extend_from_slice(index.as_bytes());
            out.push(b'\n');
        }
        push_header(&mut out, b"*** ", names.old_name, names.old_time);
        push_header(&mut out, b"--- ", names.new_name, names.new_time);
    }
    out.extend_from_slice(b"***************");
    out.extend_from_slice(&hunk.c_function);
    out.push(b'\n');
    let oldfirst = hunk.old_first + out_offset;
    let newfirst = hunk.new_first + out_offset;
    let oldlast = oldfirst + hunk.ptrn_lines - 1;
    let newlast = newfirst + hunk.repl_lines - 1;
    let end = hunk.end();
    let mut i = 0i64;
    while i <= end {
        match hunk.ch(i) {
            b'*' => push_context_range(&mut out, b"*** ", oldfirst, oldlast, stars),
            b'=' => push_context_range(&mut out, b"--- ", newfirst, newlast, minuses),
            b' ' | b'-' | b'+' | b'!' => {
                out.push(hunk.ch(i));
                out.push(b' ');
                out.extend_from_slice(hunk.text(i));
            }
            b'\n' => out.extend_from_slice(hunk.text(i)),
            _ => {}
        }
        i += 1;
    }
    out
}

fn push_context_range(out: &mut Vec<u8>, tag: &[u8], first: i64, last: i64, marker: &str) {
    out.extend_from_slice(tag);
    match last.cmp(&first) {
        Ordering::Less => out.extend_from_slice(b"0"),
        Ordering::Equal => out.extend_from_slice(first.to_string().as_bytes()),
        Ordering::Greater => {
            out.extend_from_slice(first.to_string().as_bytes());
            out.push(b',');
            out.extend_from_slice(last.to_string().as_bytes());
        }
    }
    out.extend_from_slice(marker.as_bytes());
    out.push(b'\n');
}

fn push_range(out: &mut Vec<u8>, start: i64, count: i64) {
    match count {
        0 => {
            out.extend_from_slice((start - 1).to_string().as_bytes());
            out.extend_from_slice(b",0");
        }
        1 => out.extend_from_slice(start.to_string().as_bytes()),
        _ => {
            out.extend_from_slice(start.to_string().as_bytes());
            out.push(b',');
            out.extend_from_slice(count.to_string().as_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::parse_patch;

    #[test]
    fn context_line_with_no_newline_marker_matches_exactly() {
        let diff = b"--- a.txt\n+++ a.txt\n@@ -1,3 +1,3 @@\n one\n-two\n+TWO\n three\n\\ No newline at end of file\n";
        let parsed = parse_patch(diff).unwrap();
        let hunk = &parsed.files[0].hunks[0];
        // The file ends without a newline, like the marked context line.
        let lines = split_file(b"one\ntwo\nthree");
        let mut offset = 0i64;
        assert_eq!(locate_hunk(hunk, &lines, 0, &mut offset, 0, false), Some(1));
        let mut output = Vec::new();
        let mut frozen = 0i64;
        apply_hunk(hunk, &lines, 1, &mut output, &mut frozen, None).unwrap();
        while frozen < lines.len() as i64 {
            frozen += 1;
            output.extend_from_slice(&lines[(frozen - 1) as usize]);
        }
        assert_eq!(output, b"one\nTWO\nthree");
    }

    #[test]
    fn context_line_with_no_newline_marker_needs_fuzz_when_file_ends_with_newline() {
        let diff = b"--- a.txt\n+++ a.txt\n@@ -1,3 +1,3 @@\n one\n-two\n+TWO\n three\n\\ No newline at end of file\n";
        let parsed = parse_patch(diff).unwrap();
        let hunk = &parsed.files[0].hunks[0];
        // GNU patch 2.8.1 treats the marked context line as a mismatch here
        // and applies the hunk with fuzz 1.
        let lines = split_file(b"one\ntwo\nthree\n");
        let mut offset = 0i64;
        assert_eq!(locate_hunk(hunk, &lines, 0, &mut offset, 0, false), None);
        let mut offset = 0i64;
        assert_eq!(locate_hunk(hunk, &lines, 1, &mut offset, 0, false), Some(1));
    }

    #[test]
    fn exact_replace() {
        let parsed = parse_patch(b"--- foo\n+++ foo\n@@ -1 +1 @@\n-old\n+new\n").unwrap();
        let hunk = &parsed.files[0].hunks[0];
        let lines = split_file(b"old\n");
        let mut offset = 0i64;
        let found = locate_hunk(hunk, &lines, 0, &mut offset, 0, false);
        assert_eq!(found, Some(1));
        assert_eq!(offset, 0);
        let mut output = Vec::new();
        let mut frozen = 0i64;
        assert!(apply_hunk(hunk, &lines, 1, &mut output, &mut frozen, None).is_ok());
        spew_rest(&lines, &mut output, &mut frozen);
        assert_eq!(output, b"new\n");
    }

    #[test]
    fn offset_and_fuzz_like_asymmetric_hunk() {
        let parsed = parse_patch(b"--- a\n+++ a\n@@ -1,3 +1,4 @@\n 2\n+2a\n 3\n 4\n").unwrap();
        let hunk = &parsed.files[0].hunks[0];
        let lines = split_file(b"1\n2\n3\n4\n5\n");
        let mut offset = 0i64;
        assert!(locate_hunk(hunk, &lines, 0, &mut offset, 0, false).is_none());
        offset = 0;
        let found = locate_hunk(hunk, &lines, 1, &mut offset, 0, false);
        assert_eq!(found, Some(2));
        assert_eq!(offset, 1);
    }

    #[test]
    fn null_range_with_huge_offset_lands_at_end() {
        let parsed =
            parse_patch(b"--- f\n+++ f\n@@ -999999999999,0 +999999999999,1 @@\n+x\n").unwrap();
        let hunk = &parsed.files[0].hunks[0];
        let lines = split_file(b"a\nb\n");
        let mut offset = 0i64;
        let found = locate_hunk(hunk, &lines, 0, &mut offset, 0, false);
        assert_eq!(found, Some(3));
        assert_eq!(offset, -999999999997);
    }

    fn applied(patch: &[u8], input: &[u8], ifdef: Option<&str>) -> Vec<u8> {
        let parsed = parse_patch(patch).unwrap();
        let hunk = &parsed.files[0].hunks[0];
        let lines = split_file(input);
        let mut offset = 0i64;
        let found = locate_hunk(hunk, &lines, 0, &mut offset, 0, false).unwrap();
        let mut output = Vec::new();
        let mut frozen = 0i64;
        apply_hunk(hunk, &lines, found, &mut output, &mut frozen, ifdef).unwrap();
        assert!(spew_rest(&lines, &mut output, &mut frozen));
        output
    }

    #[test]
    fn ifdef_change_add_and_delete_match_gnu() {
        let input = b"1\n2\n3\n4\n5\n";
        let change = b"--- f\n+++ f\n@@ -2,3 +2,3 @@\n 2\n-3\n+X\n 4\n";
        let add = b"--- f\n+++ f\n@@ -2,2 +2,3 @@\n 2\n+N\n 3\n";
        let delete = b"--- f\n+++ f\n@@ -2,3 +2,2 @@\n 2\n-3\n 4\n";
        assert_eq!(
            applied(change, input, Some("FOO")),
            b"1\n2\n#ifndef FOO\n3\n#else\nX\n#endif\n4\n5\n"
        );
        assert_eq!(
            applied(add, input, Some("FOO")),
            b"1\n2\n#ifdef FOO\nN\n#endif\n3\n4\n5\n"
        );
        assert_eq!(
            applied(delete, input, Some("FOO")),
            b"1\n2\n#ifndef FOO\n3\n#endif\n4\n5\n"
        );
        assert_eq!(applied(change, input, None), b"1\n2\nX\n4\n5\n");
        assert_eq!(applied(add, input, None), b"1\n2\nN\n3\n4\n5\n");
        assert_eq!(applied(delete, input, None), b"1\n2\n4\n5\n");
    }

    #[test]
    fn ifdef_context_and_normal_change_match_unified() {
        let input = b"1\n2\n3\n4\n5\n";
        let want = b"1\n2\n#ifndef FOO\n3\n#else\nX\n#endif\n4\n5\n";
        let context = b"\
*** f
--- f
***************
*** 1,5 ****
  1
  2
! 3
  4
  5
--- 1,5 ----
  1
  2
! X
  4
  5
";
        let normal = b"\
Index: f
3c3
< 3
---
> X
";
        assert_eq!(applied(context, input, Some("FOO")), want);
        assert_eq!(applied(normal, input, Some("FOO")), want);
    }
}
