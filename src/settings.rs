//! User preferences read from a small JSON file.
//!
//! The file is optional and hand-editable. Every value falls back to its
//! built-in default on its own: a missing file, a broken document, an unknown
//! key, or one unusable value never prevents the overlay from starting, and one
//! bad value does not discard the values that are still valid.

use std::path::Path;

/// Preferences that affect the overlay's appearance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverlaySettings {
    /// Blur the desktop behind the overlay while it captures input.
    pub blur: bool,
}

impl Default for OverlaySettings {
    fn default() -> Self {
        Self { blur: true }
    }
}

/// All user preferences.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub overlay: OverlaySettings,
}

/// What a load attempt found, plus a diagnostic when something was ignored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    pub settings: Settings,
    /// Why part of the file was ignored, if it was. `None` for a clean load.
    pub problem: Option<String>,
}

/// Read the settings file, falling back to defaults when it is unusable.
///
/// A missing file is not a problem: it means "all defaults". Every other
/// failure yields defaults plus a diagnosable event name in `problem`.
pub fn load(path: &Path) -> Loaded {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Loaded {
                settings: Settings::default(),
                problem: None,
            }
        }
        Err(error) => {
            return Loaded {
                settings: Settings::default(),
                problem: Some(format!(
                    "settings_read_failed path={} error={error}",
                    path.display()
                )),
            }
        }
    };
    let document = match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(document) => document,
        Err(error) => {
            return Loaded {
                settings: Settings::default(),
                problem: Some(format!(
                    "settings_parse_problem path={} error={error}",
                    path.display()
                )),
            }
        }
    };
    let (settings, ignored) = from_document(&document);
    Loaded {
        settings,
        problem: ignored.map(|key| format!("settings_value_ignored key={key}")),
    }
}

/// Parse a document leniently: each preference falls back on its own.
pub fn from_json(text: &str) -> Settings {
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(document) => from_document(&document).0,
        Err(_) => Settings::default(),
    }
}

/// Write the preferences back, keeping every part of the file this version does
/// not know about.
///
/// The file is rewritten through a temporary file in the same directory so an
/// interrupted write cannot leave a half-written `config.json` behind: either
/// the old file or the new one survives.
pub fn save(path: &Path, settings: &Settings) -> std::io::Result<()> {
    // Start from what is on disk so unknown keys and unreadable values that a
    // newer build wrote are not thrown away by an older one.
    let mut document = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::Value::Object(serde_json::Map::new()));

    let root = document
        .as_object_mut()
        .expect("a JSON object was ensured above");
    let overlay = root
        .entry("overlay")
        .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
    if !overlay.is_object() {
        // A non-object `overlay` value was already ignored on load; replacing it
        // is how the user gets a usable file again.
        *overlay = serde_json::Value::Object(serde_json::Map::new());
    }
    overlay
        .as_object_mut()
        .expect("an object was ensured above")
        .insert(
            "blur".to_string(),
            serde_json::Value::Bool(settings.overlay.blur),
        );

    let text = serde_json::to_string_pretty(&document)
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, format!("{text}\n"))?;
    std::fs::rename(&temporary, path)
}

/// Read every known preference, reporting the first key whose value was
/// unusable so the caller can log it.
fn from_document(document: &serde_json::Value) -> (Settings, Option<&'static str>) {
    let mut settings = Settings::default();
    let mut ignored = None;
    match document
        .get("overlay")
        .and_then(|overlay| overlay.get("blur"))
    {
        None => {}
        Some(value) => match value.as_bool() {
            Some(blur) => settings.overlay.blur = blur,
            None => ignored = Some("overlay.blur"),
        },
    }
    (settings, ignored)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "aim-anywhere-settings-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn missing_file_keeps_defaults() {
        let dir = temp_dir("missing");
        let loaded = load(&dir.join("config.json"));
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.settings.overlay.blur);
        assert!(loaded.problem.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unusable_value_falls_back_while_valid_values_apply() {
        // A string where a boolean belongs is unusable: keep the default.
        let settings = from_json(r#"{ "overlay": { "blur": "sometimes" } }"#);
        assert!(settings.overlay.blur);

        // Broken JSON as a whole is unusable: keep every default.
        assert_eq!(from_json("{ not json"), Settings::default());
        // A wrong shape at the top level is unusable too.
        assert_eq!(from_json(r#"{ "overlay": 7 }"#), Settings::default());
    }

    #[test]
    fn unusable_values_are_reported_by_name() {
        let dir = temp_dir("report");
        let path = dir.join("config.json");
        std::fs::write(&path, r#"{ "overlay": { "blur": "sometimes" } }"#).expect("write config");
        let loaded = load(&path);
        assert!(loaded.settings.overlay.blur);
        assert_eq!(
            loaded.problem.as_deref(),
            Some("settings_value_ignored key=overlay.blur")
        );
        std::fs::write(&path, "{ not json").expect("write config");
        let loaded = load(&path);
        assert!(loaded
            .problem
            .as_deref()
            .is_some_and(|problem| problem.starts_with("settings_parse_problem ")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn valid_value_is_applied() {
        let settings = from_json(r#"{ "overlay": { "blur": false }, "unknown": 1 }"#);
        assert!(!settings.overlay.blur);

        let dir = temp_dir("valid");
        let path = dir.join("config.json");
        std::fs::write(&path, r#"{ "overlay": { "blur": false } }"#).expect("write config");
        let loaded = load(&path);
        assert!(!loaded.settings.overlay.blur);
        assert!(loaded.problem.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_preference_survives_a_reload() {
        let dir = temp_dir("save-roundtrip");
        let path = dir.join("config.json");
        save(
            &path,
            &Settings {
                overlay: OverlaySettings { blur: false },
            },
        )
        .expect("write config");
        let loaded = load(&path);
        assert!(!loaded.settings.overlay.blur);
        assert!(loaded.problem.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_keeps_preferences_this_version_does_not_know() {
        let dir = temp_dir("save-preserve");
        let path = dir.join("config.json");
        std::fs::write(
            &path,
            r#"{ "overlay": { "blur": true, "future": 7 }, "other": "kept" }"#,
        )
        .expect("write config");
        save(
            &path,
            &Settings {
                overlay: OverlaySettings { blur: false },
            },
        )
        .expect("rewrite config");
        let text = std::fs::read_to_string(&path).expect("read config");
        let document: serde_json::Value = serde_json::from_str(&text).expect("valid json");
        assert_eq!(document["overlay"]["blur"], serde_json::json!(false));
        assert_eq!(document["overlay"]["future"], serde_json::json!(7));
        assert_eq!(document["other"], serde_json::json!("kept"));
        // No temporary file is left behind.
        assert!(!dir.join("config.json.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_over_a_damaged_file_writes_a_usable_one() {
        let dir = temp_dir("save-damaged");
        let path = dir.join("config.json");
        std::fs::write(&path, "{ not json").expect("write damaged config");
        save(
            &path,
            &Settings {
                overlay: OverlaySettings { blur: false },
            },
        )
        .expect("rewrite config");
        let loaded = load(&path);
        assert!(!loaded.settings.overlay.blur);
        assert!(loaded.problem.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unwritable_target_reports_an_error_and_leaves_no_half_file() {
        // A file where the parent directory should be makes `create_dir_all`
        // fail, which is the portable stand-in for a read-only directory.
        let dir = temp_dir("save-unwritable");
        let blocker = dir.join("notes.txt");
        std::fs::write(&blocker, "occupied").expect("write blocker");
        let path = blocker.join("config.json");
        let result = save(
            &path,
            &Settings {
                overlay: OverlaySettings { blur: false },
            },
        );
        assert!(result.is_err());
        assert!(!path.with_extension("json.tmp").exists());
        assert!(!path.exists());
        assert_eq!(
            std::fs::read_to_string(&blocker).expect("blocker intact"),
            "occupied"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn data_dir_override_wins() {
        // Path resolution is exercised through an explicit override so the test
        // does not depend on the host's own profile directory.
        std::env::set_var(crate::paths::DATA_DIR_ENV, "/tmp/aim-anywhere-profile");
        let config = crate::paths::config_path().expect("override resolves");
        let database = crate::paths::database_path().expect("override resolves");
        std::env::remove_var(crate::paths::DATA_DIR_ENV);
        assert_eq!(config, Path::new("/tmp/aim-anywhere-profile/config.json"));
        assert_eq!(database, Path::new("/tmp/aim-anywhere-profile/sessions.db"));
    }
}
