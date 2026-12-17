//! Type-safe Cargo `build.rs` environment context and one-line Git / build-metadata `rustc-env` exporters.

use std::{
	env, fs,
	path::{Path, PathBuf},
	process::Command,
};

use crate::{
	build_type_string::detect_build_profile,
	directive::{rerun_if_changed, rustc_env},
};

/// Snapshot of standard environment variables provided by Cargo to `build.rs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildContext {
	/// `CARGO_PKG_NAME`
	pub pkg_name: String,
	/// `CARGO_PKG_VERSION`
	pub pkg_version: String,
	/// `PROFILE` (`"debug"`, `"release"`, or custom profile)
	pub profile: String,
	/// `TARGET` triple (for example `"x86_64-pc-windows-msvc"`)
	pub target: String,
	/// `HOST` triple
	pub host: String,
	/// `CARGO_CFG_TARGET_OS` (for example `"windows"`, `"linux"`, `"macos"`)
	pub target_os: String,
	/// `CARGO_CFG_TARGET_ARCH` (for example `"x86_64"`, `"aarch64"`)
	pub target_arch: String,
	/// `CARGO_CFG_TARGET_ENV` (for example `"msvc"`, `"gnu"`, `"musl"`)
	pub target_env: String,
	/// `CARGO_CFG_TARGET_FAMILY` (for example `"windows"`, `"unix"`, `"wasm"`)
	pub target_family: String,
	/// `CARGO_CFG_TARGET_ENDIAN` (`"little"` or `"big"`)
	pub target_endian: String,
	/// `CARGO_CFG_TARGET_POINTER_WIDTH` (`"64"`, `"32"`, etc.)
	pub target_pointer_width: String,
	/// `OPT_LEVEL` (`"0"`, `"1"`, `"2"`, `"3"`, `"s"`, `"z"`)
	pub opt_level: String,
	/// Parsed boolean from `DEBUG`
	pub debug: bool,
	/// Parsed parallel job count from `NUM_JOBS` (defaults to `1`)
	pub num_jobs: usize,
	/// `OUT_DIR` where generated build artifacts and task caches live
	pub out_dir: Option<PathBuf>,
	/// `CARGO_MANIFEST_DIR` containing the crate's `Cargo.toml`
	pub manifest_dir: Option<PathBuf>,
}

impl BuildContext {
	/// Reads Cargo's `build.rs` environment variables (with safe fallbacks when invoked outside Cargo, e.g. in tests).
	#[must_use]
	pub fn from_env() -> Self {
		let debug_raw = env::var("DEBUG").unwrap_or_default();
		let debug = matches!(debug_raw.trim(), "true" | "1" | "2");
		let num_jobs = env::var("NUM_JOBS")
			.ok()
			.and_then(|s| s.trim().parse::<usize>().ok())
			.unwrap_or(1)
			.max(1);

		Self {
			pkg_name: env::var("CARGO_PKG_NAME").unwrap_or_default(),
			pkg_version: env::var("CARGO_PKG_VERSION").unwrap_or_default(),
			profile: detect_build_profile(),
			target: env::var("TARGET").unwrap_or_default(),
			host: env::var("HOST").unwrap_or_default(),
			target_os: env::var("CARGO_CFG_TARGET_OS").unwrap_or_else(|_| String::from(env::consts::OS)),
			target_arch: env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| String::from(env::consts::ARCH)),
			target_env: env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default(),
			target_family: env::var("CARGO_CFG_TARGET_FAMILY").unwrap_or_else(|_| String::from(env::consts::FAMILY)),
			target_endian: env::var("CARGO_CFG_TARGET_ENDIAN").unwrap_or_default(),
			target_pointer_width: env::var("CARGO_CFG_TARGET_POINTER_WIDTH").unwrap_or_default(),
			opt_level: env::var("OPT_LEVEL").unwrap_or_default(),
			debug,
			num_jobs,
			out_dir: env::var_os("OUT_DIR").map(PathBuf::from),
			manifest_dir: env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from),
		}
	}

	/// Returns `true` when Cargo's `TARGET` triple differs from `HOST`.
	#[must_use]
	pub fn is_cross_compiling(&self) -> bool {
		!self.target.is_empty() && !self.host.is_empty() && self.target != self.host
	}
}

/// Resolved Git repository metadata exported via [`export_git_info`] / [`export_git_info_with_prefix`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitInfo {
	/// Short commit hash (12 hex characters), or `"unknown"` when built outside a Git checkout (e.g. from crates.io).
	pub hash: String,
	/// Active branch name (or `"HEAD"` / `"unknown"`).
	pub branch: String,
	/// Whether tracked files had uncommitted modifications.
	pub dirty: bool,
}

/// Exports `{prefix}PROFILE`, `{prefix}TARGET`, `{prefix}HOST`, `{prefix}OPT_LEVEL`, and `{prefix}RUSTC_VERSION`
/// via `cargo::rustc-env=` so the crate can read them at compile time with `env!(...)`.
#[allow(clippy::must_use_candidate)]
pub fn export_build_info_with_prefix(prefix: &str) -> BuildContext {
	let ctx = BuildContext::from_env();
	rustc_env(&format!("{prefix}PROFILE"), &ctx.profile);
	rustc_env(&format!("{prefix}TARGET"), &ctx.target);
	rustc_env(&format!("{prefix}HOST"), &ctx.host);
	rustc_env(&format!("{prefix}OPT_LEVEL"), &ctx.opt_level);

	let rustc_bin = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
	let rustc_ver = Command::new(rustc_bin)
		.arg("--version")
		.output()
		.ok()
		.filter(|o| o.status.success())
		.map_or_else(
			|| String::from("unknown"),
			|o| String::from_utf8_lossy(&o.stdout).trim().to_owned(),
		);
	rustc_env(&format!("{prefix}RUSTC_VERSION"), &rustc_ver);
	ctx
}

/// Exports `BUILD_PROFILE`, `BUILD_TARGET`, `BUILD_HOST`, `BUILD_OPT_LEVEL`, and `BUILD_RUSTC_VERSION`
/// via `cargo::rustc-env=`.
#[allow(clippy::must_use_candidate)]
pub fn export_build_info() -> BuildContext {
	export_build_info_with_prefix("BUILD_")
}

/// Probes Git metadata in `repo_dir` (defaulting to `CARGO_MANIFEST_DIR` or `.`), registers `cargo::rerun-if-changed=`
/// on `.git/HEAD` (and the active branch ref file when present), and exports `{prefix}GIT_HASH`,
/// `{prefix}GIT_BRANCH`, and `{prefix}GIT_DIRTY` (`"true"` / `"false"`) via `cargo::rustc-env=`.
///
/// Gracefully succeeds with `"unknown"` when built from a `.crate` tarball without a `.git` directory.
#[allow(clippy::must_use_candidate)]
pub fn export_git_info_with_prefix(repo_dir: Option<&Path>, prefix: &str) -> GitInfo {
	let fallback_dir = env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| PathBuf::from("."), PathBuf::from);
	let dir = repo_dir.unwrap_or(&fallback_dir);

	if let Some(git_dir) = resolve_git_dir(dir) {
		let head_file = git_dir.join("HEAD");
		if head_file.is_file() {
			rerun_if_changed(&head_file);
			if let Ok(head_text) = fs::read_to_string(&head_file)
				&& let Some(ref_rel) = head_text.trim().strip_prefix("ref: ")
			{
				let ref_file = git_dir.join(ref_rel.trim());
				if ref_file.is_file() {
					rerun_if_changed(&ref_file);
				}
			}
		}
	}

	let info = probe_git_info(dir);
	rustc_env(&format!("{prefix}GIT_HASH"), &info.hash);
	rustc_env(&format!("{prefix}GIT_BRANCH"), &info.branch);
	rustc_env(&format!("{prefix}GIT_DIRTY"), if info.dirty { "true" } else { "false" });
	info
}

/// Exports `BUILD_GIT_HASH`, `BUILD_GIT_BRANCH`, and `BUILD_GIT_DIRTY` via `cargo::rustc-env=` and registers
/// `cargo::rerun-if-changed=` watches on `.git/HEAD`.
#[allow(clippy::must_use_candidate)]
pub fn export_git_info() -> GitInfo {
	export_git_info_with_prefix(None, "BUILD_")
}

/// Probes Git metadata without emitting Cargo stdout directives.
#[must_use]
pub fn probe_git_info(repo_dir: &Path) -> GitInfo {
	let hash = run_git_trimmed(repo_dir, &["rev-parse", "--short=12", "HEAD"]).unwrap_or_else(|| String::from("unknown"));
	let branch = run_git_trimmed(repo_dir, &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_else(|| String::from("unknown"));
	let dirty = Command::new("git")
		.current_dir(repo_dir)
		.args(["status", "--porcelain", "--untracked-files=no"])
		.output()
		.ok()
		.filter(|o| o.status.success())
		.is_some_and(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty());

	GitInfo { hash, branch, dirty }
}

fn run_git_trimmed(repo_dir: &Path, args: &[&str]) -> Option<String> {
	let out = Command::new("git").current_dir(repo_dir).args(args).output().ok()?;
	if !out.status.success() {
		return None;
	}
	let s = String::from_utf8_lossy(&out.stdout).trim().to_owned();
	if s.is_empty() { None } else { Some(s) }
}

fn resolve_git_dir(start_dir: &Path) -> Option<PathBuf> {
	let mut cur = Some(start_dir);
	while let Some(dir) = cur {
		let dot_git = dir.join(".git");
		if dot_git.is_dir() {
			return Some(dot_git);
		}
		if dot_git.is_file()
			&& let Ok(text) = fs::read_to_string(&dot_git)
			&& let Some(gitdir) = text.trim().strip_prefix("gitdir:")
		{
			let p = Path::new(gitdir.trim());
			return Some(if p.is_absolute() { p.to_path_buf() } else { dir.join(p) });
		}
		cur = dir.parent();
	}
	None
}
