use std::path::{Path, PathBuf};
use std::{env, fs, io};

const LANGUAGES: [&str; 3] = ["system", "en", "zh-CN"];
const APPEARANCES: [&str; 3] = ["system", "light", "dark"];

pub fn settings_path() -> Option<PathBuf> {
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|root| root.join("Velora").join("preferences.ini"))
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Preferences {
    pub language: i32,
    pub appearance: i32,
}

impl Preferences {
    pub fn translation(self, locale: Option<&str>) -> &'static str {
        let system_is_chinese = locale
            .and_then(|tag| tag.split(['-', '_']).next())
            .is_some_and(|base| base.eq_ignore_ascii_case("zh"));
        match self.language {
            0 if system_is_chinese => "zh-CN",
            2 => "zh-CN",
            _ => "en",
        }
    }

    pub fn parse(text: &str) -> Self {
        let mut result = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let index = |values: &[&str]| {
                values.iter().position(|&v| v == value.trim()).unwrap_or(0) as i32
            };
            match key.trim() {
                "language" => result.language = index(&LANGUAGES),
                "appearance" => result.appearance = index(&APPEARANCES),
                _ => {}
            }
        }
        result
    }

    fn encode(self) -> String {
        let language = LANGUAGES[self.language as usize];
        let appearance = APPEARANCES[self.appearance as usize];
        format!("language={language}\nappearance={appearance}\n")
    }

    pub fn save(self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, self.encode())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_uses_the_language_subtag_and_defaults_to_english() {
        let prefs = Preferences::default();
        for tag in ["zh", "zh-Hans-CN", "ZH_tw"] {
            assert_eq!(prefs.translation(Some(tag)), "zh-CN");
        }
        for tag in [None, Some("en-US"), Some("fr"), Some("zhx")] {
            assert_eq!(prefs.translation(tag), "en");
        }
    }

    #[test]
    fn explicit_choice_overrides_windows() {
        assert_eq!(
            Preferences::parse("language=en").translation(Some("zh-CN")),
            "en"
        );
        assert_eq!(
            Preferences::parse("language=zh-CN").translation(Some("en")),
            "zh-CN"
        );
    }

    #[test]
    fn unknown_values_do_not_discard_valid_settings() {
        let prefs = Preferences::parse("invalid\r\nlanguage=de\r\nappearance = dark\r\n");
        assert_eq!(prefs.language, 0);
        assert_eq!(prefs.appearance, 2);
    }

    #[test]
    fn preferences_round_trip() {
        for language in 0..3 {
            for appearance in 0..3 {
                let prefs = Preferences {
                    language,
                    appearance,
                };
                assert_eq!(Preferences::parse(&prefs.encode()), prefs);
            }
        }
    }
}
