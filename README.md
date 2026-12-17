[![github]](https://github.com/usagi/build-pretty)&ensp;[![crates-io]](https://crates.io/crates/build-pretty)&ensp;[![docs-rs]](https://docs.rs/build-pretty)&ensp;[![ci]](https://github.com/usagi/build-pretty/actions/workflows/ci.yml)

[github]: https://img.shields.io/badge/github-8da0cb?style=for-the-badge&labelColor=555555&logo=github
[crates-io]: https://img.shields.io/badge/crates.io-fc8d62?style=for-the-badge&labelColor=555555&logo=rust
[docs-rs]: https://img.shields.io/badge/docs.rs-66c2a5?style=for-the-badge&labelColor=555555&logo=docs.rs
[ci]: https://img.shields.io/github/actions/workflow/status/usagi/build-pretty/ci.yml?style=for-the-badge&labelColor=555555&logo=githubactions&label=CI

**English** | [日本語 (README.ja.md)](https://github.com/usagi/build-pretty/blob/master/README.ja.md)

# `build-pretty`

**Ever put `println!("compiling shaders...");` inside `build.rs`, ran `cargo build`, stared at an empty terminal, and ended up in the 12-year-old rabbit hole of [rust-lang/cargo#985](https://github.com/rust-lang/cargo/issues/985)?**

`build-pretty` channels Cargo 1.77+'s `cargo::warning=` and `cargo::error=` protocol to turn your `build.rs` into a **zero-bloat mini-build-system, TUI dashboard, and incremental task cacher**.

- **~1 second clean compile** in `[build-dependencies]` (`0` `syn` / `serde` / `regex` / `thiserror` transitive dependencies).
- **3 visual personalities**: `Theme::Box` (crisp TUI dashboard), `Theme::Kawaii` (localized `en` / `ja` emoji tree), and `Theme::Minimal` (plain CI logs).
- **Quiet-by-default mode (`.quiet_unless_error()`)** for published crates: **0 yellow lines** when everything succeeds, **full TUI report + `$ command` + `💡 Hint`** the instant a build step fails.
- **Pocket `make` / `ninja` (`.watch(...).generates(...)`)**: skips unchanged slow external commands in `0ms` via built-in 64-bit FNV-1a content hashing.

![build-pretty v2.0 terminal themes showcase](docs/themes_showcase.png)

---

## 30-Second Taste Test

```toml
[package]
name = "my-engine"
version = "0.4.0"
edition = "2024"
build = "build.rs"

[build-dependencies]
build-pretty = "2.0"
```

```rust
// build.rs
use std::{env, path::PathBuf};
use build_pretty::{CommandBuilder, Theme, build_pretty, rustc_check_cfg};

fn main() {
	rustc_check_cfg("cfg(has_bundled_shaders)");
	let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

	build_pretty!()
		.with_theme(Theme::Box)       // Theme::Box | Theme::Kawaii (default) | Theme::Minimal
		// .quiet_unless_error()      // <- Quiet-by-default mode for crates.io libraries!
		.export_git_info()            // -> env!("BUILD_GIT_HASH"), env!("BUILD_GIT_BRANCH"), env!("BUILD_GIT_DIRTY")
		.add_command(
			"Compile WGSL shaders",
			CommandBuilder::new_with_args("slangc", ["shaders/main.slang", "-o", out_dir.join("main.spv").to_str().unwrap()]),
			|step| {
				step.watch("shaders/")                       // auto `cargo::rerun-if-changed=` + FNV-1a cache
					.generates(out_dir.join("main.spv"))     // 0ms skip when shaders haven't changed!
					.hint("Install Shader Slang (`winget install ShaderSlang.Slang` or `brew install shader-slang`)")
			},
		)
		.enqueue_fn("Generate lookup tables", |log| {
			*log = String::from("generated 256 entries");
			Ok(())
		});
}
```

*(No need to call `.invoke()` at the end unless you want the `PipelineReport` — `Drop` runs queued tasks automatically when `build_pretty!()` goes out of scope.)*

---

## Four Ways to Use It

### 1. The TUI Dashboard (`Theme::Box`) — For App & Game Workspaces

When your workspace `build.rs` compiles shaders, protobufs, C or C++ kernels, or frontend assets, watching a blank `Compiling my-app v0.1.0 (build.rs)` spinner is painful. `Theme::Box` gives every step a live stopwatch, captured `stdout`/`stderr`, and a clean summary footer.

### 2. Quiet-by-Default Mode (`.quiet_unless_error()`) — For Published Libraries

Library authors avoid `cargo::warning=` because nobody wants yellow `warning:` spam in downstream users' terminals when everything works.

Call `.quiet_unless_error()` (`Verbosity::OnError`):
- **Green build**: buffers everything in memory and discards it at exit. **Zero warnings emitted.**
- **Broken build** (e.g. a contributor is missing `protoc`, `cmake`, or `clang`): flushes the **entire buffered task history**, echoes the exact failed `$ command args...`, prints your `.hint(...)`, and finishes with Cargo 1.77+'s native `cargo::error=`.
- Need to peek at a green build locally without editing `build.rs`? Run `BUILD_PRETTY_VERBOSE=1 cargo build`.

### 3. The Pocket `make` / `ninja` (`.watch(...)` + `.generates(...)`)

Cargo re-runs the **entire** `build.rs` whenever *any* watched file or env var changes. Attaching `.watch("shaders/")` and `.generates(out_file)` to an expensive step computes a deterministic 64-bit FNV-1a hash of the watched files/directories into `OUT_DIR/.build-pretty-cache`:
- Unchanged inputs + existing output file → **child process isn't even spawned (`⏭ cached · 0ms`)**.
- Edited file or deleted output → automatically re-runs and updates the stamp.

### 4. Classic `Theme::Kawaii` (`"en"` / `"ja"`) & `Theme::Minimal` (CI)

- `build_pretty!()` or `build_pretty!("ja")` gives you the classic expressive emoji tree (`🚧`, `➕`, `💚 Succeeded! 🎉` / `💚 成功です! 🎉`) — because finishing a gnarly native build deserves a little celebration.
- Running in CI or prefer plain ASCII? Set `.with_theme(Theme::Minimal)` or `BUILD_PRETTY_THEME=minimal` in your CI environment:
  ```text
  [build-pretty] my-engine v0.4.0 (release)
    [1/2] Compile WGSL shaders ... skipped (cached · inputs unchanged)
    [2/2] Generate lookup tables ... ok (0ms)
      | generated 256 entries
  [build-pretty] 1 succeeded, 1 skipped (0ms)
  ```

---

## Handy `build.rs` One-Liners Included

Since `build-pretty` is already in `[build-dependencies]`, it bundles the boilerplate you end up rewriting in every `build.rs`:

| Helper | What it does |
| --- | --- |
| `BuildContext::from_env()` | Typed struct for `out_dir`, `manifest_dir`, `profile`, `target`, `host`, `target_os`, `target_arch`, `opt_level`, `num_jobs`, and `is_cross_compiling()`. |
| `.export_git_info()` / `export_git_info()` | Injects `BUILD_GIT_HASH`, `BUILD_GIT_BRANCH`, and `BUILD_GIT_DIRTY` via `cargo::rustc-env=` + `.git/HEAD` watch (gracefully falls back to `"unknown"` in `.crate` tarballs without `.git`). |
| `.export_build_info()` / `export_build_info()` | Injects `BUILD_PROFILE`, `BUILD_TARGET`, `BUILD_HOST`, `BUILD_OPT_LEVEL`, and `BUILD_RUSTC_VERSION`. |
| `cargo_warning_ln!(...)` / `cargo_error_ln!(...)` | Multi-line-safe `cargo::warning=` (`println!` for `build.rs`) and `cargo::error=` macros. |
| `rerun_if_changed`, `rerun_if_env_changed`, `rustc_cfg`, `rustc_check_cfg`, `rustc_env`, `rustc_link_lib`, `rustc_link_search` | Clean Cargo 1.77+ / Rust 2024 `check-cfg`-ready directive functions. |

### Environment Variable Overrides (Zero Code Changes)

- `BUILD_PRETTY_THEME=kawaii|box|minimal` — Override visual theme at build time.
- `BUILD_PRETTY_VERBOSE=1` — Force full dashboard output even when `.quiet_unless_error()` is set.
- `BUILD_PRETTY_QUIET=1` — Switch `Verbosity::Always` into `Verbosity::OnError` (silent unless a step fails).

---

## Examples

- [`examples/might_be_complete/`](examples/might_be_complete/) — `Theme::Box` + `.export_git_info()` + `.watch(...)` pipeline
- [`examples/might_be_safe_panic/`](examples/might_be_safe_panic/) — `.quiet_unless_error()` bursting out full diagnostics + `💡 Hint` on failure

## License

- [MIT](LICENSE.md)

## Author

- USAGI.NETWORK / Usagi Ito <https://usagi.network/>
