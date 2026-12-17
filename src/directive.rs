//! Cargo 1.77+ (`cargo::...`) build-script instruction emitters.

use std::path::Path;

/// Emits one `cargo::warning=<line>` directive per line in `message` so multi-line strings
/// are never truncated by Cargo's line-oriented build-script protocol.
pub fn emit_cargo_warning(message: &str) {
	if message.is_empty() {
		println!("cargo::warning=");
		return;
	}
	for line in message.lines() {
		println!("cargo::warning={line}");
	}
}

/// Emits one `cargo::error=<line>` directive per line in `message` (Cargo 1.77+), causing Cargo
/// to fail the build cleanly with a native compiler-style `error:` diagnostic.
pub fn emit_cargo_error(message: &str) {
	if message.is_empty() {
		println!("cargo::error=build script failed");
		return;
	}
	for line in message.lines() {
		println!("cargo::error={line}");
	}
}

/// Instructs Cargo to re-run `build.rs` when the file or directory at `path` changes (`cargo::rerun-if-changed=`).
pub fn rerun_if_changed(path: impl AsRef<Path>) {
	println!("cargo::rerun-if-changed={}", path.as_ref().display());
}

/// Instructs Cargo to re-run `build.rs` when environment variable `var` changes (`cargo::rerun-if-env-changed=`).
pub fn rerun_if_env_changed(var: &str) {
	println!("cargo::rerun-if-env-changed={var}");
}

/// Enables a compile-time `#[cfg(...)]` flag for the crate being built (`cargo::rustc-cfg=`).
pub fn rustc_cfg(cfg: &str) {
	println!("cargo::rustc-cfg={cfg}");
}

/// Registers an expected custom `#[cfg(...)]` configuration for Cargo 1.80+ / Rust 2024 check-cfg
/// validation (`cargo::rustc-check-cfg=`).
///
/// Example: `rustc_check_cfg("cfg(has_custom_backend, values(\"none\", \"fast\"))");`
pub fn rustc_check_cfg(check_cfg: &str) {
	println!("cargo::rustc-check-cfg={check_cfg}");
}

/// Passes an environment variable visible via `env!(...)` during crate compilation (`cargo::rustc-env=`).
pub fn rustc_env(key: &str, value: &str) {
	println!("cargo::rustc-env={key}={value}");
}

/// Instructs `rustc` to link native library `lib` (`cargo::rustc-link-lib=`).
pub fn rustc_link_lib(lib: &str) {
	println!("cargo::rustc-link-lib={lib}");
}

/// Adds a library search directory for `rustc` (`cargo::rustc-link-search=`).
pub fn rustc_link_search(path: impl AsRef<Path>) {
	println!("cargo::rustc-link-search={}", path.as_ref().display());
}
