//! Fast, zero-heavy-dependency mini-build-system, TUI dashboard (`Kawaii` / `Box` / `Minimal`),
//! incremental `OUT_DIR` task cache, and Cargo 1.77+ (`cargo::...`) directive toolkit for Rust `build.rs` scripts.
//!
//! ## Why `build-pretty`?
//!
//! Cargo hides normal `println!` output inside `build.rs` ([rust-lang/cargo#985](https://github.com/rust-lang/cargo/issues/985))
//! unless lines use Cargo's build-script protocol (`cargo::warning=` / `cargo::error=` in Cargo 1.77+).
//! `build-pretty` turns `build.rs` into a structured, zero-bloat build pipeline featuring:
//!
//! 1. **Visual Themes ([`Theme`])**: `Theme::Kawaii` (cute emoji tree, `en` / `ja`), `Theme::Box` (Unicode TUI dashboard),
//!    and `Theme::Minimal` (CI-friendly plain text), overridable via `BUILD_PRETTY_THEME`.
//! 2. **Library-Safe `Verbosity::OnError` ([`Verbosity`])**: Stay 100% silent on green builds (`0` yellow warnings for
//!    downstream users!) and burst out the full buffered task tree + command line + logs + `💡 Hint` only if a step fails.
//! 3. **Incremental Task Caching**: `.watch("shaders/")` + `.generates(...)` hashes watched inputs via built-in 64-bit
//!    FNV-1a into `OUT_DIR/.build-pretty-cache`, skipping unchanged commands in `0ms` while auto-emitting
//!    `cargo::rerun-if-changed=`.
//! 4. **Doctor Hints & One-Line Metadata Exporters**: Attach `.hint("Install protoc...")` to external tools, inspect
//!    Cargo's environment via [`BuildContext::from_env`], and export `BUILD_GIT_HASH` / `BUILD_PROFILE` via
//!    [`export_git_info`] and [`export_build_info`].
//!
//! ## Quick Start (`build.rs`)
//!
//! ```no_run
//! use build_pretty::{CommandBuilder, Theme, build_pretty};
//!
//! fn main() {
//!     build_pretty!()
//!         .with_theme(Theme::Box)
//!         .export_git_info()
//!         .add_command(
//!             "Check rustc",
//!             CommandBuilder::new_with_arg("rustc", "--version"),
//!             |step| step.watch("build.rs").hint("Ensure rustup toolchain is installed"),
//!         )
//!         .enqueue_fn("Generate constants", |log| {
//!             log.push_str("generated 3 constants");
//!             Ok(())
//!         });
//! }
//! ```

mod cache;

use std::{
	env,
	path::{Path, PathBuf},
	process::Command,
	time::{Duration, Instant},
};

use retrieve::mod_pub_use;

use crate::cache::{compute_task_fingerprint, is_stamp_fresh, write_stamp};

#[mod_pub_use(
	build_pretty_error,
	build_type_string,
	command_builder,
	context,
	directive,
	i18n,
	task,
	task_fn,
	theme
)]
/// Emits formatted lines via Cargo 1.77+'s `cargo::warning=` build-script directive (one directive per line).
///
/// Works as a `build.rs` equivalent of `println!` whose output is visible during `cargo build`.
#[macro_export]
macro_rules! cargo_warning_ln {
	() => {
		$crate::emit_cargo_warning("")
	};
	($($tokens:tt)*) => {
		$crate::emit_cargo_warning(&::std::format!($($tokens)*))
	};
}

/// Emits formatted lines via Cargo 1.77+'s `cargo::error=` build-script directive, causing Cargo to report
/// a clean compiler-style build error.
#[macro_export]
macro_rules! cargo_error_ln {
	($($tokens:tt)*) => {
		$crate::emit_cargo_error(&::std::format!($($tokens)*))
	};
}

/// Constructs a [`BuildPretty`] runner pre-populated with the calling crate's `CARGO_PKG_NAME` and `CARGO_PKG_VERSION`.
///
/// Pass an optional locale code (`build_pretty!("ja")`) to initialize localized messages immediately.
#[macro_export]
macro_rules! build_pretty {
	() => {
		$crate::BuildPretty::new()
			.with_cargo_pkg_name(::core::env!("CARGO_PKG_NAME"))
			.with_cargo_pkg_version(::core::env!("CARGO_PKG_VERSION"))
	};
	($locale:expr) => {
		$crate::BuildPretty::new_with_locale($locale)
			.with_cargo_pkg_name(::core::env!("CARGO_PKG_NAME"))
			.with_cargo_pkg_version(::core::env!("CARGO_PKG_VERSION"))
	};
}

/// Detailed execution outcome of an individual step in [`PipelineReport`].
#[derive(Debug)]
pub enum StepOutcome {
	/// Task ran and succeeded with captured output and wall-clock duration.
	Succeeded {
		/// Human-readable task name.
		task_name: &'static str,
		/// Captured output text.
		output: String,
		/// Execution time of this step.
		elapsed: Duration,
	},
	/// Task was skipped (either via `.skip_if(...)` or an incremental `.watch(...)` fingerprint cache hit).
	Skipped {
		/// Human-readable task name.
		task_name: &'static str,
		/// Reason for skipping (for example `"cached · inputs unchanged"`).
		reason: String,
	},
	/// Task ran and failed with a [`BuildPrettyError`] (only returned when `safe_panic == false`).
	Failed {
		/// Human-readable task name.
		task_name: &'static str,
		/// Underlying error.
		error: BuildPrettyError,
		/// Execution time before failure.
		elapsed: Duration,
	},
}

/// Summary report returned by [`BuildPretty::invoke_report`].
#[derive(Debug)]
pub struct PipelineReport {
	/// Per-step outcomes in execution order.
	pub steps: Vec<StepOutcome>,
	/// Number of steps that ran and succeeded.
	pub succeeded_count: usize,
	/// Number of steps skipped via cache or `.skip_if(...)`.
	pub skipped_count: usize,
	/// Number of steps that failed (`0` unless `safe_panic == false`).
	pub failed_count: usize,
	/// Total wall-clock duration of the pipeline.
	pub total_elapsed: Duration,
}

type LogSink = Box<dyn FnMut(SinkKind, &str)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SinkKind {
	Warning,
	Error,
}

/// Ordered task runner, incremental cacher, and Cargo 1.77+ TUI dashboard formatter for `build.rs`.
///
/// If queued tasks have not yet been executed via [`BuildPretty::invoke`] or [`BuildPretty::invoke_report`] when
/// a `BuildPretty` value is dropped, `Drop` runs the pipeline automatically (unless the thread is already unwinding).
#[allow(clippy::struct_excessive_bools)]
pub struct BuildPretty {
	/// Queued `(task_name, task)` pairs executed in order by [`BuildPretty::invoke`].
	pub tasks: Vec<(&'static str, Task)>,

	/// If `true` (default), panics immediately (after flushing logs, doctor hints, and `cargo::error=`) when a task fails.
	/// If `false`, continues running all remaining tasks and returns every `Result`.
	pub safe_panic: bool,

	/// If `true` (default), emits a `cargo::error=` directive when a task fails under `safe_panic = true`.
	pub emit_cargo_error_on_failure: bool,

	/// Active visual theme (overridable at build time via `BUILD_PRETTY_THEME=kawaii|box|minimal`).
	pub theme: Theme,

	/// Output buffering mode (overridable via `BUILD_PRETTY_VERBOSE=1` or `BUILD_PRETTY_QUIET=1`).
	pub verbosity: Verbosity,

	/// Optional directory for incremental task `.stamp` files (defaults to Cargo's `OUT_DIR` when unset).
	pub cache_dir: Option<PathBuf>,

	/// Replacement value for `{cargo_pkg_name}` in message templates (set automatically by [`build_pretty!`]).
	pub cargo_pkg_name: Option<&'static str>,

	/// Replacement value for `{cargo_pkg_version}` in message templates (set automatically by [`build_pretty!`]).
	pub cargo_pkg_version: Option<&'static str>,

	/// Notice explaining why Cargo displays build-script messages as `warning:` (`Theme::Kawaii`). Set to `None` to suppress.
	pub message_warning_notice: Option<String>,
	/// Banner emitted before running the first task (`Theme::Kawaii`). Set to `None` to suppress.
	pub message_process_begin: Option<String>,
	/// Banner emitted after all tasks finish (`Theme::Kawaii`). Set to `None` to suppress.
	pub message_process_end: Option<String>,
	/// Header emitted when each task starts (`Theme::Kawaii`). Set to `None` to suppress.
	pub message_task_begin: Option<String>,
	/// Line template emitted for each non-empty line of a task's output (`Theme::Kawaii`). Set to `None` to suppress.
	pub message_task_body: Option<String>,
	/// Footer emitted when a task succeeds (`Theme::Kawaii`). Set to `None` to suppress.
	pub message_task_succeeded: Option<String>,
	/// Footer emitted when a task is skipped (`Theme::Kawaii`). Set to `None` to suppress.
	pub message_task_skipped: Option<String>,
	/// Header emitted when a task fails (`Theme::Kawaii`). Set to `None` to suppress.
	pub message_task_error: Option<String>,
	/// Explanatory notice emitted when a task fails (`Theme::Kawaii`). Set to `None` to suppress.
	pub message_task_error_notice: Option<String>,
	/// Final failure summary emitted on `safe_panic`. Set to `None` to suppress.
	pub message_safe_panic: Option<String>,

	sink: Option<LogSink>,
}

impl std::fmt::Debug for BuildPretty {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.debug_struct("BuildPretty")
			.field("tasks", &self.tasks)
			.field("safe_panic", &self.safe_panic)
			.field("theme", &self.theme)
			.field("verbosity", &self.verbosity)
			.field("cargo_pkg_name", &self.cargo_pkg_name)
			.field("cargo_pkg_version", &self.cargo_pkg_version)
			.finish_non_exhaustive()
	}
}

impl Default for BuildPretty {
	fn default() -> Self {
		Self::new()
	}
}

impl BuildPretty {
	/// Creates a new [`BuildPretty`] runner initialized with the current default locale (`"en"` unless changed via [`set_locale`]).
	#[must_use]
	pub fn new() -> Self {
		Self::from_messages(LocaleMessages::default())
	}

	/// Sets the global default locale to `locale` (e.g. `"en"` or `"ja-JP"`) and creates a new [`BuildPretty`] runner.
	#[must_use]
	pub fn new_with_locale(locale: &str) -> Self {
		set_locale(locale);
		Self::from_messages(LocaleMessages::for_locale(locale))
	}

	/// Creates a [`BuildPretty`] runner from an explicit [`LocaleMessages`] catalog without mutating global locale state.
	#[must_use]
	pub fn from_messages(msgs: LocaleMessages) -> Self {
		Self {
			tasks: Vec::new(),
			safe_panic: true,
			emit_cargo_error_on_failure: true,
			theme: Theme::Kawaii,
			verbosity: Verbosity::Always,
			cache_dir: None,
			cargo_pkg_name: None,
			cargo_pkg_version: None,
			message_warning_notice: Some(msgs.warning_notice),
			message_process_begin: Some(msgs.process_begin),
			message_process_end: Some(msgs.process_end),
			message_task_begin: Some(msgs.task_begin),
			message_task_body: Some(msgs.task_body),
			message_task_succeeded: Some(msgs.task_succeeded),
			message_task_skipped: Some(msgs.task_skipped),
			message_task_error: Some(msgs.task_error),
			message_task_error_notice: Some(msgs.task_error_notice),
			message_safe_panic: Some(msgs.safe_panic),
			sink: None,
		}
	}

	/// Selects the visual dashboard theme ([`Theme::Kawaii`], [`Theme::Box`], or [`Theme::Minimal`]).
	#[must_use]
	pub fn with_theme(mut self, theme: Theme) -> Self {
		self.theme = theme;
		self
	}

	/// Configures output buffering ([`Verbosity::Always`], [`Verbosity::OnError`], or [`Verbosity::Silent`]).
	#[must_use]
	pub fn with_verbosity(mut self, verbosity: Verbosity) -> Self {
		self.verbosity = verbosity;
		self
	}

	/// Shorthand for `.with_verbosity(Verbosity::OnError)`: stays silent when all tasks succeed, and dumps the
	/// entire pretty task tree + command line + doctor hint only if a step fails.
	#[must_use]
	pub fn quiet_unless_error(mut self) -> Self {
		self.verbosity = Verbosity::OnError;
		self
	}

	/// Overrides the directory used to store incremental `.watch(...)` cache stamps (defaults to Cargo's `OUT_DIR`).
	#[must_use]
	pub fn with_cache_dir(mut self, dir: impl AsRef<Path>) -> Self {
		self.cache_dir = Some(dir.as_ref().to_path_buf());
		self
	}

	/// Switches message templates on this instance to `locale` (`"en"`, `"ja"`, `"ja-JP"`, or a custom registered locale).
	#[must_use]
	pub fn with_locale(self, locale: &str) -> Self {
		self.with_messages(LocaleMessages::for_locale(locale))
	}

	/// Applies all message templates from `msgs` to this instance.
	#[must_use]
	pub fn with_messages(mut self, msgs: LocaleMessages) -> Self {
		self.message_warning_notice = Some(msgs.warning_notice);
		self.message_process_begin = Some(msgs.process_begin);
		self.message_process_end = Some(msgs.process_end);
		self.message_task_begin = Some(msgs.task_begin);
		self.message_task_body = Some(msgs.task_body);
		self.message_task_succeeded = Some(msgs.task_succeeded);
		self.message_task_skipped = Some(msgs.task_skipped);
		self.message_task_error = Some(msgs.task_error);
		self.message_task_error_notice = Some(msgs.task_error_notice);
		self.message_safe_panic = Some(msgs.safe_panic);
		self
	}

	/// Sets `{cargo_pkg_name}`.
	#[must_use]
	pub fn with_cargo_pkg_name(mut self, v: &'static str) -> Self {
		self.cargo_pkg_name = Some(v);
		self
	}

	/// Sets `{cargo_pkg_version}`.
	#[must_use]
	pub fn with_cargo_pkg_version(mut self, v: &'static str) -> Self {
		self.cargo_pkg_version = Some(v);
		self
	}

	/// Configures `safe_panic` (`true` = stop and panic on first failed task; `false` = run all tasks and collect results).
	#[must_use]
	pub fn with_safe_panic(mut self, safe_panic: bool) -> Self {
		self.safe_panic = safe_panic;
		self
	}

	/// Hides the introductory `warning` explanation notice banner under `Theme::Kawaii`.
	#[must_use]
	pub fn without_warning_notice(mut self) -> Self {
		self.message_warning_notice = None;
		self
	}

	/// Emits `cargo::rerun-if-changed=<path>` immediately and returns `self` for chaining.
	#[must_use]
	pub fn with_rerun_if_changed(self, path: impl AsRef<Path>) -> Self {
		rerun_if_changed(path);
		self
	}

	/// Emits `cargo::rerun-if-env-changed=<var>` immediately and returns `self` for chaining.
	#[must_use]
	pub fn with_rerun_if_env_changed(self, var: &str) -> Self {
		rerun_if_env_changed(var);
		self
	}

	/// Exports `BUILD_GIT_HASH`, `BUILD_GIT_BRANCH`, and `BUILD_GIT_DIRTY` via `cargo::rustc-env=` (plus `.git/HEAD`
	/// rerun watch) and returns `self` for fluent chaining.
	#[must_use]
	pub fn export_git_info(self) -> Self {
		let _ = context::export_git_info();
		self
	}

	/// Exports `BUILD_PROFILE`, `BUILD_TARGET`, `BUILD_HOST`, `BUILD_OPT_LEVEL`, and `BUILD_RUSTC_VERSION` via
	/// `cargo::rustc-env=` and returns `self` for fluent chaining.
	#[must_use]
	pub fn export_build_info(self) -> Self {
		let _ = context::export_build_info();
		self
	}

	/// Redirects emitted warning/error lines to a custom callback instead of `STDOUT` (`cargo::warning=` / `cargo::error=`),
	/// primarily useful for testing or custom log routing.
	#[must_use]
	pub fn with_custom_output_sink<F>(mut self, mut sink: F) -> Self
	where
		F: FnMut(bool, &str) + 'static,
	{
		self.sink = Some(Box::new(move |kind, line| sink(kind == SinkKind::Error, line)));
		self
	}

	/// Enqueues a [`Command`] or [`CommandBuilder`] without requiring `.into()`.
	pub fn enqueue_command(&mut self, task_name: &'static str, command: impl Into<Command>) -> &mut Self {
		self.tasks.push((task_name, Task::Command(command.into())));
		self
	}

	/// Enqueues a [`Command`] or [`CommandBuilder`] with per-step caching / conditional / doctor-hint options
	/// (`.watch(...)`, `.generates(...)`, `.skip_if(...)`, `.hint(...)`, `.echo_cmd(...)`).
	pub fn add_command<C, F>(&mut self, task_name: &'static str, command: C, configure_fn: F) -> &mut Self
	where
		C: Into<Command>,
		F: FnOnce(TaskConfig) -> TaskConfig,
	{
		self.tasks.push((task_name, Task::Command(command.into()).configure(configure_fn)));
		self
	}

	/// Enqueues a Rust closure directly without requiring `Box::new(...)`.
	pub fn enqueue_fn<F>(&mut self, task_name: &'static str, fun: F) -> &mut Self
	where
		F: FnMut(&mut String) -> Result<(), BoxedDynStdError> + 'static,
	{
		self.tasks.push((task_name, Task::Fn(Box::new(fun))));
		self
	}

	/// Enqueues a Rust closure with per-step caching / conditional / doctor-hint options
	/// (`.watch(...)`, `.generates(...)`, `.skip_if(...)`, `.hint(...)`).
	pub fn add_fn<F, C>(&mut self, task_name: &'static str, fun: F, configure_fn: C) -> &mut Self
	where
		F: FnMut(&mut String) -> Result<(), BoxedDynStdError> + 'static,
		C: FnOnce(TaskConfig) -> TaskConfig,
	{
		self.tasks.push((task_name, Task::Fn(Box::new(fun)).configure(configure_fn)));
		self
	}

	/// Legacy `v1.0`-compatible method: enqueues a [`std::process::Command`].
	pub fn enque_command(&mut self, task_name: &'static str, command: Command) -> &mut Self {
		self.tasks.push((task_name, Task::from(command)));
		self
	}

	/// Legacy `v1.0`-compatible method: enqueues multiple `(task_name, Command)` pairs.
	pub fn enque_commands(&mut self, task_name_and_commands: Vec<(&'static str, Command)>) -> &mut Self {
		for (task_name, command) in task_name_and_commands {
			self.tasks.push((task_name, Task::from(command)));
		}
		self
	}

	/// Legacy `v1.0`-compatible method: enqueues a boxed [`TaskFn`].
	pub fn enque_fn(&mut self, task_name: &'static str, fun: TaskFn) -> &mut Self {
		self.tasks.push((task_name, Task::from(fun)));
		self
	}

	/// Legacy `v1.0`-compatible method: enqueues multiple `(task_name, TaskFn)` pairs.
	pub fn enque_fns(&mut self, task_name_and_funs: Vec<(&'static str, TaskFn)>) -> &mut Self {
		for (task_name, fun) in task_name_and_funs {
			self.tasks.push((task_name, Task::from(fun)));
		}
		self
	}

	/// Executes all queued tasks and returns `Vec<Result<String, BuildPrettyError>>` (`v1.0`-compatible signature;
	/// skipped/cached tasks return `Ok(String::new())`).
	///
	/// # Panics
	///
	/// Panics if a task fails **and** `self.safe_panic` is `true` (default).
	pub fn invoke(&mut self) -> Vec<Result<String, BuildPrettyError>> {
		self.invoke_report()
			.steps
			.into_iter()
			.map(|step| match step {
				StepOutcome::Succeeded { output, .. } => Ok(output),
				StepOutcome::Skipped { .. } => Ok(String::new()),
				StepOutcome::Failed { error, .. } => Err(error),
			})
			.collect()
	}

	/// Executes all queued tasks and returns a detailed [`PipelineReport`] including succeeded, skipped (cached),
	/// and failed step counts plus durations.
	///
	/// # Panics
	///
	/// Panics if a task fails **and** `self.safe_panic` is `true` (default).
	#[allow(clippy::too_many_lines)]
	pub fn invoke_report(&mut self) -> PipelineReport {
		let pipeline_start = Instant::now();
		let queued = std::mem::take(&mut self.tasks);
		let total_count = queued.len();
		let total_tasks_string = total_count.to_string();

		let active_theme = Theme::resolve_with_env(self.theme);
		let active_verbosity = Verbosity::resolve_with_env(self.verbosity);
		let resolved_cache_dir = self.cache_dir.clone().or_else(|| env::var_os("OUT_DIR").map(PathBuf::from));

		let pkg_name = self.cargo_pkg_name.unwrap_or("build.rs");
		let pkg_ver = self.cargo_pkg_version.unwrap_or("0.0.0");
		let build_type = detect_build_profile();
		let target_triple = env::var("TARGET").unwrap_or_default();

		let mut emitter = OutputBuffer::new(active_verbosity);
		let ctx_base = TemplateContext {
			cargo_pkg_name: self.cargo_pkg_name.unwrap_or_default(),
			cargo_pkg_version: self.cargo_pkg_version.unwrap_or_default(),
			build_type: &build_type,
			total_tasks: &total_tasks_string,
			task_name: "",
			task_index: "",
			task_message: "",
			elapsed: "",
			skip_reason: "",
		};

		// Emit pipeline header
		match active_theme {
			Theme::Kawaii => {
				if let Some(tpl) = &self.message_process_begin {
					emitter.warn(self.sink.as_mut(), &resolve_message_template(tpl, &ctx_base));
				}
				if let Some(tpl) = &self.message_warning_notice {
					emitter.warn(self.sink.as_mut(), &resolve_message_template(tpl, &ctx_base));
				}
			}
			Theme::Box => {
				let target_part = if target_triple.is_empty() {
					String::new()
				} else {
					format!(" / {target_triple}")
				};
				emitter.warn(
					self.sink.as_mut(),
					&format!("╭── build-pretty :: {pkg_name} v{pkg_ver} [{build_type}{target_part}] ──╮"),
				);
			}
			Theme::Minimal => {
				emitter.warn(self.sink.as_mut(), &format!("[build-pretty] {pkg_name} v{pkg_ver} ({build_type})"));
			}
		}

		let mut steps = Vec::with_capacity(total_count);
		let mut succeeded_count = 0_usize;
		let mut skipped_count = 0_usize;
		let mut failed_count = 0_usize;

		for (zero_idx, (task_name, mut task)) in queued.into_iter().enumerate() {
			let task_number = (zero_idx + 1).to_string();
			let cfg_clone = task.config().cloned();
			let cmd_preview = task.command_preview();

			// Register Cargo `rerun-if-changed` watches when running without a custom test sink
			if let Some(cfg) = &cfg_clone
				&& cfg.emit_rerun_if_changed
				&& self.sink.is_none()
			{
				for watch_path in &cfg.watch_paths {
					rerun_if_changed(watch_path);
				}
			}

			// Determine skip reason (explicit `skip_if` or incremental `OUT_DIR` cache hit)
			let mut computed_fingerprint: Option<(PathBuf, String)> = None;
			let skip_reason: Option<String> = if let Some(cfg) = &cfg_clone {
				if let Some((true, reason)) = &cfg.skip_if {
					Some(reason.clone())
				} else if !cfg.watch_paths.is_empty()
					&& let Some(cache_root) = &resolved_cache_dir
				{
					let salt = format!("{task_name}\0{}", cmd_preview.as_deref().unwrap_or("fn"));
					if let Some(fp) = compute_task_fingerprint(&salt, &cfg.watch_paths) {
						if is_stamp_fresh(cache_root, zero_idx, task_name, &fp, &cfg.generated_paths) {
							Some(String::from("cached · inputs unchanged"))
						} else {
							computed_fingerprint = Some((cache_root.clone(), fp));
							None
						}
					} else {
						None
					}
				} else {
					None
				}
			} else {
				None
			};

			let task_ctx = TemplateContext {
				task_name,
				task_index: &task_number,
				..ctx_base
			};

			if let Some(reason) = skip_reason {
				skipped_count += 1;
				let skip_ctx = TemplateContext {
					skip_reason: &reason,
					..task_ctx
				};
				match active_theme {
					Theme::Kawaii => {
						if let Some(tpl) = &self.message_task_begin {
							emitter.warn(self.sink.as_mut(), &resolve_message_template(tpl, &skip_ctx));
						}
						if let Some(tpl) = &self.message_task_skipped {
							emitter.warn(self.sink.as_mut(), &resolve_message_template(tpl, &skip_ctx));
						}
					}
					Theme::Box => {
						emitter.warn(
							self.sink.as_mut(),
							&format!("│ [{task_number}/{total_tasks_string}] ⏭ {task_name} ({reason})"),
						);
					}
					Theme::Minimal => {
						emitter.warn(
							self.sink.as_mut(),
							&format!("  [{task_number}/{total_tasks_string}] {task_name} ... skipped ({reason})"),
						);
					}
				}
				steps.push(StepOutcome::Skipped { task_name, reason });
				continue;
			}

			// Emit task start for multi-line themes (`Kawaii` and `Box`)
			match active_theme {
				Theme::Kawaii => {
					if let Some(tpl) = &self.message_task_begin {
						emitter.warn(self.sink.as_mut(), &resolve_message_template(tpl, &task_ctx));
					}
					if cfg_clone.as_ref().is_some_and(|c| c.echo_command)
						&& let Some(cmd_str) = &cmd_preview
					{
						emitter.warn(self.sink.as_mut(), &format!(" │  $ {cmd_str}"));
					}
				}
				Theme::Box => {
					emitter.warn(self.sink.as_mut(), &format!("│ [{task_number}/{total_tasks_string}] ▶ {task_name}"));
					if cfg_clone.as_ref().is_some_and(|c| c.echo_command)
						&& let Some(cmd_str) = &cmd_preview
					{
						emitter.warn(self.sink.as_mut(), &format!("│   $ {cmd_str}"));
					}
				}
				Theme::Minimal => {}
			}

			let started = Instant::now();
			let res = task.invoke(task_name, zero_idx);
			let elapsed = started.elapsed();
			let elapsed_str = format_elapsed(elapsed);
			let done_ctx = TemplateContext {
				elapsed: &elapsed_str,
				..task_ctx
			};

			match res {
				Ok(output) => {
					succeeded_count += 1;
					if let Some((cache_root, fp)) = computed_fingerprint {
						write_stamp(&cache_root, zero_idx, task_name, &fp);
					}

					match active_theme {
						Theme::Kawaii => {
							if let Some(body_tpl) = &self.message_task_body {
								for line in output.lines().filter(|l| !l.is_empty()) {
									let line_ctx = TemplateContext {
										task_message: line,
										..done_ctx
									};
									emitter.warn(self.sink.as_mut(), &resolve_message_template(body_tpl, &line_ctx));
								}
							}
							if let Some(tpl) = &self.message_task_succeeded {
								emitter.warn(self.sink.as_mut(), &resolve_message_template(tpl, &done_ctx));
							}
						}
						Theme::Box => {
							for line in output.lines().filter(|l| !l.is_empty()) {
								emitter.warn(self.sink.as_mut(), &format!("│   ┆ {line}"));
							}
							emitter.warn(self.sink.as_mut(), &format!("│   ✔ {elapsed_str}"));
						}
						Theme::Minimal => {
							emitter.warn(
								self.sink.as_mut(),
								&format!("  [{task_number}/{total_tasks_string}] {task_name} ... ok ({elapsed_str})"),
							);
							if cfg_clone.as_ref().is_some_and(|c| c.echo_command)
								&& let Some(cmd_str) = &cmd_preview
							{
								emitter.warn(self.sink.as_mut(), &format!("    $ {cmd_str}"));
							}
							for line in output.lines().filter(|l| !l.is_empty()) {
								emitter.warn(self.sink.as_mut(), &format!("    | {line}"));
							}
						}
					}

					steps.push(StepOutcome::Succeeded {
						task_name,
						output,
						elapsed,
					});
				}
				Err(err) => {
					failed_count += 1;
					// Flush buffered output immediately on error when running under `Verbosity::OnError`!
					emitter.promote_on_error(self.sink.as_mut());

					let err_output = err.extract_output();
					let hint = cfg_clone.as_ref().and_then(|c| c.error_hint.as_deref());
					let already_echoed = cfg_clone.as_ref().is_some_and(|c| c.echo_command);

					match active_theme {
						Theme::Kawaii => {
							if !already_echoed && let Some(cmd_str) = &cmd_preview {
								emitter.warn(self.sink.as_mut(), &format!(" │  $ {cmd_str}"));
							}
							if let Some(body_tpl) = &self.message_task_body {
								for line in err_output.lines().filter(|l| !l.is_empty()) {
									let line_ctx = TemplateContext {
										task_message: line,
										..done_ctx
									};
									emitter.warn(self.sink.as_mut(), &resolve_message_template(body_tpl, &line_ctx));
								}
							}
							if let Some(tpl) = &self.message_task_error {
								emitter.warn(self.sink.as_mut(), &resolve_message_template(tpl, &done_ctx));
							}
							if let Some(hint_msg) = hint {
								emitter.warn(self.sink.as_mut(), &format!(" ├─ 💡 Hint: {hint_msg}"));
							}
							if let Some(tpl) = &self.message_task_error_notice {
								emitter.warn(self.sink.as_mut(), &resolve_message_template(tpl, &done_ctx));
							}
						}
						Theme::Box => {
							if !already_echoed && let Some(cmd_str) = &cmd_preview {
								emitter.warn(self.sink.as_mut(), &format!("│   $ {cmd_str}"));
							}
							for line in err_output.lines().filter(|l| !l.is_empty()) {
								emitter.warn(self.sink.as_mut(), &format!("│   ┆ {line}"));
							}
							emitter.warn(self.sink.as_mut(), &format!("│   ✖ failed ({elapsed_str})"));
							if let Some(hint_msg) = hint {
								emitter.warn(self.sink.as_mut(), &format!("│   💡 Hint: {hint_msg}"));
							}
						}
						Theme::Minimal => {
							emitter.warn(
								self.sink.as_mut(),
								&format!("  [{task_number}/{total_tasks_string}] {task_name} ... FAILED ({elapsed_str})"),
							);
							if let Some(cmd_str) = &cmd_preview {
								emitter.warn(self.sink.as_mut(), &format!("    $ {cmd_str}"));
							}
							for line in err_output.lines().filter(|l| !l.is_empty()) {
								emitter.warn(self.sink.as_mut(), &format!("    | {line}"));
							}
							if let Some(hint_msg) = hint {
								emitter.warn(self.sink.as_mut(), &format!("    hint: {hint_msg}"));
							}
						}
					}

					if self.safe_panic {
						let base_panic = self
							.message_safe_panic
							.as_deref()
							.map_or_else(|| err.to_string(), |tpl| resolve_message_template(tpl, &done_ctx));
						let full_panic = match hint {
							Some(hint_msg) => format!("{base_panic} (Hint: {hint_msg})"),
							None => base_panic,
						};
						if active_theme == Theme::Box {
							emitter.warn(self.sink.as_mut(), "╰── ✖ build aborted ──╯");
						}
						if self.emit_cargo_error_on_failure {
							emit_line(self.sink.as_mut(), SinkKind::Error, &full_panic);
						}
						panic!("{full_panic}");
					}

					steps.push(StepOutcome::Failed {
						task_name,
						error: err,
						elapsed,
					});
				}
			}
		}

		let total_elapsed = pipeline_start.elapsed();
		let total_elapsed_str = format_elapsed(total_elapsed);

		match active_theme {
			Theme::Kawaii => {
				if let Some(tpl) = &self.message_process_end {
					emitter.warn(self.sink.as_mut(), &resolve_message_template(tpl, &ctx_base));
				}
			}
			Theme::Box => {
				let icon = if failed_count == 0 { "✔" } else { "✖" };
				let summary = format_counts_summary(succeeded_count, skipped_count, failed_count);
				emitter.warn(self.sink.as_mut(), &format!("╰── {icon} {summary} (total {total_elapsed_str}) ──╯"));
			}
			Theme::Minimal => {
				let summary = format_counts_summary(succeeded_count, skipped_count, failed_count);
				emitter.warn(self.sink.as_mut(), &format!("[build-pretty] {summary} ({total_elapsed_str})"));
			}
		}

		PipelineReport {
			steps,
			succeeded_count,
			skipped_count,
			failed_count,
			total_elapsed,
		}
	}
}

impl Drop for BuildPretty {
	fn drop(&mut self) {
		if !self.tasks.is_empty() && !std::thread::panicking() {
			let _ = self.invoke_report();
		}
	}
}

struct OutputBuffer {
	mode: Verbosity,
	flushed: bool,
	buffer: Vec<String>,
}

impl OutputBuffer {
	const fn new(mode: Verbosity) -> Self {
		Self {
			mode,
			flushed: matches!(mode, Verbosity::Always),
			buffer: Vec::new(),
		}
	}

	fn warn(&mut self, sink: Option<&mut LogSink>, message: &str) {
		match self.mode {
			Verbosity::Silent => {}
			Verbosity::Always => emit_line(sink, SinkKind::Warning, message),
			Verbosity::OnError => {
				if self.flushed {
					emit_line(sink, SinkKind::Warning, message);
				} else {
					for line in message.lines() {
						self.buffer.push(line.to_owned());
					}
				}
			}
		}
	}

	fn promote_on_error(&mut self, mut sink: Option<&mut LogSink>) {
		if self.mode == Verbosity::OnError && !self.flushed {
			self.flushed = true;
			let pending = std::mem::take(&mut self.buffer);
			for line in pending {
				if let Some(s) = sink.as_deref_mut() {
					s(SinkKind::Warning, &line);
				} else {
					emit_cargo_warning(&line);
				}
			}
		}
	}
}

fn emit_line(sink: Option<&mut LogSink>, kind: SinkKind, message: &str) {
	if let Some(s) = sink {
		for line in message.lines() {
			s(kind, line);
		}
		return;
	}
	match kind {
		SinkKind::Warning => emit_cargo_warning(message),
		SinkKind::Error => emit_cargo_error(message),
	}
}

fn format_counts_summary(succeeded: usize, skipped: usize, failed: usize) -> String {
	let mut parts = vec![format!("{succeeded} succeeded")];
	if skipped > 0 {
		parts.push(format!("{skipped} skipped"));
	}
	if failed > 0 {
		parts.push(format!("{failed} failed"));
	}
	parts.join(", ")
}

#[derive(Clone, Copy)]
struct TemplateContext<'a> {
	cargo_pkg_name: &'a str,
	cargo_pkg_version: &'a str,
	build_type: &'a str,
	total_tasks: &'a str,
	task_name: &'a str,
	task_index: &'a str,
	task_message: &'a str,
	elapsed: &'a str,
	skip_reason: &'a str,
}

fn resolve_message_template(template: &str, ctx: &TemplateContext<'_>) -> String {
	template
		.replace("{cargo_pkg_name}", ctx.cargo_pkg_name)
		.replace("{cargo_pkg_version}", ctx.cargo_pkg_version)
		.replace("{build_type}", ctx.build_type)
		.replace("{task_name}", ctx.task_name)
		.replace("{task_index}", ctx.task_index)
		.replace("{total_tasks}", ctx.total_tasks)
		.replace("{task_message}", ctx.task_message)
		.replace("{elapsed}", ctx.elapsed)
		.replace("{skip_reason}", ctx.skip_reason)
}

fn format_elapsed(d: Duration) -> String {
	let ms = d.as_millis();
	if ms < 1_000 {
		format!("{ms}ms")
	} else {
		format!("{:.2}s", d.as_secs_f64())
	}
}
