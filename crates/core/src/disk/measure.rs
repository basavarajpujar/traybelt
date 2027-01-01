//! Folder sizes that reflect what deleting would really free.

use std::collections::HashMap;
use std::fs::{self, Metadata};
use std::path::Path;
use std::time::SystemTime;

#[derive(Debug, Default, Clone)]
pub struct Size {
    pub total: u64,
    /// Leaves out files also hard-linked from elsewhere (uv and conda do this),
    /// because deleting this copy would not free them.
    pub frees: u64,
    pub newest: Option<SystemTime>,
    /// Some folders could not be read, so the real size is larger.
    pub partial: bool,
}

#[cfg(unix)]
pub fn on_disk(m: &Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    m.blocks() * 512
}
#[cfg(not(unix))]
pub fn on_disk(m: &Metadata) -> u64 {
    m.len()
}

/// (device, inode, number of links)
#[cfg(unix)]
pub fn identity(m: &Metadata) -> (u64, u64, u64) {
    use std::os::unix::fs::MetadataExt;
    (m.dev(), m.ino(), m.nlink())
}
#[cfg(not(unix))]
pub fn identity(_: &Metadata) -> (u64, u64, u64) {
    (0, 0, 1)
}

/// Doesn't follow links or leave the filesystem.
pub fn measure(path: &Path) -> Size {
    let Ok(top) = fs::symlink_metadata(path) else {
        return Size {
            partial: true,
            ..Size::default()
        };
    };
    let (device, _, links) = identity(&top);
    let own = on_disk(&top);
    let mut size = Size {
        total: own,
        frees: own,
        newest: top.modified().ok(),
        partial: false,
    };
    if !top.is_dir() {
        if links > 1 {
            size.frees = 0;
        }
        return size;
    }
    let mut linked: HashMap<u64, (u64, u64, u64)> = HashMap::new();
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            size.partial = true;
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            let (dev, inode, links) = identity(&meta);
            if dev != device {
                continue;
            }
            size.newest = size.newest.max(meta.modified().ok());
            if meta.is_dir() {
                stack.push(entry.path());
            } else if links > 1 {
                linked.entry(inode).or_insert((0, links, on_disk(&meta))).0 += 1;
                continue;
            }
            size.total += on_disk(&meta);
            size.frees += on_disk(&meta);
        }
    }
    for (seen, links, bytes) in linked.into_values() {
        size.total += bytes;
        if seen >= links {
            size.frees += bytes;
        }
    }
    size
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn hard_links_and_symlinks() {
        const MB: usize = 1 << 20;
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        for name in ["x", "y", "z"] {
            fs::write(a.join(name), vec![1u8; MB]).unwrap();
        }
        fs::hard_link(a.join("x"), b.join("x")).unwrap(); // also outside: not freed
        fs::hard_link(a.join("y"), a.join("y2")).unwrap(); // both inside: freed once
        std::os::unix::fs::symlink("/usr", a.join("s")).unwrap(); // not followed
        let s = measure(&a);
        assert_eq!(s.total as usize / MB, 3);
        assert_eq!(s.frees as usize / MB, 2);
    }
}
