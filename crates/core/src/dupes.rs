//! Detection of files with identical content.
//!
//! Files are never called duplicates because of their name or size alone.
//! Candidates are narrowed in three steps: equal size, equal hash of the
//! first block, equal hash of the whole content. Only files that pass all
//! three end up in one group.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use rayon::prelude::*;

use crate::scan::Tree;

/// Bytes hashed in the second step.
const HEAD: usize = 64 * 1024;
const BUFFER: usize = 1024 * 1024;

type Digest = [u8; 32];

/// A file that may have duplicates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// Index of the tree the file was found in, as passed to [`candidates`].
    pub source: usize,
    /// Id of the file in that tree.
    pub id: u32,
    pub path: PathBuf,
    pub size: u64,
}

/// Files with identical content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// Size of each file.
    pub size: u64,
    /// Indices into the candidates passed to [`find`]; at least two.
    pub files: Vec<usize>,
}

impl Group {
    /// Bytes that are freed when all files but one are removed.
    pub fn reclaimable(&self) -> u64 {
        self.size * (self.files.len() as u64 - 1)
    }
}

#[derive(Debug, Default)]
pub struct Report {
    /// Largest reclaimable size first.
    pub groups: Vec<Group>,
    /// Candidates that could not be read or changed while they were read.
    pub skipped: usize,
    pub cancelled: bool,
}

/// Counters that can be observed from another thread while [`find`] runs.
#[derive(Debug, Default)]
pub struct Progress {
    /// Bytes that have to be read in the current step, and bytes read so far.
    pub total_bytes: AtomicU64,
    pub read_bytes: AtomicU64,
    /// 1 while first blocks are compared, 2 while whole files are.
    pub step: AtomicU64,
    cancel: AtomicBool,
}

impl Progress {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// Files of the given trees that share their size with at least one other
/// file and are at least `min_size` bytes long.
///
/// Links are left out because they are not content of their own, and files
/// that exist only in cloud storage because reading them would download
/// them. `accept` can leave out further files by tree index, id and path.
pub fn candidates(trees: &[&Tree], min_size: u64, accept: impl Fn(usize, u32, &Path) -> bool) -> Vec<Candidate> {
    let min_size = min_size.max(1);
    let eligible = |tree: &Tree, id: usize| {
        let node = &tree.nodes()[id];
        !node.is_dir() && !node.is_link() && !node.is_cloud_only() && !node.is_unreadable() && node.size >= min_size
    };
    let mut counts: HashMap<u64, u32> = HashMap::new();
    for tree in trees {
        for id in 0..tree.len() {
            if eligible(tree, id) {
                *counts.entry(tree.nodes()[id].size).or_default() += 1;
            }
        }
    }
    let mut found = Vec::new();
    for (source, tree) in trees.iter().enumerate() {
        for id in 0..tree.len() {
            let size = tree.nodes()[id].size;
            if eligible(tree, id) && counts[&size] > 1 {
                if let Some(path) = tree.path(id as u32).filter(|path| accept(source, id as u32, path)) {
                    found.push(Candidate {
                        source,
                        id: id as u32,
                        path,
                        size,
                    });
                }
            }
        }
    }
    found
}

/// What a file is on its volume, so that two names of one file (hard links)
/// are not taken for two copies. `None` if it cannot be told.
#[cfg(unix)]
pub(crate) fn identity(file: &File) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = file.metadata().ok()?;
    Some((metadata.dev(), metadata.ino()))
}

#[cfg(windows)]
pub(crate) fn identity(file: &File) -> Option<(u64, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle belongs to `file`, which outlives the call, and
    // `information` is a valid place to write the result to.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut information) }.ok()?;
    Some((
        information.dwVolumeSerialNumber as u64,
        ((information.nFileIndexHigh as u64) << 32) | information.nFileIndexLow as u64,
    ))
}

struct Read1 {
    digest: Digest,
    identity: (u64, u64),
}

/// What is compared before and after reading to notice a file that changed
/// in between.
fn stamp(file: &File) -> Option<(u64, Option<std::time::SystemTime>)> {
    let metadata = file.metadata().ok()?;
    Some((metadata.len(), metadata.modified().ok()))
}

/// Hashes up to `limit` bytes of a file. `None` if the file cannot be read,
/// cannot be told apart from its other names, is not `size` bytes long, was
/// written to while it was read, or the run has been cancelled.
fn hash(path: &Path, size: u64, limit: u64, progress: &Progress) -> Option<Read1> {
    let mut file = File::open(path).ok()?;
    let opened = stamp(&file)?;
    if opened.0 != size {
        return None;
    }
    let identity = identity(&file)?;
    let wanted = size.min(limit);
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0u8; BUFFER.min(wanted as usize).max(1)];
    let mut left = wanted;
    while left > 0 {
        if progress.is_cancelled() {
            return None;
        }
        let part = (buffer.len() as u64).min(left) as usize;
        let read = file.read(&mut buffer[..part]).ok()?;
        if read == 0 {
            return None; // shorter than when it was scanned
        }
        hasher.update(&buffer[..read]);
        progress.read_bytes.fetch_add(read as u64, Ordering::Relaxed);
        left -= read as u64;
    }
    // A file that grew or was rewritten while it was read is not what was
    // hashed: the whole file must have been read to its end, and its length
    // and modification time must be what they were when it was opened.
    if wanted == size && file.read(&mut buffer[..1]).ok()? != 0 {
        return None;
    }
    if stamp(&file)? != opened {
        return None;
    }
    Some(Read1 {
        digest: *hasher.finalize().as_bytes(),
        identity,
    })
}

/// Splits every group of `groups` (size, members) by the hash of the first
/// `limit` bytes of its members. All files are read in one parallel pass.
/// Members that cannot be read are counted in `skipped`; of several names of
/// one file only the first is kept.
fn split(candidates: &[Candidate], groups: &[(u64, Vec<usize>)], limit: u64, threads: &rayon::ThreadPool, progress: &Progress, skipped: &AtomicU64) -> Vec<(u64, Vec<usize>)> {
    let flat: Vec<(usize, usize)> = groups
        .iter()
        .enumerate()
        .flat_map(|(group, (_, members))| members.iter().map(move |&index| (group, index)))
        .collect();
    let hashed: Vec<(usize, usize, Option<Read1>)> = threads.install(|| {
        flat.par_iter()
            .map(|&(group, index)| (group, index, hash(&candidates[index].path, candidates[index].size, limit, progress)))
            .collect()
    });
    let mut by_digest: HashMap<(usize, Digest), Vec<usize>> = HashMap::new();
    let mut seen: HashMap<(usize, Digest), Vec<(u64, u64)>> = HashMap::new();
    for (group, index, read) in hashed {
        let Some(read) = read else {
            if !progress.is_cancelled() {
                skipped.fetch_add(1, Ordering::Relaxed);
            }
            continue;
        };
        let known = seen.entry((group, read.digest)).or_default();
        if known.contains(&read.identity) {
            continue;
        }
        known.push(read.identity);
        by_digest.entry((group, read.digest)).or_default().push(index);
    }
    let mut parts: Vec<(u64, Vec<usize>)> = by_digest
        .into_iter()
        .filter(|(_, part)| part.len() > 1)
        .map(|((group, _), part)| (groups[group].0, part))
        .collect();
    parts.sort_unstable();
    parts
}

/// Groups `candidates` by content. `threads` of 0 lets the library choose.
pub fn find(candidates: &[Candidate], threads: usize, progress: &Progress) -> Report {
    let mut report = Report::default();
    let Ok(pool) = rayon::ThreadPoolBuilder::new().num_threads(threads).build() else {
        report.skipped = candidates.len();
        return report;
    };
    let skipped = AtomicU64::new(0);

    // Step 1: equal size.
    let mut by_size: HashMap<u64, Vec<usize>> = HashMap::new();
    for (index, candidate) in candidates.iter().enumerate() {
        if candidate.size > 0 {
            by_size.entry(candidate.size).or_default().push(index);
        }
    }
    let mut sized: Vec<(u64, Vec<usize>)> = by_size.into_iter().filter(|(_, members)| members.len() > 1).collect();
    sized.sort_unstable();

    // Step 2: equal first block.
    progress.step.store(1, Ordering::Relaxed);
    progress.read_bytes.store(0, Ordering::Relaxed);
    progress.total_bytes.store(
        sized.iter().map(|(size, members)| size.min(&(HEAD as u64)) * members.len() as u64).sum(),
        Ordering::Relaxed,
    );
    let headed = split(candidates, &sized, HEAD as u64, &pool, progress, &skipped);

    // Step 3: equal content. Files no longer than the first block are done.
    progress.step.store(2, Ordering::Relaxed);
    progress.read_bytes.store(0, Ordering::Relaxed);
    progress.total_bytes.store(
        headed.iter().filter(|(size, _)| *size > HEAD as u64).map(|(size, members)| size * members.len() as u64).sum(),
        Ordering::Relaxed,
    );
    let (short, long): (Vec<_>, Vec<_>) = headed.into_iter().partition(|(size, _)| *size <= HEAD as u64);
    let compared = split(candidates, &long, u64::MAX, &pool, progress, &skipped);
    report.groups = short.into_iter().chain(compared).map(|(size, files)| Group { size, files }).collect();

    // A cancelled run has not compared everything it would report.
    report.cancelled = progress.is_cancelled();
    if report.cancelled {
        report.groups.clear();
    }
    report.skipped = skipped.load(Ordering::Relaxed) as usize;
    report.groups.sort_by(|a, b| b.reclaimable().cmp(&a.reclaimable()).then_with(|| a.files.cmp(&b.files)));
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn a_file_that_grows_after_it_was_opened_is_noticed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log.bin");
        std::fs::write(&path, vec![1u8; 4_000]).unwrap();
        let file = File::open(&path).unwrap();
        let opened = stamp(&file).unwrap();
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"more").unwrap();
        assert_ne!(stamp(&file).unwrap(), opened);
    }

    #[test]
    fn a_file_longer_than_expected_is_not_hashed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        std::fs::write(&path, vec![1u8; 4_000]).unwrap();
        let progress = Progress::default();
        assert!(hash(&path, 4_000, u64::MAX, &progress).is_some());
        assert!(hash(&path, 3_967, u64::MAX, &progress).is_none());
        assert!(hash(&path, 4_033, u64::MAX, &progress).is_none());
    }
}
