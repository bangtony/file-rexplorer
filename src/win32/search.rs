use parking_lot::Mutex;
use rayon::prelude::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use super::fs::{get_drives, list_directory_fast, FileEntry};

static SEARCH_GEN: AtomicU64 = AtomicU64::new(0);

fn search_pool() -> &'static rayon::ThreadPool {
    static POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();
    POOL.get_or_init(|| {
        let threads = std::thread::available_parallelism()
            .map(|n| n.get().min(4))
            .unwrap_or(2);
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|i| format!("search-{i}"))
            .build()
            .expect("search thread pool")
    })
}

pub fn search_files(root: &str, query: &str, max_results: usize) -> Vec<FileEntry> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Vec::new();
    }

    let my_gen = SEARCH_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let results = Arc::new(Mutex::new(Vec::<FileEntry>::with_capacity(64)));

    let roots: Vec<String> = if root.eq_ignore_ascii_case("This PC") || root.is_empty() {
        get_drives().into_iter().map(|d| d.path).collect()
    } else {
        vec![root.to_string()]
    };

    let mut frontier = roots;
    let mut depth = 0usize;
    let max_depth = if root.eq_ignore_ascii_case("This PC") { 5 } else { 8 };

    while !frontier.is_empty() && depth < max_depth {
        if SEARCH_GEN.load(Ordering::Relaxed) != my_gen {
            return Vec::new();
        }
        if results.lock().len() >= max_results {
            break;
        }

        let next_frontier = Arc::new(Mutex::new(Vec::<String>::new()));

        search_pool().install(|| {
        frontier.par_iter().for_each(|dir| {
            if SEARCH_GEN.load(Ordering::Relaxed) != my_gen {
                return;
            }
            if results.lock().len() >= max_results {
                return;
            }
            if let Ok(entries) = list_directory_fast(dir, false) {
                let mut local_matches = Vec::new();
                let mut local_dirs = Vec::new();
                for entry in entries {
                    if entry.name.to_ascii_lowercase().contains(&q) {
                        local_matches.push(entry.clone());
                    }
                    if entry.is_dir && !entry.is_symlink {
                        let lower = entry.name.to_ascii_lowercase();
                        if lower != "$recycle.bin"
                            && lower != "system volume information"
                            && lower != "winsxs"
                            && lower != "node_modules"
                            && lower != ".git"
                        {
                            local_dirs.push(entry.path);
                        }
                    }
                }
                if !local_matches.is_empty() {
                    let mut guard = results.lock();
                    for m in local_matches {
                        if guard.len() >= max_results {
                            break;
                        }
                        guard.push(m);
                    }
                }
                if !local_dirs.is_empty() && results.lock().len() < max_results {
                    next_frontier.lock().extend(local_dirs);
                }
            }
        });
        });

        frontier = Arc::try_unwrap(next_frontier)
            .map(|m| m.into_inner())
            .unwrap_or_default();
        depth += 1;
    }

    Arc::try_unwrap(results)
        .map(|m| m.into_inner())
        .unwrap_or_default()
}
