use build_pretty::{CommandBuilder, Theme, build_pretty};

fn main() {
	build_pretty!()
		.with_theme(Theme::Box)
		.quiet_unless_error()
		.enqueue_command("Check rustc version", CommandBuilder::new_with_arg("rustc", "--version"))
		.add_command(
			"Compile shaders with slangc",
			CommandBuilder::new_with_args("nonexistent-slangc-demo", ["shaders/app.slang", "-o", "app.spv"]),
			|step| step.hint("Shader Slang (`slangc`) is missing — install via `winget install ShaderSlang.Slang`"),
		);
}
