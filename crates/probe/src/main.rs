//! Measurement tool for the PlayvasClear core.
//!
//! Usage:
//!   playvas-clear-probe scan <directory> [threads]
//!   playvas-clear-probe ondisk <directory>
//!   playvas-clear-probe treemap <directory> <width> <height> [tiles.csv]
//!
//! `ondisk` compares the logical file sizes reported by the scan with the
//! space each file actually occupies on the volume (Windows only).
//!
//! The scan is read-only. Results are printed as `key=value` lines.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use playvas_clear_core::scan::{Progress, scan};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("scan") if args.len() >= 2 => {
            let threads = args.get(2).and_then(|t| t.parse().ok()).unwrap_or(0);
            run_scan(PathBuf::from(&args[1]), threads)
        }
        Some("ondisk") if args.len() >= 2 => run_ondisk(PathBuf::from(&args[1])),
        Some("treemap") if args.len() >= 4 => run_treemap(&args),
        _ => {
            eprintln!("usage: playvas-clear-probe scan <directory> [threads] | ondisk <directory> | treemap <directory> <width> <height> [tiles.csv]");
            ExitCode::from(2)
        }
    }
}

fn run_scan(root: PathBuf, threads: usize) -> ExitCode {
    let progress = Progress::default();
    let started = Instant::now();
    let tree = match scan(&root, threads, &progress) {
        Ok(tree) => tree,
        Err(err) => {
            eprintln!("scan failed: {err}");
            return ExitCode::FAILURE;
        }
    };
    let seconds = started.elapsed().as_secs_f64();
    let stats = tree.stats;
    let entries = stats.files + stats.dirs;

    println!("root={}", root.display());
    println!("threads={threads}");
    println!("seconds={seconds:.3}");
    println!("files={}", stats.files);
    println!("dirs={}", stats.dirs);
    println!("bytes={}", stats.bytes);
    println!("gib={:.2}", stats.bytes as f64 / (1u64 << 30) as f64);
    println!("cloud_only_bytes={}", stats.cloud_only_bytes);
    println!("errors={}", stats.errors);
    println!("links_skipped={}", stats.links_skipped);
    println!("entries_per_second={:.0}", entries as f64 / seconds.max(1e-9));
    println!("tree_heap_mib={:.1}", tree.heap_bytes() as f64 / (1u64 << 20) as f64);
    if let Some(peak) = peak_memory_bytes() {
        println!("peak_memory_mib={:.1}", peak as f64 / (1u64 << 20) as f64);
    }

    let mut top = tree.children(0).to_vec();
    top.sort_by_key(|&id| std::cmp::Reverse(tree.node(id).size));
    for id in top.into_iter().take(12) {
        let node = tree.node(id);
        println!(
            "top={:>10.2} GiB {:>9} files  {}{}",
            node.size as f64 / (1u64 << 30) as f64,
            node.files,
            tree.name(id).to_string_lossy(),
            if node.is_link() { "  [link]" } else { "" }
        );
    }
    ExitCode::SUCCESS
}

#[cfg(windows)]
fn peak_memory_bytes() -> Option<usize> {
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: the structure is plain data and its size is passed alongside.
    unsafe {
        let mut counters: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        counters.cb = size;
        (GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) != 0)
            .then_some(counters.PeakWorkingSetSize)
    }
}

#[cfg(not(windows))]
fn peak_memory_bytes() -> Option<usize> {
    None
}

/// Sums the allocated size of every file, separately for cloud-only
/// placeholders and for ordinary files.
#[cfg(windows)]
fn run_ondisk(root: PathBuf) -> ExitCode {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{GetCompressedFileSizeW, INVALID_FILE_SIZE};

    let tree = match scan(&root, 0, &Progress::default()) {
        Ok(tree) => tree,
        Err(err) => {
            eprintln!("scan failed: {err}");
            return ExitCode::FAILURE;
        }
    };
    let started = Instant::now();
    let (mut cloud_files, mut cloud_on_disk) = (0u64, 0u64);
    let (mut local_files, mut local_logical, mut local_on_disk, mut failed) = (0u64, 0u64, 0u64, 0u64);
    for id in 1..tree.len() as u32 {
        let node = tree.node(id);
        if node.is_dir() || node.is_link() || node.parent == playvas_clear_core::scan::NO_PARENT {
            continue;
        }
        let Some(path) = tree.path(id) else { continue };
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        wide.push(0);
        let mut high = 0u32;
        // SAFETY: `wide` is a NUL-terminated UTF-16 string that outlives the call.
        let low = unsafe { GetCompressedFileSizeW(wide.as_ptr(), &mut high) };
        if low == INVALID_FILE_SIZE && std::io::Error::last_os_error().raw_os_error() != Some(0) {
            failed += 1;
            continue;
        }
        let on_disk = ((high as u64) << 32) | low as u64;
        if node.is_cloud_only() {
            cloud_files += 1;
            cloud_on_disk += on_disk;
        } else {
            local_files += 1;
            local_logical += node.size;
            local_on_disk += on_disk;
        }
    }
    let gib = |bytes: u64| bytes as f64 / (1u64 << 30) as f64;
    println!("seconds={:.3}", started.elapsed().as_secs_f64());
    println!("cloud_only_files={cloud_files}");
    println!("cloud_only_logical_gib={:.2}", gib(tree.stats.cloud_only_bytes));
    println!("cloud_only_on_disk_gib={:.2}", gib(cloud_on_disk));
    println!("local_files={local_files}");
    println!("local_logical_gib={:.2}", gib(local_logical));
    println!("local_on_disk_gib={:.2}", gib(local_on_disk));
    println!("failed={failed}");
    ExitCode::SUCCESS
}

#[cfg(not(windows))]
fn run_ondisk(_root: PathBuf) -> ExitCode {
    eprintln!("ondisk is only available on Windows");
    ExitCode::from(2)
}

/// Times the treemap layout of a scanned directory at several detail levels.
/// With a fourth argument the default layout is written as CSV lines of
/// `x,y,w,h,depth,is_dir` (no names) for drawing measurements.
fn run_treemap(args: &[String]) -> ExitCode {
    use playvas_clear_core::treemap::{OTHER, Options, layout};

    let (Ok(width), Ok(height)) = (args[2].parse::<f32>(), args[3].parse::<f32>()) else {
        eprintln!("width and height must be numbers");
        return ExitCode::from(2);
    };
    let tree = match scan(&PathBuf::from(&args[1]), 8, &Progress::default()) {
        Ok(tree) => tree,
        Err(err) => {
            eprintln!("scan failed: {err}");
            return ExitCode::FAILURE;
        }
    };
    println!("entries={}", tree.len());
    println!("tree_heap_mib={:.1}", tree.heap_bytes() as f64 / (1u64 << 20) as f64);
    for min_side in [8.0f32, 4.0, 2.0, 1.0] {
        let options = Options { min_side, max_tiles: 2_000_000, ..Options::default() };
        let mut best = f64::MAX;
        let mut count = 0;
        for _ in 0..5 {
            let started = Instant::now();
            count = layout(&tree, 0, width, height, &options).len();
            best = best.min(started.elapsed().as_secs_f64());
        }
        println!("min_side={min_side} tiles={count} layout_ms={:.2}", best * 1000.0);
    }
    if let Some(path) = args.get(4) {
        let tiles = layout(&tree, 0, width, height, &Options::default());
        let mut csv = String::new();
        for tile in &tiles {
            let is_dir = tile.id != OTHER && tree.node(tile.id).is_dir();
            csv.push_str(&format!(
                "{:.1},{:.1},{:.1},{:.1},{},{}\n",
                tile.x, tile.y, tile.w, tile.h, tile.depth, is_dir as u8
            ));
        }
        if let Err(err) = std::fs::write(path, csv) {
            eprintln!("cannot write {path}: {err}");
            return ExitCode::FAILURE;
        }
        println!("written={} tiles", tiles.len());
    }
    ExitCode::SUCCESS
}
