//! Visual dashboard themes ([`Theme`]) and smart output buffering modes ([`Verbosity`]).

use std::{env, fmt, str::FromStr};

/// Visual rendering theme for `build-pretty` logs emitted through `cargo::warning=`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Theme {
	/// Cute expressive emoji theme (`🚧`, `➕`, `💚`, `⏭`, `🚨`, `💡`) with localized `en` / `ja` text
	/// and honors custom `BuildPretty::message_*` template overrides.
	#[default]
	Kawaii,
	/// Crisp Unicode box-drawing TUI dashboard (`╭── ... ──╮`, `│ [1/3] ▶ ...`, `╰── ✔ ... ──╯`).
	Box,
	/// Clean, emoji-free minimal text output ideal for CI logs (`[1/3] Task ... ok (12ms)`).
	Minimal,
}

impl Theme {
	/// Resolves `BUILD_PRETTY_THEME` environment variable if set, falling back to `fallback`.
	#[must_use]
	pub fn resolve_with_env(fallback: Self) -> Self {
		env::var("BUILD_PRETTY_THEME")
			.ok()
			.and_then(|v| v.parse::<Self>().ok())
			.unwrap_or(fallback)
	}

	/// Canonical lowercase identifier (`"kawaii"`, `"box"`, `"minimal"`).
	#[must_use]
	pub const fn as_str(self) -> &'static str {
		match self {
			Self::Kawaii => "kawaii",
			Self::Box => "box",
			Self::Minimal => "minimal",
		}
	}
}

impl fmt::Display for Theme {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(self.as_str())
	}
}

impl FromStr for Theme {
	type Err = String;

	fn from_str(s: &str) -> Result<Self, Self::Err> {
		match s.trim().to_ascii_lowercase().as_str() {
			"kawaii" | "emoji" | "cute" | "default" => Ok(Self::Kawaii),
			"box" | "tui" | "dashboard" => Ok(Self::Box),
			"minimal" | "ci" | "plain" => Ok(Self::Minimal),
			other => Err(format!("unknown theme `{other}` (expected kawaii, box, or minimal)")),
		}
	}
}

/// Controls when `cargo::warning=` dashboard lines are flushed to Cargo.
///
/// Overridable at build time via environment variables:
/// - `BUILD_PRETTY_VERBOSE=1` forces [`Verbosity::Always`].
/// - `BUILD_PRETTY_QUIET=1` switches [`Verbosity::Always`] to [`Verbosity::OnError`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Verbosity {
	/// Emit the full build dashboard on every `build.rs` run (ideal for applications and workspaces).
	#[default]
	Always,
	/// Stay completely silent (`0` `cargo::warning=` lines) when all tasks succeed, and burst out the full
	/// buffered task tree, command lines, captured logs, and `💡 Hint` diagnostics only if a task fails!
	/// Ideal for library crates published to crates.io.
	OnError,
	/// Suppress all `cargo::warning=` lines even on failure (still emits `cargo::error=` if `safe_panic` is active).
	Silent,
}

impl Verbosity {
	/// Applies `BUILD_PRETTY_VERBOSE` / `BUILD_PRETTY_QUIET` environment overrides on top of `configured`.
	#[must_use]
	pub fn resolve_with_env(configured: Self) -> Self {
		if env_flag_truthy("BUILD_PRETTY_VERBOSE") {
			return Self::Always;
		}
		if env_flag_truthy("BUILD_PRETTY_QUIET") && configured == Self::Always {
			return Self::OnError;
		}
		configured
	}
}

fn env_flag_truthy(name: &str) -> bool {
	env::var(name).is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
}
