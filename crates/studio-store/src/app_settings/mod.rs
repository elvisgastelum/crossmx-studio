//! App choices kept between starts.

use rusqlite::{OptionalExtension, params};

use crate::db::{Result, Store};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Theme {
    /// Follow the system light or dark mode.
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Font {
    /// The font of the crossmx system interface.
    #[default]
    UbuntuSans,
    Inter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowSize {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppSettings {
    pub theme: Theme,
    /// Language tag such as `es`, or `None` to follow the system.
    pub language: Option<String>,
    pub font: Font,
    /// Last window size, or `None` for the default size.
    pub window_size: Option<WindowSize>,
    /// Reader addresses the user typed, oldest first, without duplicates.
    pub saved_addresses: Vec<String>,
}

impl Theme {
    fn to_sql(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    fn from_sql(value: Option<&str>) -> Self {
        match value {
            Some("light") => Self::Light,
            Some("dark") => Self::Dark,
            _ => Self::System,
        }
    }
}

impl Font {
    fn to_sql(self) -> &'static str {
        match self {
            Self::UbuntuSans => "ubuntu-sans",
            Self::Inter => "inter",
        }
    }

    fn from_sql(value: Option<&str>) -> Self {
        match value {
            Some("inter") => Self::Inter,
            _ => Self::UbuntuSans,
        }
    }
}

impl Store {
    /// Stored settings. Missing or unknown values read as the default.
    pub fn app_settings(&self) -> Result<AppSettings> {
        let row = self
            .conn
            .query_row(
                "SELECT theme, language, font, window_width, window_height
                 FROM app_settings WHERE id = 1",
                [],
                |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, Option<i64>>(3)?,
                        row.get::<_, Option<i64>>(4)?,
                    ))
                },
            )
            .optional()?;
        let mut settings = AppSettings::default();
        if let Some((theme, language, font, width, height)) = row {
            settings.theme = Theme::from_sql(theme.as_deref());
            settings.language = language.filter(|language| !language.is_empty());
            settings.font = Font::from_sql(font.as_deref());
            settings.window_size = window_size(width, height);
        }
        let mut stmt = self
            .conn
            .prepare("SELECT address FROM saved_addresses ORDER BY position")?;
        settings.saved_addresses = stmt
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(settings)
    }

    /// Replaces every stored setting with `settings` in one transaction.
    /// Blank and repeated addresses are dropped, keeping the first.
    pub fn save_app_settings(&mut self, settings: &AppSettings) -> Result<()> {
        let tx = self.conn.transaction()?;
        let (width, height) = match settings.window_size {
            Some(size) => (Some(size.width), Some(size.height)),
            None => (None, None),
        };
        tx.execute(
            "INSERT INTO app_settings (id, theme, language, font, window_width, window_height)
             VALUES (1, ?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (id) DO UPDATE SET
                theme = excluded.theme,
                language = excluded.language,
                font = excluded.font,
                window_width = excluded.window_width,
                window_height = excluded.window_height",
            params![
                settings.theme.to_sql(),
                settings.language,
                settings.font.to_sql(),
                width,
                height
            ],
        )?;
        tx.execute("DELETE FROM saved_addresses", [])?;
        {
            let mut insert = tx.prepare(
                "INSERT INTO saved_addresses (address) VALUES (?1)
                 ON CONFLICT (address) DO NOTHING",
            )?;
            for address in &settings.saved_addresses {
                let address = address.trim();
                if !address.is_empty() {
                    insert.execute([address])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }
}

fn window_size(width: Option<i64>, height: Option<i64>) -> Option<WindowSize> {
    let width = u32::try_from(width?).ok().filter(|&w| w > 0)?;
    let height = u32::try_from(height?).ok().filter(|&h| h > 0)?;
    Some(WindowSize { width, height })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("studio.sqlite3")).unwrap();
        (dir, store)
    }

    fn sample() -> AppSettings {
        AppSettings {
            theme: Theme::Dark,
            language: Some("es".into()),
            font: Font::Inter,
            window_size: Some(WindowSize {
                width: 1280,
                height: 800,
            }),
            saved_addresses: vec!["192.168.1.20".into(), "reader.local".into()],
        }
    }

    #[test]
    fn a_new_store_has_the_defaults() {
        let (_dir, store) = store();
        assert_eq!(store.app_settings().unwrap(), AppSettings::default());
    }

    #[test]
    fn settings_survive_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("studio.sqlite3");
        let mut store = Store::open(&path).unwrap();
        store.save_app_settings(&sample()).unwrap();
        drop(store);
        let store = Store::open(&path).unwrap();
        assert_eq!(store.app_settings().unwrap(), sample());
    }

    #[test]
    fn saving_again_replaces_everything() {
        let (_dir, mut store) = store();
        store.save_app_settings(&sample()).unwrap();
        let next = AppSettings {
            saved_addresses: vec!["10.0.0.5".into()],
            ..AppSettings::default()
        };
        store.save_app_settings(&next).unwrap();
        assert_eq!(store.app_settings().unwrap(), next);
    }

    #[test]
    fn addresses_keep_their_order_without_blanks_or_repeats() {
        let (_dir, mut store) = store();
        let settings = AppSettings {
            saved_addresses: vec![
                "b.local".into(),
                " ".into(),
                "a.local".into(),
                " b.local ".into(),
            ],
            ..AppSettings::default()
        };
        store.save_app_settings(&settings).unwrap();
        assert_eq!(
            store.app_settings().unwrap().saved_addresses,
            ["b.local", "a.local"]
        );
    }

    #[test]
    fn unknown_or_invalid_values_read_as_defaults() {
        let (_dir, store) = store();
        store
            .conn
            .execute(
                "INSERT INTO app_settings (id, theme, language, font, window_width, window_height)
                 VALUES (1, 'sepia', '', 'comic', -5, 600)",
                [],
            )
            .unwrap();
        assert_eq!(store.app_settings().unwrap(), AppSettings::default());
    }
}
