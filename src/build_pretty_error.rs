//! Error types returned by failed build-script tasks.

use std::{fmt, process::Output};

/// Boxed standard error type returned by [`crate::TaskFn`] closures.
pub type BoxedDynStdError = Box<dyn std::error::Error>;

/// Error returned when an external [`std::process::Command`] or [`crate::TaskFn`] build task fails.
#[derive(Debug)]
pub enum BuildPrettyError {
	/// External command failed to spawn or exited with a non-zero status code.
	CommandWasFailed {
		/// Human-readable task label.
		task_name: &'static str,
		/// Zero-based index of the task in the queue.
		task_index: usize,
		/// Captured process output (`stdout`, `stderr`, `status`), if the process spawned.
		output: Option<Output>,
		/// Underlying spawn / I/O error, if any.
		error_source: Option<BoxedDynStdError>,
	},

	/// Custom Rust closure task returned `Err(...)`.
	FnWasFailed {
		/// Human-readable task label.
		task_name: &'static str,
		/// Zero-based index of the task in the queue.
		task_index: usize,
		/// Any log text written into the task's output buffer before failing.
		output: String,
		/// Error returned by the closure.
		error_source: Option<BoxedDynStdError>,
	},
}

impl fmt::Display for BuildPrettyError {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			Self::CommandWasFailed {
				task_name,
				task_index,
				output,
				error_source,
			} => write!(
				f,
				"command failed: task_name={task_name:?} task_index={task_index} status={:?} error_source={error_source:?}",
				output.as_ref().map(|o| o.status)
			),
			Self::FnWasFailed {
				task_name,
				task_index,
				output,
				error_source,
			} => write!(
				f,
				"fn task failed: task_name={task_name:?} task_index={task_index} output={output:?} error_source={error_source:?}"
			),
		}
	}
}

impl std::error::Error for BuildPrettyError {
	fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
		match self {
			Self::CommandWasFailed { error_source, .. } | Self::FnWasFailed { error_source, .. } => error_source.as_deref(),
		}
	}
}

impl BuildPrettyError {
	/// Extracts combined `stdout` and `stderr` text captured before or during the failure.
	#[must_use]
	pub fn extract_output(&self) -> String {
		match self {
			Self::CommandWasFailed { output: Some(o), .. } => combine_stdout_stderr(&o.stdout, &o.stderr),
			Self::CommandWasFailed { output: None, error_source, .. } => {
				error_source.as_ref().map_or_else(String::new, ToString::to_string)
			}
			Self::FnWasFailed { output, error_source, .. } => {
				if output.is_empty() {
					error_source.as_ref().map_or_else(String::new, ToString::to_string)
				} else if let Some(err) = error_source {
					format!("{output}\n{err}")
				} else {
					output.clone()
				}
			}
		}
	}
}

pub(crate) fn combine_stdout_stderr(stdout: &[u8], stderr: &[u8]) -> String {
	let out = String::from_utf8_lossy(stdout);
	let err = String::from_utf8_lossy(stderr);
	let out_trimmed = out.trim_end_matches(['\r', '\n']);
	let err_trimmed = err.trim_end_matches(['\r', '\n']);
	match (out_trimmed.is_empty(), err_trimmed.is_empty()) {
		(true, true) => String::new(),
		(false, true) => out_trimmed.replace("\r\n", "\n"),
		(true, false) => err_trimmed.replace("\r\n", "\n"),
		(false, false) => format!("{}\n{}", out_trimmed.replace("\r\n", "\n"), err_trimmed.replace("\r\n", "\n")),
	}
}
