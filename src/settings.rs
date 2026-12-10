use std::path::PathBuf;

use anyhow::{Context, Result};
use serde_json::{json, Value};

use crate::appearance::Theme;
use crate::gemini::{Gemini, DEFAULT_MODEL};
use crate::key_store;

pub struct Settings {
    pub auto_correct: bool,
    pub zoom: f32,
    pub theme: Theme,
    pub model: String,
    pub instructions: String,
    pub key: String,
    pub key_notice: String,
}

impl Default for Settings {
    fn default() -> Self {
        let preferences: Value = preferences()
            .ok()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or(Value::Null);
        let (key, key_notice) = match key_path().and_then(|path| key_store::load(&path)) {
            Ok(Some(key)) => (key, "Key loaded from encrypted local storage.".into()),
            Ok(None) => (
                std::env::var("GEMINI_API_KEY").unwrap_or_default(),
                String::new(),
            ),
            Err(error) => (String::new(), format!("{error:#}")),
        };
        Self {
            auto_correct: preferences["autoCorrect"].as_bool().unwrap_or(false),
            theme: Theme::from_setting(preferences["theme"].as_str()),
            zoom: preferences["zoom"]
                .as_f64()
                .unwrap_or(1.0)
                .clamp(0.85, 1.35) as f32,
            model: preferences["model"]
                .as_str()
                .unwrap_or(DEFAULT_MODEL)
                .into(),
            instructions: preferences["instructions"]
                .as_str()
                .unwrap_or_default()
                .into(),
            key,
            key_notice,
        }
    }
}

impl Settings {
    pub fn gemini(&self) -> Result<Gemini> {
        Gemini::new(&self.key, &self.model, &self.instructions)
    }

    pub fn save_key(&mut self) -> Result<()> {
        key_store::save(&key_path()?, &self.key)?;
        self.key_notice = "Key saved in encrypted local storage.".into();
        Ok(())
    }

    pub fn forget_key(&mut self) -> Result<()> {
        key_store::forget(&key_path()?)?;
        self.key.clear();
        self.key_notice = "Local key removed.".into();
        Ok(())
    }

    pub fn save(&self) -> Result<()> {
        let path = preferences()?;
        let folder = path
            .parent()
            .context("App settings folder is unavailable")?;
        std::fs::create_dir_all(folder)?;
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        serde_json::to_writer_pretty(
            &mut file,
            &json!({
                "autoCorrect": self.auto_correct,
                "zoom": self.zoom,
                "theme": self.theme.setting(),
                "model": self.model,
                "instructions": self.instructions
            }),
        )?;
        file.persist(path).context("Could not save settings")?;
        Ok(())
    }
}

fn preferences() -> Result<PathBuf> {
    Ok(data_folder()?.join("settings.json"))
}

fn key_path() -> Result<PathBuf> {
    Ok(data_folder()?.join("gemini-key.dpapi"))
}

fn data_folder() -> Result<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os("LOCALAPPDATA").context("App settings folder is unavailable")?,
    )
    .join("Myanmar SRT"))
}
