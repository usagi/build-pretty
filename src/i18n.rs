//! Lightweight, zero-dependency embedded i18n catalog (`en` & `ja` / `ja-JP`) plus custom locale registration.

use std::{
	collections::HashMap,
	sync::{OnceLock, PoisonError, RwLock},
};

/// Message template catalog used by [`crate::BuildPretty`] under [`crate::Theme::Kawaii`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocaleMessages {
	/// Banner explaining why Cargo prefixes build-script output lines with `warning:`.
	pub warning_notice: String,
	/// Process start banner (`{cargo_pkg_name}`, `{cargo_pkg_version}`, `{build_type}`, `{total_tasks}`).
	pub process_begin: String,
	/// Process completion banner.
	pub process_end: String,
	/// Task start line (`{task_index}`, `{total_tasks}`, `{task_name}`).
	pub task_begin: String,
	/// Per-line task stdout/stderr body (`{task_message}`).
	pub task_body: String,
	/// Task success line (`{elapsed}`).
	pub task_succeeded: String,
	/// Task skipped/cached line (`{skip_reason}`).
	pub task_skipped: String,
	/// Task failure header (`{task_name}`, `{elapsed}`).
	pub task_error: String,
	/// Task failure explanatory notice (`{task_name}`).
	pub task_error_notice: String,
	/// Safe-panic / `cargo::error=` summary when `safe_panic` is enabled.
	pub safe_panic: String,
}

impl LocaleMessages {
	/// Built-in English (`"en"`) message catalog.
	#[must_use]
	pub fn en() -> Self {
		Self {
			warning_notice: String::from(
				"Notice. This output is probably, actually not a `warning`. It is marked `warning` because there is currently no other good way to display the message with this build method, but don't worry about it. 🤣",
			),
			process_begin: String::from("=== build【{cargo_pkg_name} v{cargo_pkg_version}】⏩{build_type} :: begin ==="),
			process_end: String::from("=== build【{cargo_pkg_name} v{cargo_pkg_version}】⏩{build_type} :: end   ==="),
			task_begin: String::from(" 🚧 task({task_index}/{total_tasks}): 《{task_name}》"),
			task_body: String::from(" │  ➕ {task_message}"),
			task_succeeded: String::from(" └─ 💚 Succeeded! 🎉 ({elapsed})"),
			task_skipped: String::from(" └─ ⏭ Skipped ({skip_reason})"),
			task_error: String::from(" ├─ 🚨 《{task_name}》 ({elapsed})"),
			task_error_notice: String::from(" └─ 🔺 An unexpected error occurred during 《{task_name}》."),
			safe_panic: String::from(
				"For safety reasons, this build process was stopped during `{task_name}` ({task_index}/{total_tasks}). Please check your custom build script task.",
			),
		}
	}

	/// Built-in Japanese (`"ja"` / `"ja-JP"`) message catalog.
	#[must_use]
	pub fn ja() -> Self {
		Self {
			warning_notice: String::from(
				"お知らせ: この出力は実際のところはおおよそおそらく `warning` ではありません。画面表示の都合で `warning` と表示されていますが気にしないで下さい。🤣",
			),
			process_begin: String::from("=== ビルド【{cargo_pkg_name} v{cargo_pkg_version}】⏩{build_type} :: 開始 ==="),
			process_end: String::from("=== ビルド【{cargo_pkg_name} v{cargo_pkg_version}】⏩{build_type} :: 完了 ==="),
			task_begin: String::from(" 🚧 task({task_index}/{total_tasks}): 《{task_name}》"),
			task_body: String::from(" │  ➕ {task_message}"),
			task_succeeded: String::from(" └─ 💚 成功です! 🎉 ({elapsed})"),
			task_skipped: String::from(" └─ ⏭ スキップ ({skip_reason})"),
			task_error: String::from(" ├─ 🚨 《{task_name}》 ({elapsed})"),
			task_error_notice: String::from(" └─ 🔺 《{task_name}》 の途中で不慮のエラーが発生してしまいました。"),
			safe_panic: String::from(
				"安全のため `{task_name}` ({task_index}/{total_tasks}) のエラーによりビルドプロセスを停止しました。カスタムビルドスクリプトの処理内容を確認して下さい。",
			),
		}
	}

	/// Resolves a locale tag (such as `"en"`, `"en-US"`, `"ja"`, `"ja-JP"`, `"ja_JP.UTF-8"`, or a custom
	/// locale registered via [`register_locale`]), falling back to English (`"en"`).
	#[must_use]
	pub fn for_locale(locale: &str) -> Self {
		let key = normalize_locale_key(locale);
		if let Some(custom) = custom_registry().read().unwrap_or_else(PoisonError::into_inner).get(&key) {
			return custom.clone();
		}
		if key == "ja" || key.starts_with("ja-") {
			Self::ja()
		} else {
			Self::en()
		}
	}
}

impl Default for LocaleMessages {
	fn default() -> Self {
		Self::for_locale(&current_locale())
	}
}

fn default_locale_store() -> &'static RwLock<String> {
	static LOCALE: OnceLock<RwLock<String>> = OnceLock::new();
	LOCALE.get_or_init(|| RwLock::new(String::from("en")))
}

fn custom_registry() -> &'static RwLock<HashMap<String, LocaleMessages>> {
	static REGISTRY: OnceLock<RwLock<HashMap<String, LocaleMessages>>> = OnceLock::new();
	REGISTRY.get_or_init(|| RwLock::new(HashMap::new()))
}

pub(crate) fn normalize_locale_key(locale: &str) -> String {
	let base = locale.trim().split('.').next().unwrap_or("en").replace('_', "-");
	base.to_ascii_lowercase()
}

/// Sets the process-wide default locale used by [`crate::BuildPretty::new`] (for example `"en"` or `"ja-JP"`).
pub fn set_locale(locale: &str) {
	let mut guard = default_locale_store().write().unwrap_or_else(PoisonError::into_inner);
	*guard = normalize_locale_key(locale);
}

/// Returns the active process-wide default locale tag.
#[must_use]
pub fn current_locale() -> String {
	default_locale_store().read().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Registers (or overrides) a custom [`LocaleMessages`] catalog for `locale`.
pub fn register_locale(locale: &str, messages: LocaleMessages) {
	let key = normalize_locale_key(locale);
	custom_registry().write().unwrap_or_else(PoisonError::into_inner).insert(key, messages);
}
