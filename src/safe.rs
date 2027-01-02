//! Path walk from GNU patch `safe.c`.
//!
//! A relative output path may follow a symlink only when every step stays
//! inside the working directory. A loop or a link that leaves the tree is
//! rejected. The file-descriptor cache from the C code is not needed: this
//! walk only decides whether the name is safe.

use std::collections::VecDeque;
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path};

const MAX_COMPONENTS: usize = 1024;

/// Whether GNU `traverse_path` would allow creating or replacing `path`
/// while the working directory is `root`.
///
/// Absolute paths and names with no directory prefix skip the walk, matching
/// `traverse_another_path`. A missing directory is allowed: patch creates it.
/// `false` means the C code would fail with `ELOOP` or `EXDEV`. That includes
/// a step that is a file, because the C code then tries to read it as a link.
pub fn allows_output_from(root: &Path, path: &str) -> bool {
    if path.starts_with('/') || !path.contains('/') {
        return true;
    }
    let parts = split_rel(path);
    if parts.len() <= 1 {
        return true;
    }
    let dir = &parts[..parts.len() - 1];
    walk(root, dir).is_ok()
}

/// Same check with the process working directory as the tree root.
pub fn allows_output(path: &str) -> bool {
    allows_output_from(Path::new("."), path)
}

fn split_rel(path: &str) -> Vec<String> {
    path.split('/')
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

fn walk(root: &Path, dir_parts: &[String]) -> Result<(), ()> {
    let root_id = fs::metadata(root).ok().map(|meta| (meta.dev(), meta.ino()));
    let mut loc: Vec<String> = Vec::new();
    let mut queue: VecDeque<String> = dir_parts.iter().cloned().collect();
    let mut steps = 0usize;
    while let Some(comp) = queue.pop_front() {
        steps += 1;
        if steps > MAX_COMPONENTS {
            return Err(());
        }
        if comp.is_empty() || comp == "." {
            continue;
        }
        if comp == ".." {
            if loc.pop().is_none() {
                return Err(());
            }
            continue;
        }
        let mut path = root.to_path_buf();
        for part in &loc {
            path.push(part);
        }
        path.push(&comp);
        match fs::symlink_metadata(&path) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => loc.push(comp),
            Err(_) => return Ok(()),
            Ok(meta) if meta.file_type().is_symlink() => {
                let target = fs::read_link(&path).map_err(|_| ())?;
                let extra = symlink_parts(&target, root_id)?;
                for (index, part) in extra.into_iter().enumerate() {
                    queue.insert(index, part);
                }
            }
            Ok(meta) if meta.is_dir() => loc.push(comp),
            // A file where a directory has to be.
            Ok(_) => return Err(()),
        }
    }
    Ok(())
}

/// Components of a symlink target, resolved from the parent of the link.
///
/// An absolute target is kept only when a prefix of it is the working
/// directory. The remainder is then walked from that parent, as `read_symlink`
/// does.
fn symlink_parts(target: &Path, root_id: Option<(u64, u64)>) -> Result<Vec<String>, ()> {
    if target.is_absolute() {
        return rebase_absolute(target, root_id);
    }
    let mut parts = Vec::new();
    for comp in target.components() {
        match comp {
            Component::CurDir => parts.push(".".to_string()),
            Component::ParentDir => parts.push("..".to_string()),
            Component::Normal(name) => parts.push(name.to_string_lossy().into_owned()),
            Component::RootDir | Component::Prefix(_) => return Err(()),
        }
    }
    Ok(parts)
}

fn rebase_absolute(target: &Path, root_id: Option<(u64, u64)>) -> Result<Vec<String>, ()> {
    let Some((dev, ino)) = root_id else {
        return Err(());
    };
    let mut prefix = target.to_path_buf();
    loop {
        if let Ok(meta) = fs::metadata(&prefix)
            && meta.dev() == dev
            && meta.ino() == ino
        {
            let rest = target.strip_prefix(&prefix).map_err(|_| ())?;
            return symlink_parts(rest, None);
        }
        if !prefix.pop() {
            return Err(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    struct Tmp(PathBuf);

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn tmp() -> Tmp {
        let path = std::env::temp_dir().join(format!(
            "patch-rs-safe-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(&path).unwrap();
        Tmp(path)
    }

    #[test]
    fn allows_plain_names_and_missing_dirs() {
        let dir = tmp();
        assert!(allows_output_from(&dir.0, "file"));
        assert!(allows_output_from(&dir.0, "new/dir/file"));
        assert!(!allows_output_from(&dir.0, "../outside"));

        fs::write(dir.0.join("file"), "").unwrap();
        assert!(allows_output_from(&dir.0, "file"));
        assert!(!allows_output_from(&dir.0, "file/x"));
    }

    #[test]
    fn rejects_symlink_loops_and_escapes() {
        let dir = tmp();
        symlink("l2", dir.0.join("l1")).unwrap();
        symlink("l1", dir.0.join("l2")).unwrap();
        assert!(!allows_output_from(&dir.0, "l1/f"));

        fs::create_dir(dir.0.join("g")).unwrap();
        symlink("../../z", dir.0.join("g/bad-rel")).unwrap();
        symlink("/z", dir.0.join("g/bad-abs")).unwrap();
        assert!(!allows_output_from(&dir.0, "g/bad-rel/x"));
        assert!(!allows_output_from(&dir.0, "g/bad-abs/x"));
    }

    #[test]
    fn follows_links_that_stay_inside() {
        let dir = tmp();
        fs::create_dir_all(dir.0.join("abc/def")).unwrap();
        symlink("../../abc/def", dir.0.join("abc/def/ghi")).unwrap();
        assert!(allows_output_from(&dir.0, "abc/def/ghi/jkl"));

        fs::create_dir(dir.0.join("d")).unwrap();
        symlink("d", dir.0.join("ld")).unwrap();
        assert!(allows_output_from(&dir.0, "ld/f"));

        let abs = dir.0.canonicalize().unwrap();
        symlink(&abs, dir.0.join("here")).unwrap();
        symlink(abs.join("here/d"), dir.0.join("here_d")).unwrap();
        assert!(allows_output_from(&dir.0, "here/d/foo"));
        assert!(allows_output_from(&dir.0, "here_d/bar"));

        fs::create_dir(dir.0.join("dir")).unwrap();
        symlink("..", dir.0.join("dir/foo")).unwrap();
        symlink("../..", dir.0.join("dir/bad")).unwrap();
        assert!(allows_output_from(&dir.0, "dir/foo/bar"));
        assert!(!allows_output_from(&dir.0, "dir/bad/baz"));
    }
}
