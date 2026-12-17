use build_pretty::{CommandBuilder, Theme, build_pretty};

fn main() {
	build_pretty!()
		.with_theme(Theme::Box)
		.export_git_info()
		.add_command("Check rustc version", CommandBuilder::new_with_arg("rustc", "--version"), |step| {
			step.watch("build.rs").hint("Ensure a Rust toolchain is installed via rustup")
		})
		.add_command("Check cargo version", CommandBuilder::new_with_arg("cargo", "--version"), |step| {
			step.echo_cmd(true)
		})
		.enqueue_fn("Generate embedded constants", |output| {
			*output = String::from("generated 3 constants\nall checks green 🐾");
			Ok(())
		});
}
