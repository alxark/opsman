use std::{
    collections::BTreeMap,
    fs,
    io::{self, ErrorKind, Write},
    path::Path,
};

use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use super::Config;

#[derive(Default, Deserialize, Serialize, PartialEq)]
#[serde(transparent)]
pub struct Profiles(BTreeMap<String, BTreeMap<String, Profile>>);

#[derive(Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
struct Profile {
    hidden: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    display_name: Option<String>,
}

pub enum ProfileChange {
    Hidden(bool),
    DisplayName(String),
}

impl Profiles {
    pub fn load() -> io::Result<Self> {
        Self::read(&Config::directory()?)
    }

    fn read(dir: &Path) -> io::Result<Self> {
        let path = dir.join("profiles.yaml");
        match fs::read_to_string(&path) {
            Ok(yaml) => Self::parse(&yaml),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                fs::create_dir_all(dir)?;
                let mut file = NamedTempFile::new_in(dir)?;
                file.write_all(b"{}\n")?;
                file.persist_noclobber(path).map_err(|e| e.error)?;
                Ok(Self::default())
            }
            Err(error) => Err(error),
        }
    }

    fn parse(yaml: &str) -> io::Result<Self> {
        serde_saphyr::from_str(yaml).map_err(|_| ErrorKind::InvalidData.into())
    }

    fn get(&self, provider: &str, name: &str) -> Option<&Profile> {
        self.0.get(provider)?.get(name)
    }

    pub fn hidden(&self, provider: &str, name: &str) -> bool {
        self.get(provider, name).is_some_and(|p| p.hidden)
    }

    pub fn display_name<'a>(&'a self, provider: &str, name: &'a str) -> &'a str {
        self.get(provider, name)
            .and_then(|p| p.display_name.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(name)
    }

    pub fn save(provider: &str, name: &str, change: ProfileChange) -> io::Result<Self> {
        Self::save_in(&Config::directory()?, provider, name, change)
    }

    fn save_in(dir: &Path, provider: &str, name: &str, change: ProfileChange) -> io::Result<Self> {
        let mut profiles = Self::read(dir)?;
        let profile = profiles
            .0
            .entry(provider.into())
            .or_default()
            .entry(name.into())
            .or_default();
        match change {
            ProfileChange::Hidden(hidden) => profile.hidden = hidden,
            ProfileChange::DisplayName(value) => {
                let value = value.trim();
                profile.display_name =
                    (!value.is_empty() && value != name).then(|| value.to_owned());
            }
        }
        let yaml = serde_saphyr::to_string(&profiles).map_err(|_| ErrorKind::InvalidData)?;
        if Self::parse(&yaml)? != profiles {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut file = NamedTempFile::new_in(dir)?;
        file.write_all(yaml.as_bytes())?;
        file.persist(dir.join("profiles.yaml"))?;
        Ok(profiles)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ProfileChange::*;

    #[test]
    fn visibility_is_persistent_and_scoped_by_provider() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let name = "prod: west #1";
        assert!(!Profiles::read(path).unwrap().hidden("aws", name));
        assert!(path.join("profiles.yaml").is_file());
        Profiles::save_in(path, "aws", name, Hidden(true)).unwrap();
        let saved = Profiles::read(path).unwrap();
        assert!(saved.hidden("aws", name));
        assert!(!saved.hidden("kubernetes", name));
        Profiles::save_in(path, "kubernetes", name, Hidden(true)).unwrap();
        Profiles::save_in(path, "aws", name, Hidden(false)).unwrap();
        let saved = Profiles::read(path).unwrap();
        assert!(!saved.hidden("aws", name));
        assert!(saved.hidden("kubernetes", name));
    }

    #[test]
    fn invalid_profiles_are_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("profiles.yaml");
        fs::write(&file, "aws: [").unwrap();
        assert!(Profiles::save_in(dir.path(), "aws", "prod", Hidden(true)).is_err());
        assert_eq!(fs::read_to_string(file).unwrap(), "aws: [");
    }

    #[test]
    fn renaming_preserves_visibility_and_empty_name_resets_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        fs::write(
            path.join("profiles.yaml"),
            "aws:\n  prod:\n    hidden: true\n",
        )
        .unwrap();
        let saved =
            Profiles::save_in(path, "aws", "prod", DisplayName("  Прод: #1  ".into())).unwrap();
        assert!(saved.hidden("aws", "prod"));
        Profiles::save_in(path, "aws", "prod", Hidden(false)).unwrap();
        let saved = Profiles::read(path).unwrap();
        assert_eq!(saved.display_name("aws", "prod"), "Прод: #1");
        assert_eq!(saved.display_name("kubernetes", "prod"), "prod");
        let saved = Profiles::save_in(path, "aws", "prod", DisplayName(" ".into())).unwrap();
        assert_eq!(saved.display_name("aws", "prod"), "prod");
    }
}
