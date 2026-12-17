//! Ergonomic fluent builder around [`std::process::Command`].

use std::{
	ffi::OsStr,
	path::Path,
	process::Command,
};

/// Fluent wrapper around [`std::process::Command`] for concise task registration in `build.rs`.
#[derive(Debug)]
pub struct CommandBuilder {
	c: Command,
}

impl CommandBuilder {
	/// Creates a new command builder for `program`.
	#[must_use]
	pub fn new<S: AsRef<OsStr>>(program: S) -> Self {
		Self {
			c: Command::new(program),
		}
	}

	/// Creates a new command builder with an initial slice/collection of arguments.
	#[must_use]
	pub fn new_with_args<P, I, S>(program: P, args: I) -> Self
	where
		P: AsRef<OsStr>,
		I: IntoIterator<Item = S>,
		S: AsRef<OsStr>,
	{
		Self::new(program).with_args(args)
	}

	/// Appends multiple arguments to the command.
	#[must_use]
	pub fn with_args<I, S>(mut self, args: I) -> Self
	where
		I: IntoIterator<Item = S>,
		S: AsRef<OsStr>,
	{
		self.c.args(args);
		self
	}

	/// Creates a new command builder with a single argument.
	#[must_use]
	pub fn new_with_arg<P, S>(program: P, arg: S) -> Self
	where
		P: AsRef<OsStr>,
		S: AsRef<OsStr>,
	{
		Self::new(program).with_arg(arg)
	}

	/// Appends a single argument to the command.
	#[must_use]
	pub fn with_arg<S: AsRef<OsStr>>(mut self, arg: S) -> Self {
		self.c.arg(arg);
		self
	}

	/// Sets the working directory for the child process.
	#[must_use]
	pub fn with_current_dir<P: AsRef<Path>>(mut self, dir: P) -> Self {
		self.c.current_dir(dir);
		self
	}

	/// Sets or overrides an environment variable for the child process.
	#[must_use]
	pub fn with_env<K: AsRef<OsStr>, V: AsRef<OsStr>>(mut self, key: K, val: V) -> Self {
		self.c.env(key, val);
		self
	}

	/// Consumes the builder and returns the inner [`std::process::Command`].
	#[must_use]
	pub fn into_command(self) -> Command {
		self.c
	}
}

impl From<CommandBuilder> for Command {
	fn from(builder: CommandBuilder) -> Self {
		builder.c
	}
}
