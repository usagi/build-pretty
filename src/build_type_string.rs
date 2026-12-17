//! Build profile detection (`PROFILE` environment variable set by Cargo for `build.rs`, with compile-time fallback).

/// Compile-time profile fallback of `build-pretty` itself (`"debug"` or `"release"`).
///
/// Inside `build.rs`, prefer [`detect_build_profile`] which reads Cargo's runtime `PROFILE` environment variable
/// for the target crate actually being compiled.
#[cfg(debug_assertions)]
pub const BUILD_TYPE_STRING: &str = "debug";
/// Compile-time profile fallback of `build-pretty` itself (`"debug"` or `"release"`).
#[cfg(not(debug_assertions))]
pub const BUILD_TYPE_STRING: &str = "release";

/// Returns the active Cargo target profile (`std::env::var("PROFILE")`, e.g. `"debug"`, `"release"`, or a custom
/// profile name), falling back to [`BUILD_TYPE_STRING`] when run outside Cargo.
#[must_use]
pub fn detect_build_profile() -> String {
	std::env::var("PROFILE")
		.ok()
		.filter(|s| !s.trim().is_empty())
		.unwrap_or_else(|| String::from(BUILD_TYPE_STRING))
}
