//! The user's own photo folders: finding the photos in them and choosing the next one.
//!
//! Wally only reads these folders. It never changes, moves or deletes anything in them.

use std::path::{Path, PathBuf};

/// How deep inside a chosen folder Wally looks (the folder itself is depth 0).
const MAX_DEPTH: usize = 4;
/// The most photos Wally lists from all folders together, so a huge drive stays quick.
pub const MAX_PHOTOS: usize = 10_000;
/// File types Wally can show. Everything else (videos, documents, RAW files) is ignored.
const PHOTO_EXTENSIONS: [&str; 3] = ["jpg", "jpeg", "png"];

/// Returns every photo in `folders` (and their subfolders, a few levels deep), sorted by
/// path and without repeats. Hidden files and folders (names starting with a dot) are
/// skipped, and folder links are not followed, so a link back to a parent can't loop.
/// Folders that are missing or unreadable are skipped.
#[must_use]
pub fn scan(folders: &[String]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for folder in folders {
        walk(Path::new(folder), 0, &mut found);
        if found.len() >= MAX_PHOTOS {
            break;
        }
    }
    found.sort();
    found.dedup();
    found.truncate(MAX_PHOTOS);
    found
}

fn walk(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        if found.len() >= MAX_PHOTOS {
            return;
        }
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            if depth < MAX_DEPTH {
                subdirs.push(path);
            }
        } else if is_photo(&path) && path.is_file() {
            // `is_file` follows a link to a photo, but a link to a folder was never walked.
            found.push(path);
        }
    }
    subdirs.sort();
    for sub in subdirs {
        walk(&sub, depth + 1, found);
    }
}

/// `true` for file names ending in `.jpg`, `.jpeg` or `.png`, in any case.
#[must_use]
pub fn is_photo(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            PHOTO_EXTENSIONS
                .iter()
                .any(|allowed| ext.eq_ignore_ascii_case(allowed))
        })
}

/// Chooses the photo to show after `last`. In order, that's the next one by path (back to the
/// first after the last). With a `shuffle_seed`, it's a random photo other than `last`.
#[must_use]
pub fn next_photo<'a>(
    photos: &'a [PathBuf],
    last: Option<&str>,
    shuffle_seed: Option<u64>,
) -> Option<&'a PathBuf> {
    let last = last.map(Path::new);
    if let Some(seed) = shuffle_seed {
        let others: Vec<&PathBuf> = photos
            .iter()
            .filter(|p| Some(p.as_path()) != last)
            .collect();
        if others.is_empty() {
            return photos.first();
        }
        let pick = usize::try_from(seed % others.len() as u64).unwrap_or(0);
        return others.get(pick).copied();
    }
    let next = last
        .and_then(|last| photos.iter().position(|p| p == last))
        .map_or(0, |idx| (idx + 1) % photos.len().max(1));
    photos.get(next)
}

/// A short, stable ID for a photo's path, used for its preview file names.
#[must_use]
pub fn photo_id(path: &Path) -> String {
    // FNV-1a: tiny, stable across runs and versions (unlike the standard library's hasher).
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.to_string_lossy().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("folder_{hash:016x}")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("wally-folders-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn finds_photos_in_subfolders_and_ignores_everything_else() {
        let root = temp_dir("scan");
        for rel in [
            "b.JPG",
            "a.png",
            "notes.txt",
            "clip.mp4",
            "raw.CR2",
            ".hidden.jpg",
            ".thumbnails/x.jpg",
            "2024/trip/c.jpeg",
            "2024/trip/d.txt",
            "1/2/3/4/deep-enough.jpg",
            "1/2/3/4/5/too-deep.jpg",
        ] {
            let path = root.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"x").unwrap();
        }
        let missing = root.join("not-there").to_string_lossy().into_owned();
        let folder = root.to_string_lossy().into_owned();
        // The same folder twice, and a missing one, change nothing.
        let found = scan(&[folder.clone(), missing, folder]);
        let names: Vec<String> = found
            .iter()
            .map(|p| {
                p.strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        assert_eq!(
            names,
            vec![
                "1/2/3/4/deep-enough.jpg",
                "2024/trip/c.jpeg",
                "a.png",
                "b.JPG"
            ]
        );
        let _ = fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_link_back_to_a_parent_does_not_loop() {
        let root = temp_dir("loop");
        fs::write(root.join("a.jpg"), b"x").unwrap();
        std::os::unix::fs::symlink(&root, root.join("again")).unwrap();
        let found = scan(&[root.to_string_lossy().into_owned()]);
        assert_eq!(found, vec![root.join("a.jpg")]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn goes_through_photos_in_order_or_shuffled() {
        let photos: Vec<PathBuf> = ["/p/a.jpg", "/p/b.jpg", "/p/c.jpg"]
            .into_iter()
            .map(PathBuf::from)
            .collect();
        let path = |p: Option<&PathBuf>| p.map(|p| p.to_string_lossy().into_owned());
        assert_eq!(
            path(next_photo(&photos, None, None)).as_deref(),
            Some("/p/a.jpg")
        );
        assert_eq!(
            path(next_photo(&photos, Some("/p/a.jpg"), None)).as_deref(),
            Some("/p/b.jpg")
        );
        assert_eq!(
            path(next_photo(&photos, Some("/p/c.jpg"), None)).as_deref(),
            Some("/p/a.jpg")
        );
        // A photo that was removed from the folder starts again from the first.
        assert_eq!(
            path(next_photo(&photos, Some("/p/gone.jpg"), None)).as_deref(),
            Some("/p/a.jpg")
        );
        // Shuffle never repeats the photo on screen.
        for seed in 0..20 {
            assert_ne!(
                path(next_photo(&photos, Some("/p/b.jpg"), Some(seed))).as_deref(),
                Some("/p/b.jpg")
            );
        }
        assert!(next_photo(&[], None, Some(3)).is_none());
        assert!(next_photo(&[], Some("/p/a.jpg"), None).is_none());
    }

    #[test]
    fn photo_ids_are_stable_and_differ_by_path() {
        let a = photo_id(Path::new("/photos/a.jpg"));
        assert_eq!(a, photo_id(Path::new("/photos/a.jpg")));
        assert_ne!(a, photo_id(Path::new("/photos/b.jpg")));
        assert!(a.starts_with("folder_") && a.len() == 23);
    }
}
