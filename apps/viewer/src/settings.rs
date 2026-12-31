//! The view choices the viewer remembers between runs: 2D or 3D, and dark or
//! light. They are kept in a local file, [DEFAULT_PATH], and nowhere else.

use std::{fs, io, path::Path, path::PathBuf};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// Local settings file, relative to the working directory. Git ignores it.
pub const DEFAULT_PATH: &str = "config/viewer-settings.toml";

/// The remembered choices. The defaults are the 2D plan in dark colours.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Show the room in 3D instead of the 2D plan.
    pub three_d: bool,
    /// Use the light colours instead of the dark ones.
    pub light: bool,
}

impl Settings {
    /// Reads the settings. A missing file gives the defaults, and so does one
    /// that cannot be used, with a warning: a choice is never worth refusing
    /// to start for.
    fn load(path: &Path) -> Self {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) => {
                if err.kind() != io::ErrorKind::NotFound {
                    warn!("could not read {}: {err}", path.display());
                }
                return Self::default();
            }
        };
        toml::from_str(&text).unwrap_or_else(|err| {
            warn!("ignoring {}: {err}", path.display());
            Self::default()
        })
    }

    fn save(self, path: &Path) -> io::Result<()> {
        let text = toml::to_string(&self).map_err(io::Error::other)?;
        let note = "# View choices the viewer remembers. Not committed; safe to delete.\n";
        fs::write(path, format!("{note}{text}"))
    }
}

/// Loads the settings at startup and saves every change.
pub struct SettingsPlugin {
    path: PathBuf,
}

impl SettingsPlugin {
    /// Keeps the settings in the file at `path`.
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl Plugin for SettingsPlugin {
    fn build(&self, app: &mut App) {
        let settings = Settings::load(&self.path);
        let path = self.path.clone();
        let mut saved = settings;
        app.insert_resource(settings)
            .add_systems(Last, move |settings: Res<Settings>| {
                if *settings == saved {
                    return;
                }
                // Not retried every frame when it fails, only at the next change.
                saved = *settings;
                if let Err(err) = settings.save(&path) {
                    warn!("could not save {}: {err}", path.display());
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(path: &Path) -> App {
        let mut app = App::new();
        app.add_plugins(SettingsPlugin::new(path.to_owned()));
        app.update();
        app
    }

    #[test]
    fn choices_survive_a_restart_and_a_bad_file_gives_the_defaults() {
        let name = format!("cc-viewer-settings-{}.toml", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_file(&path);

        let mut first = start(&path);
        assert_eq!(*first.world().resource::<Settings>(), Settings::default());
        assert!(!path.exists(), "nothing to save yet");
        let chosen = Settings {
            three_d: true,
            light: true,
        };
        *first.world_mut().resource_mut::<Settings>() = chosen;
        first.update();
        assert_eq!(*start(&path).world().resource::<Settings>(), chosen);

        // A choice missing from the file keeps its default.
        fs::write(&path, "three_d = true").unwrap();
        let partly = *start(&path).world().resource::<Settings>();
        assert!(partly.three_d && !partly.light);
        fs::write(&path, "three_d = 'maybe'").unwrap();
        let bad = *start(&path).world().resource::<Settings>();
        assert_eq!(bad, Settings::default());
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_folder_that_does_not_exist_only_loses_the_memory() {
        let mut app = start(Path::new("/nonexistent/viewer-settings.toml"));
        app.world_mut().resource_mut::<Settings>().three_d = true;
        app.update();
        assert!(app.world().resource::<Settings>().three_d);
    }
}
