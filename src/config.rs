mod profiles;
pub use profiles::{ProfileChange, Profiles};

use std::{
    env, fs,
    io::{self, ErrorKind, Write},
    path::{Path, PathBuf},
};

use serde::Deserialize;
use serde_saphyr::Spanned;
use tempfile::NamedTempFile;

use crate::i18n::{self, Language, Text};

#[derive(Default, Deserialize)]
pub struct Config {
    appearance: Option<Spanned<Appearance>>,
}

#[derive(Deserialize)]
struct Appearance {
    theme: Option<Spanned<Theme>>,
    language: Option<Spanned<Language>>,
    layout: Option<Spanned<Layout>>,
    tabs: Option<Spanned<Layout>>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    #[default]
    Vertical,
    Horizontal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub theme: Theme,
    pub language: Language,
    pub layout: Layout,
    pub tabs: Layout,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            language: Language::default(),
            layout: Layout::Vertical,
            tabs: Layout::Horizontal,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Setting {
    Theme(Theme),
    Language(Language),
    Layout(Layout),
    Tabs(Layout),
}

pub fn error_message(error: &io::Error) -> Text {
    match error.kind() {
        ErrorKind::InvalidData => i18n::CHECK_CONFIG,
        _ => i18n::WRITE_FAILED,
    }
}

impl Config {
    fn directory() -> io::Result<PathBuf> {
        let home = env::home_dir().ok_or_else(|| io::Error::other("Missing home directory"))?;
        Ok(home.join(".config/opsman"))
    }

    pub fn load() -> io::Result<Self> {
        Self::load_from(&Self::directory()?)
    }

    pub fn settings(&self) -> Settings {
        let defaults = Settings::default();
        let Some(appearance) = &self.appearance else {
            return defaults;
        };
        let a = &appearance.value;
        Settings {
            theme: a.theme.as_ref().map_or(defaults.theme, |t| t.value),
            language: a.language.as_ref().map_or(defaults.language, |l| l.value),
            layout: a.layout.as_ref().map_or(defaults.layout, |l| l.value),
            tabs: a.tabs.as_ref().map_or(defaults.tabs, |t| t.value),
        }
    }

    fn load_from(directory: &Path) -> io::Result<Self> {
        let path = directory.join("config.yaml");
        let yaml = match fs::read_to_string(&path) {
            Ok(yaml) => yaml,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                fs::create_dir_all(directory)?;
                let mut file = fs::File::create_new(&path)?;
                file.write_all(
                    b"appearance:\n  theme: light\n  language: ru\n  layout: vertical\n  tabs: horizontal\n",
                )?;
                return Ok(Self::default());
            }
            Err(error) => return Err(error),
        };
        Ok(Self::parse(&yaml)?.value)
    }

    fn parse(yaml: &str) -> io::Result<Spanned<Self>> {
        serde_saphyr::from_str(yaml).map_err(|_| ErrorKind::InvalidData.into())
    }
}

impl Setting {
    pub fn apply(self, settings: &mut Settings) {
        match self {
            Self::Theme(theme) => settings.theme = theme,
            Self::Language(language) => settings.language = language,
            Self::Layout(layout) => settings.layout = layout,
            Self::Tabs(tabs) => settings.tabs = tabs,
        }
    }

    pub fn save(self) -> io::Result<()> {
        self.save_in(&Config::directory()?)
    }

    fn save_in(self, directory: &Path) -> io::Result<()> {
        let path = directory.join("config.yaml").canonicalize()?;
        let mut yaml = fs::read_to_string(&path)?;
        let config = Config::parse(&yaml)?;
        let appearance = config.value.appearance.as_ref();
        let (key, name, current) = match self {
            Self::Theme(theme) => (
                "theme",
                match theme {
                    Theme::Light => "light",
                    Theme::Dark => "dark",
                },
                appearance
                    .and_then(|a| a.value.theme.as_ref())
                    .map(|v| v.referenced),
            ),
            Self::Language(language) => (
                "language",
                match language {
                    Language::Ru => "ru",
                    Language::En => "en",
                },
                appearance
                    .and_then(|a| a.value.language.as_ref())
                    .map(|v| v.referenced),
            ),
            Self::Layout(layout) | Self::Tabs(layout) => {
                let (key, current) = if matches!(self, Self::Tabs(_)) {
                    ("tabs", appearance.and_then(|a| a.value.tabs.as_ref()))
                } else {
                    ("layout", appearance.and_then(|a| a.value.layout.as_ref()))
                };
                let name = match layout {
                    Layout::Vertical => "vertical",
                    Layout::Horizontal => "horizontal",
                };
                (key, name, current.map(|v| v.referenced))
            }
        };
        // Edit only the parsed value, preserving comments and unrelated settings.
        let invalid = || io::Error::from(ErrorKind::InvalidData);
        if let Some(location) = current {
            let span = location.span();
            let start = span.byte_offset().ok_or_else(invalid)? as usize;
            let end = start + span.byte_len().ok_or_else(invalid)? as usize;
            if yaml.get(start..end).ok_or_else(invalid)? == name {
                return Ok(());
            }
            yaml.replace_range(start..end, name);
        } else {
            let (location, entry) = match appearance {
                Some(a) => (a.referenced, format!("{key}: {name}")),
                None => (config.referenced, format!("appearance: {{{key}: {name}}}")),
            };
            let start = location.span().byte_offset().ok_or_else(invalid)? as usize;
            if yaml.get(start..).ok_or_else(invalid)?.starts_with('{') {
                yaml.insert_str(start + 1, &format!("{entry}, "));
            } else {
                let indent = " ".repeat(location.column().saturating_sub(1) as usize);
                yaml.insert_str(start, &format!("{entry}\n{indent}"));
            }
        }
        let updated = Config::parse(&yaml)?.value;
        let mut expected = config.value.settings();
        self.apply(&mut expected);
        if updated.settings() != expected {
            return Err(invalid());
        }
        let mut file = NamedTempFile::new_in(path.parent().ok_or_else(invalid)?)?;
        file.write_all(yaml.as_bytes())?;
        file.persist(path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_light_config_once_and_respects_user_changes() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().join("opsman");
        let path = directory.join("config.yaml");
        let load = || Config::load_from(&directory).unwrap().settings().theme;
        assert_eq!(load(), Theme::Light);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "appearance:\n  theme: light\n  language: ru\n  layout: vertical\n  tabs: horizontal\n"
        );
        assert_eq!(load(), Theme::Light);

        let dark = "# custom settings\nappearance:\n  theme: dark\n";
        fs::write(&path, dark).unwrap();
        assert_eq!(load(), Theme::Dark);
        assert_eq!(fs::read_to_string(path).unwrap(), dark);
    }

    #[test]
    fn switching_themes_preserves_unrelated_yaml() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path();
        let path = directory.join("config.yaml");
        let yaml = "# Тема\nother: {theme: light}\nappearance:\n  theme: light # active\n";
        fs::write(&path, yaml).unwrap();
        Setting::Theme(Theme::Dark).save_in(directory).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            yaml.replace("light #", "dark #")
        );
        assert_eq!(
            Config::load_from(directory).unwrap().settings().theme,
            Theme::Dark
        );
        Setting::Theme(Theme::Light).save_in(directory).unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), yaml);
    }

    #[test]
    fn adds_missing_theme_and_updates_quoted_values() {
        let temp = tempfile::tempdir().unwrap();
        for yaml in [
            "{}",
            "other: 1\n",
            "appearance: {}",
            "appearance:\n  font: mono\n",
            "appearance: {theme: 'light'}",
        ] {
            fs::write(temp.path().join("config.yaml"), yaml).unwrap();
            Setting::Theme(Theme::Dark).save_in(temp.path()).unwrap();
            assert_eq!(
                Config::load_from(temp.path()).unwrap().settings().theme,
                Theme::Dark
            );
        }
    }

    #[test]
    fn language_and_theme_are_saved_independently() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let path = dir.join("config.yaml");
        for yaml in [
            "appearance:\n  theme: dark # Тема\nother: {language: ru}\n",
            "appearance: {theme: dark, language: 'ru'} # Тема\nother: {language: ru}\n",
        ] {
            fs::write(&path, yaml).unwrap();
            assert_eq!(
                Config::load_from(dir).unwrap().settings().language,
                Language::Ru
            );
            Setting::Language(Language::En).save_in(dir).unwrap();
            let config = Config::load_from(dir).unwrap().settings();
            assert_eq!((config.theme, config.language), (Theme::Dark, Language::En));
            Setting::Theme(Theme::Light).save_in(dir).unwrap();
            let config = Config::load_from(dir).unwrap().settings();
            assert_eq!(
                (config.theme, config.language),
                (Theme::Light, Language::En)
            );
            Setting::Language(Language::Ru).save_in(dir).unwrap();
            assert_eq!(
                Config::load_from(dir).unwrap().settings().language,
                Language::Ru
            );
            assert!(
                fs::read_to_string(&path)
                    .unwrap()
                    .ends_with("# Тема\nother: {language: ru}\n")
            );
        }
    }

    #[test]
    fn layout_defaults_to_vertical_and_preserves_existing_preferences() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let path = dir.join("config.yaml");
        let load = || Config::load_from(dir).unwrap().settings();
        for yaml in [
            "appearance:\n  language: en\n  theme: dark # keep\n",
            "appearance: {theme: dark, language: en} # keep\n",
        ] {
            fs::write(&path, yaml).unwrap();
            let old = load();
            assert_eq!(old.layout, Layout::Vertical);
            Setting::Layout(Layout::Horizontal).save_in(dir).unwrap();
            assert_eq!(
                load(),
                Settings {
                    layout: Layout::Horizontal,
                    ..old
                }
            );
            Setting::Layout(Layout::Vertical).save_in(dir).unwrap();
            assert_eq!(load(), old);
            assert!(fs::read_to_string(&path).unwrap().contains("# keep"));
        }
    }

    #[test]
    fn tabs_default_to_horizontal_and_do_not_change_details_layout() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let path = dir.join("config.yaml");
        fs::write(&path, "appearance:\n  layout: horizontal # keep\n").unwrap();
        let load = || Config::load_from(dir).unwrap().settings();
        let original = load();
        assert_eq!(original.tabs, Layout::Horizontal);
        Setting::Tabs(Layout::Vertical).save_in(dir).unwrap();
        assert_eq!(
            load(),
            Settings {
                tabs: Layout::Vertical,
                ..original
            }
        );
        Setting::Tabs(Layout::Horizontal).save_in(dir).unwrap();
        assert_eq!(load(), original);
        assert!(fs::read_to_string(path).unwrap().contains("# keep"));
    }

    #[test]
    fn invalid_config_is_not_overwritten() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("config.yaml");
        for invalid in [
            "appearance: [",
            "appearance: {theme: unknown}",
            "appearance: {language: xx}",
            "appearance: {layout: diagonal}",
            "appearance: {tabs: diagonal}",
        ] {
            fs::write(&path, invalid).unwrap();
            assert!(Config::load_from(temp.path()).is_err());
            assert!(Setting::Theme(Theme::Dark).save_in(temp.path()).is_err());
            assert!(
                Setting::Layout(Layout::Horizontal)
                    .save_in(temp.path())
                    .is_err()
            );
            assert!(
                Setting::Language(Language::En)
                    .save_in(temp.path())
                    .is_err()
            );
            assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
        }
    }
}
