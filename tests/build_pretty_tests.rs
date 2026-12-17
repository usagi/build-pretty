use std::{
	cell::{Cell, RefCell},
	fs,
	path::Path,
	rc::Rc,
};

use build_pretty::{
	BuildContext, BuildPretty, BuildPrettyError, CommandBuilder, LocaleMessages, StepOutcome, Theme, Verbosity, build_pretty,
	probe_git_info, register_locale,
};

#[test]
fn kawaii_box_and_minimal_themes_render_expected_layouts() {
	// 1. Theme::Box TUI dashboard
	let box_lines: Rc<RefCell<Vec<(bool, String)>>> = Rc::new(RefCell::new(Vec::new()));
	let box_sink = Rc::clone(&box_lines);

	{
		let mut bp = build_pretty!()
			.with_theme(Theme::Box)
			.with_custom_output_sink(move |is_err, line| box_sink.borrow_mut().push((is_err, line.to_owned())));

		bp.add_command("Check rustc", CommandBuilder::new_with_arg("rustc", "--version"), |s| {
			s.echo_cmd(true)
		})
		.add_fn("Optional asset bundle", |_| Ok(()), |s| s.skip_if(true, "pre-bundled"));
	}

	let box_out = box_lines.borrow();
	assert!(box_out[0].1.starts_with("╭── build-pretty :: build-pretty v2.0.0 ["));
	assert!(box_out.iter().any(|(_, l)| l == "│ [1/2] ▶ Check rustc"));
	assert!(box_out.iter().any(|(_, l)| l == "│   $ rustc --version"));
	assert!(box_out.iter().any(|(_, l)| l.starts_with("│   ┆ rustc ")));
	assert!(box_out.iter().any(|(_, l)| l.starts_with("│   ✔ ")));
	assert!(box_out.iter().any(|(_, l)| l == "│ [2/2] ⏭ Optional asset bundle (pre-bundled)"));
	assert!(
		box_out.last().unwrap().1.starts_with("╰── ✔ 1 succeeded, 1 skipped (total "),
		"unexpected footer: {:?}",
		box_out.last()
	);

	// 2. Theme::Minimal CI layout
	let min_lines: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
	let min_sink = Rc::clone(&min_lines);
	let mut bp_min = build_pretty!()
		.with_theme(Theme::Minimal)
		.with_custom_output_sink(move |_, line| min_sink.borrow_mut().push(line.to_owned()));
	bp_min.enqueue_fn("Generate tables", |out| {
		*out = String::from("32 entries");
		Ok(())
	});
	let report = bp_min.invoke_report();
	assert_eq!(report.succeeded_count, 1);
	assert!(min_lines.borrow().iter().any(|l| l.contains("[1/1] Generate tables ... ok (")));
	assert!(min_lines.borrow().iter().any(|l| l == "    | 32 entries"));
}

#[test]
fn verbosity_on_error_is_silent_when_green_and_flushes_full_dashboard_plus_hint_on_failure() {
	// Case A: All tasks succeed -> ZERO lines emitted!
	let green_lines: Rc<RefCell<Vec<(bool, String)>>> = Rc::new(RefCell::new(Vec::new()));
	let green_sink = Rc::clone(&green_lines);

	let mut bp_green = build_pretty!()
		.with_theme(Theme::Box)
		.quiet_unless_error()
		.with_custom_output_sink(move |is_err, line| green_sink.borrow_mut().push((is_err, line.to_owned())));
	bp_green.enqueue_fn("Step 1", |out| {
		*out = String::from("ok 1");
		Ok(())
	});
	let green_report = bp_green.invoke_report();
	assert_eq!(green_report.succeeded_count, 1);
	assert!(
		green_lines.borrow().is_empty(),
		"Verbosity::OnError must emit 0 lines when all tasks succeed, got {:?}",
		green_lines.borrow()
	);

	// Case B: Step 2 fails -> flushes buffered header + Step 1 + Step 2 command + doctor hint + cargo::error!
	let fail_lines: Rc<RefCell<Vec<(bool, String)>>> = Rc::new(RefCell::new(Vec::new()));
	let fail_sink = Rc::clone(&fail_lines);

	let panic_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
		let mut bp_fail = build_pretty!()
			.with_theme(Theme::Box)
			.with_verbosity(Verbosity::OnError)
			.with_custom_output_sink(move |is_err, line| fail_sink.borrow_mut().push((is_err, line.to_owned())));

		bp_fail
			.enqueue_fn("Step 1 (succeeded earlier)", |out| {
				*out = String::from("step1 log preserved");
				Ok(())
			})
			.add_command(
				"Compile protobufs",
				CommandBuilder::new_with_args("nonexistent-protoc-xyz-999", ["--rust_out=.", "api.proto"]),
				|s| s.hint("Install protoc (`winget install protobuf` or `apt install protobuf-compiler`)"),
			);
		let _ = bp_fail.invoke_report();
	}));

	assert!(panic_res.is_err());
	let lines = fail_lines.borrow();
	// Buffered Step 1 and header WERE flushed when Step 2 failed!
	assert!(lines.iter().any(|(e, l)| !e && l.starts_with("╭── build-pretty")));
	assert!(lines.iter().any(|(e, l)| !e && l.contains("step1 log preserved")));
	assert!(
		lines
			.iter()
			.any(|(e, l)| !e && l == "│   $ nonexistent-protoc-xyz-999 --rust_out=. api.proto")
	);
	assert!(
		lines
			.iter()
			.any(|(e, l)| !e && l.contains("💡 Hint: Install protoc (`winget install protobuf`"))
	);
	assert!(lines.iter().any(|(e, l)| *e && l.contains("Hint: Install protoc")));
}

#[test]
fn incremental_fnv1a_watch_cache_skips_unchanged_inputs_and_invalidates_on_edit_or_deleted_output() {
	let temp_dir = std::env::temp_dir().join(format!("build_pretty_cache_test_{}", std::process::id()));
	let _ = fs::remove_dir_all(&temp_dir);
	let src_dir = temp_dir.join("shaders");
	let cache_dir = temp_dir.join("out");
	let generated_spv = cache_dir.join("triangle.spv");
	fs::create_dir_all(&src_dir).unwrap();
	fs::create_dir_all(&cache_dir).unwrap();

	let shader_file = src_dir.join("triangle.wgsl");
	fs::write(&shader_file, "@vertex fn vs_main() {}").unwrap();

	let run_count = Rc::new(Cell::new(0_u32));

	let run_pipeline = || {
		let counter = Rc::clone(&run_count);
		let watch_target = src_dir.clone();
		let out_target = generated_spv.clone();
		let out_writer = generated_spv.clone();

		let mut bp = BuildPretty::new()
			.with_theme(Theme::Minimal)
			.with_cache_dir(&cache_dir)
			.with_custom_output_sink(|_, _| {});

		bp.add_fn(
			"Compile WGSL shaders",
			move |log| {
				counter.set(counter.get() + 1);
				fs::write(&out_writer, b"SPIRV-MOCK").unwrap();
				*log = String::from("compiled triangle.wgsl");
				Ok(())
			},
			|step| step.watch(watch_target).generates(out_target),
		);

		bp.invoke_report()
	};

	// 1st run: cold cache -> executes task and writes stamp + generated artifact
	let r1 = run_pipeline();
	assert_eq!(run_count.get(), 1);
	assert_eq!(r1.succeeded_count, 1);
	assert_eq!(r1.skipped_count, 0);

	// 2nd run: identical watched inputs & existing generated output -> skipped!
	let r2 = run_pipeline();
	assert_eq!(run_count.get(), 1, "closure must not re-run on cache hit");
	assert_eq!(r2.succeeded_count, 0);
	assert_eq!(r2.skipped_count, 1);
	assert!(matches!(
		&r2.steps[0],
		StepOutcome::Skipped { reason, .. } if reason.contains("cached")
	));

	// 3rd run: modify watched file -> cache invalidated, re-runs!
	fs::write(&shader_file, "@vertex fn vs_main() { /* v2 */ }").unwrap();
	let r3 = run_pipeline();
	assert_eq!(run_count.get(), 2);
	assert_eq!(r3.succeeded_count, 1);

	// 4th run: delete generated output artifact -> cache miss even though input didn't change!
	fs::remove_file(&generated_spv).unwrap();
	let r4 = run_pipeline();
	assert_eq!(run_count.get(), 3);
	assert_eq!(r4.succeeded_count, 1);

	let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn safe_panic_false_japanese_locale_custom_locale_and_build_context_git_probe() {
	let mut custom = LocaleMessages::en();
	custom.process_begin = String::from("CUSTOM BEGIN {cargo_pkg_name}");
	register_locale("x-test", custom);

	let captured: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
	let sink_clone = Rc::clone(&captured);

	let mut bp = BuildPretty::new()
		.with_locale("ja-JP")
		.with_safe_panic(false)
		.without_warning_notice()
		.with_custom_output_sink(move |_, line| sink_clone.borrow_mut().push(line.to_owned()));

	bp.enque_command("missing cmd", CommandBuilder::new("nonexistent-cmd-12345").into())
		.enque_fn(
			"recovery fn",
			Box::new(|out| {
				*out = String::from("recovered");
				Ok(())
			}),
		);

	let results = bp.invoke();
	assert_eq!(results.len(), 2);
	assert!(matches!(results[0], Err(BuildPrettyError::CommandWasFailed { task_index: 0, .. })));
	assert_eq!(results[1].as_deref().unwrap(), "recovered");
	assert!(captured.borrow().iter().any(|l| l.contains("開始 ===")));

	// Custom locale lookup:
	assert_eq!(LocaleMessages::for_locale("x-test").process_begin, "CUSTOM BEGIN {cargo_pkg_name}");

	// BuildContext & probe_git_info in current repository (and graceful fallback on non-git dir):
	let ctx = BuildContext::from_env();
	assert_ne!(ctx.profile, "");
	assert!(ctx.num_jobs >= 1);

	let git = probe_git_info(Path::new(env!("CARGO_MANIFEST_DIR")));
	assert_ne!(git.hash, "");
	let non_git = probe_git_info(&std::env::temp_dir());
	assert_ne!(non_git.hash, "");
}
