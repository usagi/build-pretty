[![github]](https://github.com/usagi/build-pretty)&ensp;[![crates-io]](https://crates.io/crates/build-pretty)&ensp;[![docs-rs]](https://docs.rs/build-pretty)&ensp;[![ci]](https://github.com/usagi/build-pretty/actions/workflows/ci.yml)

[github]: https://img.shields.io/badge/github-8da0cb?style=for-the-badge&labelColor=555555&logo=github
[crates-io]: https://img.shields.io/badge/crates.io-fc8d62?style=for-the-badge&labelColor=555555&logo=rust
[docs-rs]: https://img.shields.io/badge/docs.rs-66c2a5?style=for-the-badge&labelColor=555555&logo=docs.rs
[ci]: https://img.shields.io/github/actions/workflow/status/usagi/build-pretty/ci.yml?style=for-the-badge&labelColor=555555&logo=githubactions&label=CI

[English (README.md)](https://github.com/usagi/build-pretty/blob/master/README.md) | **日本語**

# `build-pretty`

**`build.rs` に `println!("シェーダコンパイル中...");` と書いて `cargo build` を叩き、虚無のターミナルを見つめて [rust-lang/cargo#985](https://github.com/rust-lang/cargo/issues/985)（12年越しの未解決 Issue）に辿り着いたことはありませんか？**

`build-pretty` は Cargo 1.77+ の `cargo::warning=` / `cargo::error=` プロトコルをフル活用し、味気ない `build.rs` を **重依存ゼロのミニビルドシステム兼 TUI ダッシュボード** に仕立て上げるクレートです。

- **`[build-dependencies]` で ~1 秒ビルド**: `syn` / `serde` / `regex` / `thiserror` 等の重い間接依存ゼロ。
- **気分と現場で選べる 3 テーマ**: クールな `Theme::Box`、日英対応の `Theme::Kawaii`（デフォルト）、CI 向けの `Theme::Minimal`。
- **公開クレートでも気兼ねなく使える静音モード (`.quiet_unless_error()`)**: 普段（成功時）は **警告ゼロ行で完全無音**、失敗した瞬間だけ **全タスク履歴＋実行コマンド＋`💡 Hint` を一気に出力**。
- **ポケット `make` / `ninja` (`.watch(...).generates(...)`)**: 内蔵 64-bit FNV-1a ハッシュで、入力未変更の重い外部コマンド起動を **`0ms` スキップ**。

![build-pretty v2.0 terminal themes showcase](docs/themes_showcase.png)

---

## 30秒で試せるクイックスタート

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

	build_pretty!("ja")
		.with_theme(Theme::Box)       // Theme::Box | Theme::Kawaii (デフォルト) | Theme::Minimal
		// .quiet_unless_error()      // ← crates.io 公開ライブラリ向け静音モード！
		.export_git_info()            // → env!("BUILD_GIT_HASH"), env!("BUILD_GIT_BRANCH"), env!("BUILD_GIT_DIRTY")
		.add_command(
			"Compile WGSL shaders",
			CommandBuilder::new_with_args("slangc", ["shaders/main.slang", "-o", out_dir.join("main.spv").to_str().unwrap()]),
			|step| {
				step.watch("shaders/")                       // 自動 `cargo::rerun-if-changed=` + FNV-1a キャッシュ
					.generates(out_dir.join("main.spv"))     // シェーダ未変更なら 0ms スキップ！
					.hint("Shader Slang を導入してください (`winget install ShaderSlang.Slang` / `brew install shader-slang`)")
			},
		)
		.enqueue_fn("Generate lookup tables", |log| {
			*log = String::from("generated 256 entries");
			Ok(())
		});
}
```

*（末尾で `.invoke()` を呼ばなくても、スコープを抜ける際の `Drop` で自動的にキューが実行されます。実行結果レポートを受け取りたい場合は `.invoke_report()` も呼べます。）*

---

## 4つの便利な使いどころ

### 1. TUI ダッシュボード (`Theme::Box`) — アプリ・ゲーム開発のワークスペースに

シェーダ、`protoc`、C や C++ のネイティブビルド、Web アセットバンドル等が走る重い `build.rs` で、何が進んでいるのか・何ミリ秒かかったのかが一目でわかります。

### 2. お行儀のよい静音モード (`.quiet_unless_error()`) — 公開ライブラリに

crates.io に公開するライブラリで毎回黄色い `warning:` を出すのは気が引けるもの。そこで `.quiet_unless_error()`（`Verbosity::OnError`）を有効にします：
- **全タスク成功時**: メモリ上のバッファをそのまま破棄し、**`cargo::warning=` を 1 行も出しません**。
- **どれか 1 つでも失敗した瞬間**: そこまで溜めていた **全タスクツリー＋失敗した `$ コマンド引数`＋標準エラー出力＋`.hint(...)` の解決案内** を一気に吐き出し、Cargo 1.77+ の `cargo::error=` で綺麗に停止します。
- 手元で成功時のログも見たいときは、コードを触らず `BUILD_PRETTY_VERBOSE=1 cargo build` を叩くだけ。

### 3. ポケット `make` / `ninja` (`.watch(...)` + `.generates(...)`)

Cargo は `build.rs` 内のどれか 1 つの監視対象が変わっただけで `build.rs` 全体を最初から実行し直します。重いステップに `.watch("shaders/")` と `.generates(...)` を添えておけば、`OUT_DIR/.build-pretty-cache` に保存した 64-bit FNV-1a コンテンツハッシュを照合し、**入力が変わっていなければ外部プロセスの起動自体を `0ms` でスキップ** します。

### 4. 元祖 `Theme::Kawaii`（日英対応）＆ CI 向け `Theme::Minimal`

- `build_pretty!()` / `build_pretty!("ja")` でおなじみの絵文字ツリー（`🚧`, `➕`, `💚 Succeeded! 🎉` / `💚 成功です! 🎉`）。殺伐としたネイティブビルドが通った瞬間にちょっと癒やされます。
- CI ログ等でプレーンテキストにしたい場合は `.with_theme(Theme::Minimal)` または環境変数 `BUILD_PRETTY_THEME=minimal` で即座に絵文字なし出力へ切り替わります。

---

## ついでに片付く `build.rs` 定番ワンライナー

毎回 `build.rs` で書き直しがちな定型処理もまとめて同梱しています。

| ヘルパー | 内容 |
| --- | --- |
| `BuildContext::from_env()` | `out_dir`, `manifest_dir`, `profile`, `target`, `host`, `target_os`, `target_arch`, `opt_level`, `num_jobs`, `is_cross_compiling()` を型安全に取得。 |
| `.export_git_info()` / `export_git_info()` | `BUILD_GIT_HASH`, `BUILD_GIT_BRANCH`, `BUILD_GIT_DIRTY` を `cargo::rustc-env=` で注入＋`.git/HEAD` 監視（`.git` のない crates.io パッケージ展開時も落ちずに `"unknown"` へ安全フォールバック）。 |
| `.export_build_info()` / `export_build_info()` | `BUILD_PROFILE`, `BUILD_TARGET`, `BUILD_HOST`, `BUILD_OPT_LEVEL`, `BUILD_RUSTC_VERSION` を注入。 |
| `cargo_warning_ln!(...)` / `cargo_error_ln!(...)` | 複数行でも途切れない `build.rs` 版 `println!` と `cargo::error=` マクロ。 |
| `rerun_if_changed`, `rerun_if_env_changed`, `rustc_cfg`, `rustc_check_cfg`, `rustc_env`, `rustc_link_lib`, `rustc_link_search` | Cargo 1.77+ / Rust 2024 `check-cfg` 対応ディレクティブ関数群。 |

### コード変更なしの環境変数オーバーライド

- `BUILD_PRETTY_THEME=kawaii|box|minimal` — ビルド時にテーマを上書き
- `BUILD_PRETTY_VERBOSE=1` — `.quiet_unless_error()` 指定時でも強制的に全ダッシュボードを表示
- `BUILD_PRETTY_QUIET=1` — 通常モードでも「成功時は無音・失敗時のみ表示」に切り替え

---

## サンプル

- [`examples/might_be_complete/`](examples/might_be_complete/) — `Theme::Box` + `.export_git_info()` + `.watch(...)` パイプライン
- [`examples/might_be_safe_panic/`](examples/might_be_safe_panic/) — `.quiet_unless_error()` で失敗時のみダッシュボードと `💡 Hint` を詳細出力するデモ

## License

- [MIT](LICENSE.md)

## Author

- USAGI.NETWORK / Usagi Ito <https://usagi.network/>
