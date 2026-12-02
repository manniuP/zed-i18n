//! Minimal UI localization layer for Zed.
//!
//! The translation hook lives here instead of in `gpui_shared_string` so that
//! the string primitive stays independent of any particular locale data.
//! `gpui_shared_string` calls [`translate`] when converting text into a
//! `SharedString`; with the default `en` locale this is a single relaxed atomic
//! load and returns the original string unchanged.

use std::{
    borrow::Cow,
    collections::HashMap,
    path::Path,
    sync::atomic::{AtomicU8, Ordering},
};

/// Ordered list of locales understood by the runtime. English is index 0 so
/// the default path never touches a translation table.
const LOCALES: [&str; 9] = ["en", "zh-CN", "zh-TW", "ja", "fr", "ru", "es", "pt", "la"];

static LOCALE_INDEX: AtomicU8 = AtomicU8::new(0);

type Table = HashMap<String, String>;

const LOCALE_JSON: [&str; 8] = [
    include_str!("locales/zh-CN.json"),
    include_str!("locales/zh-TW.json"),
    include_str!("locales/ja.json"),
    include_str!("locales/fr.json"),
    include_str!("locales/ru.json"),
    include_str!("locales/es.json"),
    include_str!("locales/pt.json"),
    include_str!("locales/la.json"),
];

static TABLES: [std::sync::OnceLock<Table>; 8] = [
    std::sync::OnceLock::new(),
    std::sync::OnceLock::new(),
    std::sync::OnceLock::new(),
    std::sync::OnceLock::new(),
    std::sync::OnceLock::new(),
    std::sync::OnceLock::new(),
    std::sync::OnceLock::new(),
    std::sync::OnceLock::new(),
];

/// Initialize the UI locale.
///
/// Precedence: `ZED_I18N_LANG` environment variable, then `ui_language` in
/// Zed's `settings.json`, then the system locale. When no user choice exists,
/// the detected locale (or English as a fallback) is saved for future launches.
pub fn initialize(settings_path: Option<&Path>) {
    let system_locale = sys_locale::get_locale();
    initialize_with_system_locale(settings_path, system_locale.as_deref());
}

fn initialize_with_system_locale(settings_path: Option<&Path>, system_locale: Option<&str>) {
    if let Ok(value) = std::env::var("ZED_I18N_LANG") {
        if set_locale(&value) {
            return;
        }
    }

    let Some(path) = settings_path else {
        set_locale(detect_system_locale(system_locale));
        return;
    };

    let contents = match std::fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => {
            eprintln!("zed_i18n: failed to read settings: {error}");
            set_locale(detect_system_locale(system_locale));
            return;
        }
    };

    let mut settings = serde_json::Value::Object(serde_json::Map::new());
    if !contents.trim().is_empty() {
        match serde_json_lenient::from_str::<serde_json::Value>(&contents) {
            Ok(value) => {
                if let Some(language) = value.get("ui_language").and_then(|v| v.as_str()) {
                    // Never replace an existing user choice, even if it is an
                    // unsupported value from a newer version of Zed.
                    if !set_locale(language) {
                        set_locale("en");
                    }
                    return;
                }
                settings = value;
            }
            Err(error) => {
                eprintln!("zed_i18n: settings could not be parsed; not modifying them: {error}");
                set_locale(detect_system_locale(system_locale));
                return;
            }
        }
    }

    set_locale(detect_system_locale(system_locale));
    if settings.is_object() {
        persist_initial_locale(path, &contents, current_locale());
    }
}

fn detect_system_locale(system_locale: Option<&str>) -> &'static str {
    system_locale
        .and_then(|locale| {
            let normalized = normalize(locale);
            LOCALES
                .iter()
                .find(|supported| **supported == normalized)
                .copied()
        })
        .unwrap_or("en")
}

fn persist_initial_locale(path: &Path, contents: &str, locale: &str) {
    let setting = match locale {
        "zh-CN" => "chinese_simplified",
        "zh-TW" => "chinese_traditional",
        "ja" => "japanese",
        "fr" => "french",
        "ru" => "russian",
        "es" => "spanish",
        "pt" => "portuguese",
        "la" => "latin",
        _ => "english",
    };
    let mut updated = if contents.trim().is_empty() {
        "{}".to_string()
    } else {
        contents.to_string()
    };
    let (range, replacement) = settings_json::replace_value_in_json_text(
        &updated,
        &["ui_language"],
        2,
        Some(&serde_json::Value::String(setting.to_string())),
        None,
    );
    updated.replace_range(range, &replacement);

    let result = std::fs::create_dir_all(path.parent().unwrap_or_else(|| Path::new(".")))
        .and_then(|_| std::fs::write(path, updated));
    if let Err(error) = result {
        eprintln!("zed_i18n: failed to save detected interface language: {error}");
    }
}

/// Change the UI locale at runtime. Returns `false` for unsupported locales.
pub fn set_locale(locale: &str) -> bool {
    let normalized = normalize(locale);
    if let Some(index) = LOCALES.iter().position(|item| *item == normalized) {
        LOCALE_INDEX.store(index as u8, Ordering::Relaxed);
        true
    } else {
        false
    }
}

/// Currently active UI locale.
pub fn current_locale() -> &'static str {
    LOCALES[LOCALE_INDEX.load(Ordering::Relaxed) as usize]
}

/// Translate a UI string into the active locale.
///
/// Keys are the original English source strings, which keeps call sites
/// untouched: every `Into<SharedString>` in the UI goes through this function.
pub fn translate(source: &str) -> Cow<'_, str> {
    let index = LOCALE_INDEX.load(Ordering::Relaxed) as usize;
    let Some(table_index) = index.checked_sub(1) else {
        return Cow::Borrowed(source);
    };
    let Some(table) = TABLES.get(table_index) else {
        return Cow::Borrowed(source);
    };
    let table =
        table.get_or_init(
            || match serde_json::from_str::<Table>(LOCALE_JSON[table_index]) {
                Ok(table) => table,
                Err(error) => {
                    eprintln!("zed_i18n: invalid bundled locale table: {error}");
                    Table::new()
                }
            },
        );
    match table.get(source) {
        Some(translated) => Cow::Borrowed(translated.as_str()),
        None => Cow::Borrowed(source),
    }
}

fn normalize(locale: &str) -> String {
    // Values written by the settings UI (UiLanguage serialized as snake_case).
    match locale.trim() {
        "chinese_simplified" => return "zh-CN".to_string(),
        "chinese_traditional" => return "zh-TW".to_string(),
        "japanese" => return "ja".to_string(),
        "french" => return "fr".to_string(),
        "russian" => return "ru".to_string(),
        "spanish" => return "es".to_string(),
        "portuguese" => return "pt".to_string(),
        "latin" => return "la".to_string(),
        "english" => return "en".to_string(),
        _ => {}
    }

    let uppercase = locale.trim().replace('-', "_");
    let mut parts = uppercase.split('_');
    let language = parts.next().unwrap_or_default().to_ascii_lowercase();
    let region = parts.next().map(|part| {
        part.split('.')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase()
    });

    match (language.as_str(), region.as_deref()) {
        ("zh", Some("CN") | Some("SG") | None | Some("HANS")) => "zh-CN".to_string(),
        ("zh", Some("TW") | Some("HK") | Some("MO") | Some("HANT")) => "zh-TW".to_string(),
        ("ja", _) => "ja".to_string(),
        ("en", _) => "en".to_string(),
        ("fr", _) => "fr".to_string(),
        ("ru", _) => "ru".to_string(),
        ("es", _) => "es".to_string(),
        ("pt", _) => "pt".to_string(),
        ("la", _) => "la".to_string(),
        _ => locale.trim().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_locale_aliases() {
        assert_eq!(normalize("zh_CN.UTF-8"), "zh-CN");
        assert_eq!(normalize("zh-Hans"), "zh-CN");
        assert_eq!(normalize("zh-SG"), "zh-CN");
        assert_eq!(normalize("zh_TW"), "zh-TW");
        assert_eq!(normalize("ja-JP"), "ja");
        assert_eq!(normalize("chinese_simplified"), "zh-CN");
        assert_eq!(normalize("chinese_traditional"), "zh-TW");
        assert_eq!(normalize("japanese"), "ja");
        assert_eq!(normalize("french"), "fr");
        assert_eq!(normalize("ru-RU"), "ru");
        assert_eq!(normalize("spanish"), "es");
        assert_eq!(normalize("pt-BR"), "pt");
        assert_eq!(normalize("latin"), "la");
        assert_eq!(normalize("en-US"), "en");
        assert_eq!(normalize("english"), "en");
    }

    #[test]
    fn default_locale_is_english() {
        LOCALE_INDEX.store(0, Ordering::Relaxed);
        assert_eq!(translate("Open"), "Open");
    }

    #[test]
    fn all_non_english_locales_load_their_tables() {
        for locale in LOCALES.iter().skip(1) {
            assert!(set_locale(locale), "unsupported locale: {locale}");
            assert_eq!(current_locale(), *locale);
            assert_ne!(
                translate("Cancel"),
                "Cancel",
                "empty locale table: {locale}"
            );
            assert_eq!(translate("Untranslated fallback"), "Untranslated fallback");
        }
        LOCALE_INDEX.store(0, Ordering::Relaxed);
    }

    #[test]
    fn locale_tables_match_the_simplified_chinese_schema() {
        let expected = serde_json::from_str::<Table>(include_str!("locales/zh-CN.json")).unwrap();
        for (locale, json) in LOCALES.iter().skip(1).zip(LOCALE_JSON) {
            let table = serde_json::from_str::<Table>(json).unwrap();
            let missing = expected
                .keys()
                .filter(|key| !table.contains_key(*key))
                .count();
            let extra = table
                .keys()
                .filter(|key| !expected.contains_key(*key))
                .count();
            let empty = table
                .values()
                .filter(|value| value.trim().is_empty())
                .count();
            assert_eq!(
                (missing, extra, empty),
                (0, 0, 0),
                "invalid locale table: {locale}"
            );
        }
    }

    #[test]
    fn settings_file_switches_locale_and_translates() {
        use std::fs;

        // SAFETY: single-threaded test run; ensure no env override leaks in.
        unsafe { std::env::remove_var("ZED_I18N_LANG") };
        let dir = std::env::temp_dir().join("zed_i18n_test_settings");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        fs::write(&path, r#"{"ui_language": "chinese_simplified"}"#).unwrap();

        initialize(Some(&path));
        assert_eq!(current_locale(), "zh-CN");
        assert_eq!(translate("Cancel"), "取消");
        assert_eq!(translate("Open File"), "打开文件");
        assert_eq!(translate("Interface Language"), "界面语言");

        // Unknown source text passes through unchanged.
        assert_eq!(
            translate("Some Untranslated Text 12345"),
            "Some Untranslated Text 12345"
        );

        LOCALE_INDEX.store(0, Ordering::Relaxed);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn system_locale_is_detected_and_saved_without_losing_comments() {
        use std::fs;

        unsafe { std::env::remove_var("ZED_I18N_LANG") };
        let dir = std::env::temp_dir().join("zed_i18n_test_system_locale");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        fs::write(
            &path,
            "{\n  // Keep this comment and the existing setting.\n  \"theme\": \"One Dark\",\n}\n",
        )
        .unwrap();

        initialize_with_system_locale(Some(&path), Some("fr-FR"));

        assert_eq!(current_locale(), "fr");
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("// Keep this comment and the existing setting."));
        assert!(saved.contains("\"theme\": \"One Dark\""));
        assert!(saved.contains("\"ui_language\": \"french\""));

        LOCALE_INDEX.store(0, Ordering::Relaxed);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn system_locale_creates_a_missing_settings_file() {
        use std::fs;

        unsafe { std::env::remove_var("ZED_I18N_LANG") };
        let dir = std::env::temp_dir().join("zed_i18n_test_new_settings");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        fs::remove_file(&path).ok();

        initialize_with_system_locale(Some(&path), Some("ja-JP"));

        assert_eq!(current_locale(), "ja");
        let saved = fs::read_to_string(&path).unwrap();
        let value = serde_json::from_str::<serde_json::Value>(&saved).unwrap();
        assert_eq!(
            value.get("ui_language").and_then(|v| v.as_str()),
            Some("japanese")
        );

        LOCALE_INDEX.store(0, Ordering::Relaxed);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn existing_language_choice_is_not_overwritten_by_system_locale() {
        use std::fs;

        unsafe { std::env::remove_var("ZED_I18N_LANG") };
        let dir = std::env::temp_dir().join("zed_i18n_test_existing_choice");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let original = r#"{"ui_language":"english","theme":"One Light"}"#;
        fs::write(&path, original).unwrap();

        initialize_with_system_locale(Some(&path), Some("ja-JP"));

        assert_eq!(current_locale(), "en");
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn unsupported_system_locale_falls_back_to_english() {
        assert_eq!(detect_system_locale(Some("de-DE")), "en");
        assert_eq!(detect_system_locale(Some("zh-Hant-TW")), "zh-TW");
        assert_eq!(detect_system_locale(Some("pt-BR")), "pt");
        assert_eq!(detect_system_locale(None), "en");
    }

    #[test]
    fn env_var_overrides_settings_file() {
        use std::fs;

        let dir = std::env::temp_dir().join("zed_i18n_test_env");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        fs::write(&path, r#"{"ui_language": "english"}"#).unwrap();

        // SAFETY: this test runs with --test-threads=1 and no other thread
        // reads the environment during the brief window.
        unsafe {
            std::env::set_var("ZED_I18N_LANG", "japanese");
        }
        initialize(Some(&path));
        assert_eq!(current_locale(), "ja");
        unsafe {
            std::env::remove_var("ZED_I18N_LANG");
        }

        LOCALE_INDEX.store(0, Ordering::Relaxed);
        fs::remove_dir_all(&dir).ok();
    }
}
