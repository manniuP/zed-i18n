//! Minimal UI localization layer for Zed.
//!
//! The translation hook lives here instead of in `gpui_shared_string` so that
//! the string primitive stays independent of any particular locale data.
//! `gpui_shared_string` calls [`translate`] when converting text into a
//! `SharedString`; with the default `en` locale this is a single relaxed atomic
//! load and returns the original string unchanged.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU8, Ordering},
    sync::{Mutex, OnceLock},
};

/// Ordered list of locales understood by the runtime. English is index 0 so
/// the default path never touches a translation table.
const LOCALES: [&str; 9] = ["en", "zh-CN", "zh-TW", "ja", "fr", "ru", "es", "pt", "la"];

/// Locale codes that map onto a translation table, in `LOCALE_INDEX` order.
const TABLE_CODES: [&str; 8] = ["zh-CN", "zh-TW", "ja", "fr", "ru", "es", "pt", "la"];

static LOCALE_INDEX: AtomicU8 = AtomicU8::new(0);

/// Directories searched for `<code>.json`, in priority order. Populated by
/// [`initialize`]; when unset the executable-relative and environment defaults
/// are used so tests and tooling work without going through `initialize`.
static LOCALE_DIRS: OnceLock<Vec<PathBuf>> = OnceLock::new();

type Table = HashMap<String, String>;

static TABLES: [OnceLock<Table>; 8] = [
    OnceLock::new(),
    OnceLock::new(),
    OnceLock::new(),
    OnceLock::new(),
    OnceLock::new(),
    OnceLock::new(),
    OnceLock::new(),
    OnceLock::new(),
];

/// Config directory holding user-supplied overrides, recorded by [`initialize`].
static SETTINGS_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Resolve the locale directories once, honouring every supported location.
fn locale_dirs() -> &'static [PathBuf] {
    LOCALE_DIRS.get_or_init(|| {
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Ok(explicit) = std::env::var("ZED_I18N_LOCALES_DIR") {
            if !explicit.trim().is_empty() {
                dirs.push(PathBuf::from(explicit));
            }
        }
        if let Some(Some(config_dir)) = SETTINGS_DIR.get() {
            // Users can drop their own `<code>.json` next to settings.json to
            // override any shipped translation without rebuilding.
            dirs.push(config_dir.join("locales"));
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                // Linux bundles the binary in libexec/, Windows ships it in the
                // install root, and macOS keeps resources beside MacOS/.
                dirs.push(dir.join("locales"));
                dirs.push(dir.join("..").join("Resources").join("locales"));
            }
        }
        // Development builds run straight out of target/, where no packaged
        // locales directory exists. Fall back to the crate source tree so
        // `cargo run` and local binaries translate without extra setup.
        let source_locales = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("locales");
        if source_locales.is_dir() {
            dirs.push(source_locales);
        }
        dirs
    })
}

/// Read `<code>.json` from the first directory that yields a usable table.
fn load_table(table_index: usize) -> Table {
    let Some(code) = TABLE_CODES.get(table_index) else {
        return Table::new();
    };
    for dir in locale_dirs() {
        let path = dir.join(format!("{code}.json"));
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(_) => continue,
        };
        match serde_json::from_str::<Table>(&text) {
            Ok(table) if !table.is_empty() => return table,
            Ok(_) => eprintln!("zed_i18n: {} contains no entries", path.display()),
            Err(error) => eprintln!("zed_i18n: {} is not valid JSON: {error}", path.display()),
        }
    }
    eprintln!(
        "zed_i18n: no translation table for {code}; searched {:?}",
        locale_dirs()
    );
    Table::new()
}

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
    // Recorded before any lookup so a user-supplied <config>/locales directory
    // outranks the tables shipped with the package.
    let _ = SETTINGS_DIR.set(
        settings_path
            .and_then(|path| path.parent())
            .map(|dir| dir.to_path_buf()),
    );

    apply_initial_locale(settings_path, system_locale);
    preload_active_table();
}

/// Parse the active locale up front so the UI thread only ever reads an
/// already-built, immutable table instead of touching the filesystem.
fn preload_active_table() {
    let index = LOCALE_INDEX.load(Ordering::Relaxed) as usize;
    let Some(table_index) = index.checked_sub(1) else {
        return;
    };
    let Some(slot) = TABLES.get(table_index) else {
        return;
    };
    let table = slot.get_or_init(|| load_table(table_index));
    if table.is_empty() {
        eprintln!(
            "zed_i18n: locale {} has no entries; the interface stays in English",
            TABLE_CODES[table_index]
        );
    } else {
        eprintln!(
            "zed_i18n: locale {} loaded ({} entries)",
            TABLE_CODES[table_index],
            table.len()
        );
    }
}

fn apply_initial_locale(settings_path: Option<&Path>, system_locale: Option<&str>) {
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
    let table = table.get_or_init(|| load_table(table_index));
    match table.get(source) {
        Some(translated) => Cow::Borrowed(translated.as_str()),
        None => match alternate_ellipsis(source) {
            // Call sites and the generated tables disagree on how to spell the
            // ellipsis ("…" versus "..."), which would otherwise leak English
            // into an otherwise translated panel.
            Some(alternate) => match table.get(alternate.as_ref()) {
                Some(translated) => Cow::Borrowed(translated.as_str()),
                None => {
                    record_missing(source);
                    Cow::Borrowed(source)
                }
            },
            None => {
                record_missing(source);
                Cow::Borrowed(source)
            }
        },
    }
}

/// Report untranslated strings once each when `ZED_I18N_DEBUG=1`.
///
/// Screenshot-by-screenshot triage is slow; this yields the exact list of
/// strings the running interface asked for but could not translate.
fn record_missing(source: &str) {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    let enabled = *ENABLED.get_or_init(|| {
        std::env::var("ZED_I18N_DEBUG").is_ok_and(|value| value != "0" && !value.is_empty())
    });
    if !enabled {
        return;
    }

    static MISSING: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let seen = MISSING.get_or_init(|| Mutex::new(HashSet::new()));
    let mut seen = match seen.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    if seen.insert(source.to_string()) {
        eprintln!("zed_i18n: missing translation: {source}");
    }
}

/// Swap the ellipsis spelling of a key, if it has one.
fn alternate_ellipsis(source: &str) -> Option<Cow<'_, str>> {
    if source.contains('…') {
        Some(Cow::Owned(source.replace('…', "...")))
    } else if source.contains("...") {
        Some(Cow::Owned(source.replace("...", "…")))
    } else {
        None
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

    /// Point the lookup at the crate's own `locales/` directory. Tables are no
    /// longer compiled in, so tests must exercise the real files on disk.
    fn install_source_locales() {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            LOCALE_DIRS.get_or_init(|| {
                vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("locales")]
            });
        });
    }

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
        install_source_locales();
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
    fn locale_tables_are_valid_subsets_of_the_simplified_chinese_schema() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("locales");
        let read = |code: &str| {
            let path = root.join(format!("{code}.json"));
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            serde_json::from_str::<Table>(&text)
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        };
        let expected = read("zh-CN");
        let empty = expected.values().filter(|v| v.trim().is_empty()).count();
        assert_eq!(empty, 0, "zh-CN contains empty translations");
        for code in TABLE_CODES {
            let table = read(code);
            // A key that is missing here falls back to English at runtime, which
            // is the intended behaviour while a locale is still being filled in.
            // A key that zh-CN does not have, or an empty value, is a defect.
            let extra: Vec<&String> = table
                .keys()
                .filter(|key| !expected.contains_key(*key))
                .collect();
            assert!(extra.is_empty(), "{code}: unknown keys {extra:?}");
            let empty = table.values().filter(|v| v.trim().is_empty()).count();
            assert_eq!(empty, 0, "{code}: empty translations");
        }
    }

    #[test]
    fn settings_file_switches_locale_and_translates() {
        use std::fs;

        install_source_locales();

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
