//! Pure-Rust 64-bit FNV-1a incremental task fingerprint cache stored in `OUT_DIR/.build-pretty-cache`.

use std::{
	fs,
	path::{Path, PathBuf},
};

const FNV_OFFSET_BASIS_64: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME_64: u64 = 0x0100_0000_01b3;

#[derive(Clone, Copy)]
struct Fnv1a64(u64);

impl Fnv1a64 {
	const fn new() -> Self {
		Self(FNV_OFFSET_BASIS_64)
	}

	fn update(&mut self, bytes: &[u8]) {
		for &b in bytes {
			self.0 ^= u64::from(b);
			self.0 = self.0.wrapping_mul(FNV_PRIME_64);
		}
	}

	fn update_u64(&mut self, val: u64) {
		self.update(&val.to_le_bytes());
	}

	const fn finish(self) -> u64 {
		self.0
	}
}

/// Computes a deterministic 64-bit content fingerprint over `task_salt` and all `watch_paths`
/// (recursing into directories in lexicographical path order).
///
/// Returns `None` if `watch_paths` is empty or if any watched path cannot be read (so un-watchable
/// or missing inputs always force execution rather than a false cache hit).
pub(crate) fn compute_task_fingerprint(task_salt: &str, watch_paths: &[PathBuf]) -> Option<String> {
	if watch_paths.is_empty() {
		return None;
	}
	let mut hasher = Fnv1a64::new();
	hasher.update(b"build-pretty-v2\0");
	hasher.update(task_salt.as_bytes());
	hasher.update(b"\0");

	for watch in watch_paths {
		if !hash_path_recursive(&mut hasher, watch, watch) {
			return None;
		}
	}

	Some(format!("{:016x}", hasher.finish()))
}

fn hash_path_recursive(hasher: &mut Fnv1a64, root: &Path, current: &Path) -> bool {
	let Ok(meta) = fs::metadata(current) else {
		return false;
	};
	let rel = current.strip_prefix(root).unwrap_or(current);
	hasher.update(rel.to_string_lossy().as_bytes());
	hasher.update(b"\0");

	if meta.is_file() {
		let Ok(bytes) = fs::read(current) else {
			return false;
		};
		hasher.update_u64(bytes.len() as u64);
		hasher.update(&bytes);
		hasher.update(b"\xff");
		true
	} else if meta.is_dir() {
		let Ok(read_dir) = fs::read_dir(current) else {
			return false;
		};
		let mut children: Vec<PathBuf> = read_dir.filter_map(Result::ok).map(|e| e.path()).collect();
		children.sort();
		hasher.update(b"DIR\0");
		for child in children {
			if !hash_path_recursive(hasher, root, &child) {
				return false;
			}
		}
		true
	} else {
		false
	}
}

pub(crate) fn all_outputs_exist(generated_paths: &[PathBuf]) -> bool {
	generated_paths.iter().all(|p| p.exists())
}

pub(crate) fn stamp_file_path(cache_root: &Path, task_index: usize, task_name: &str) -> PathBuf {
	let sanitized: String = task_name
		.chars()
		.map(|c| {
			if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
				c
			} else {
				'_'
			}
		})
		.take(48)
		.collect();
	cache_root
		.join(".build-pretty-cache")
		.join(format!("{task_index:03}_{sanitized}.stamp"))
}

pub(crate) fn is_stamp_fresh(
	cache_root: &Path,
	task_index: usize,
	task_name: &str,
	fingerprint: &str,
	generated_paths: &[PathBuf],
) -> bool {
	if !all_outputs_exist(generated_paths) {
		return false;
	}
	let stamp = stamp_file_path(cache_root, task_index, task_name);
	fs::read_to_string(stamp).is_ok_and(|saved| saved.trim() == fingerprint)
}

pub(crate) fn write_stamp(cache_root: &Path, task_index: usize, task_name: &str, fingerprint: &str) {
	let stamp = stamp_file_path(cache_root, task_index, task_name);
	if let Some(parent) = stamp.parent() {
		let _ = fs::create_dir_all(parent);
	}
	let _ = fs::write(stamp, fingerprint);
}
