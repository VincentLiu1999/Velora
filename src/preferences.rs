use std::path::{Path, PathBuf};
use std::{env, fs, io};

const LANGUAGES: [&str; 3] = ["system", "en", "zh-CN"];
const APPEARANCES: [&str; 3] = ["system", "light", "dark"];

pub fn local_port(text: &str) -> Option<u16> {
    if text.is_empty() {
        return Some(0);
    }
    let port = text.parse::<u16>().ok()?;
    (port >= 1024 && port.to_string() == text).then_some(port)
}

pub fn settings_path() -> Option<PathBuf> {
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|root| root.join("Velora").join("preferences.ini"))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preferences {
    pub language: i32,
    pub appearance: i32,
    pub close_to_tray: bool,
    pub local_proxy_port: u16,
    pub auto_start_core: bool,
    pub auto_system_proxy: bool,
    pub check_on_launch: bool,
    pub include_previews: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: 0,
            appearance: 0,
            close_to_tray: false,
            local_proxy_port: 0,
            auto_start_core: true,
            auto_system_proxy: true,
            check_on_launch: false,
            include_previews: false,
        }
    }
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
                "close_to_tray" => result.close_to_tray = value.trim() == "true",
                "local_proxy_port" => {
                    result.local_proxy_port = local_port(value.trim()).unwrap_or(0)
                }
                "auto_start_core" => result.auto_start_core = value.trim() == "true",
                "auto_system_proxy" => result.auto_system_proxy = value.trim() == "true",
                "check_on_launch" => result.check_on_launch = value.trim() == "true",
                "include_previews" => result.include_previews = value.trim() == "true",
                _ => {}
            }
        }
        result
    }

    fn encode(self) -> String {
        let language = LANGUAGES[self.language as usize];
        let appearance = APPEARANCES[self.appearance as usize];
        format!(
            "language={language}\nappearance={appearance}\nclose_to_tray={}\nlocal_proxy_port={}\nauto_start_core={}\nauto_system_proxy={}\ncheck_on_launch={}\ninclude_previews={}\n",
            self.close_to_tray,
            self.local_proxy_port,
            self.auto_start_core,
            self.auto_system_proxy,
            self.check_on_launch,
            self.include_previews
        )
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
    fn new_and_legacy_preferences_enable_both_startup_options() {
        for text in ["", "language=en\nappearance=dark\n"] {
            let prefs = Preferences::parse(text);
            assert!(prefs.auto_start_core && prefs.auto_system_proxy);
        }
    }

    #[test]
    fn startup_options_are_independent_and_invalid_values_fail_closed() {
        for (core, proxy) in [(false, true), (true, false), (false, false)] {
            let prefs = Preferences {
                auto_start_core: core,
                auto_system_proxy: proxy,
                ..Preferences::default()
            };
            assert_eq!(Preferences::parse(&prefs.encode()), prefs);
        }
        let prefs = Preferences::parse("auto_start_core=invalid\nauto_system_proxy=\n");
        assert!(!prefs.auto_start_core && !prefs.auto_system_proxy);
    }

    #[test]
    fn update_requests_and_preview_releases_are_opt_in() {
        for text in ["language=en", "check_on_launch=bad\ninclude_previews=yes"] {
            let p = Preferences::parse(text);
            assert!(!p.check_on_launch && !p.include_previews);
        }
        for check_on_launch in [false, true] {
            for include_previews in [false, true] {
                let p = Preferences {
                    check_on_launch,
                    include_previews,
                    ..Default::default()
                };
                assert_eq!(Preferences::parse(&p.encode()), p);
            }
        }
    }

    #[test]
    fn closing_to_the_tray_requires_an_explicit_opt_in() {
        for text in [
            "",
            "language=en",
            "close_to_tray=yes",
            "close_to_tray=false",
        ] {
            assert!(!Preferences::parse(text).close_to_tray);
        }
        let prefs = Preferences::parse("close_to_tray=true\nauto_start_core=false\nlanguage=zh-CN");
        assert!(prefs.close_to_tray && !prefs.auto_start_core);
        assert_eq!(Preferences::parse(&prefs.encode()), prefs);
    }

    #[test]
    fn local_port_is_automatic_unless_a_valid_fixed_port_was_saved() {
        assert_eq!(local_port(""), Some(0));
        assert_eq!(Preferences::parse("language=en").local_proxy_port, 0);
        for bad in [
            "0",
            "1",
            "1023",
            "65536",
            "-1",
            "+7890",
            "07890",
            "7 890",
            "１２３４",
            "bad",
        ] {
            assert_eq!(local_port(bad), None);
            assert_eq!(
                Preferences::parse(&format!("local_proxy_port={bad}")).local_proxy_port,
                0
            );
        }
        for port in [1024, 7890, 65535] {
            let prefs = Preferences::parse(&format!("local_proxy_port={port}\nlanguage=en"));
            assert_eq!(prefs.local_proxy_port, port);
            assert_eq!(Preferences::parse(&prefs.encode()), prefs);
        }
    }

    #[test]
    fn preferences_round_trip() {
        for language in 0..3 {
            for appearance in 0..3 {
                let prefs = Preferences {
                    language,
                    appearance,
                    ..Preferences::default()
                };
                assert_eq!(Preferences::parse(&prefs.encode()), prefs);
            }
        }
    }
}
