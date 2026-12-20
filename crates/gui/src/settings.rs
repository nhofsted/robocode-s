// SPDX-License-Identifier: EPL-2.0

//! The options (the gear's page), saved as JSON in the platform's config directory:
//! `$XDG_CONFIG_HOME/robocode-s/gui.json` (else `~/.config/…`) on Linux,
//! `~/Library/Application Support/robocode-s/gui.json` on macOS and
//! `%APPDATA%\robocode-s\gui.json` on Windows; `ROBOCODES_GUI_CONFIG` overrides it.

use robocode_s_runner::Sandbox;
use rumble_core::ids::Division;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The options. Missing fields take their defaults, so older files still load.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Folders scanned for robot jars. Not saved while it is the default (the sample
    /// robots of the installation), so that moving or upgrading the installation
    /// doesn't leave a stale folder in the file.
    #[serde(skip_serializing_if = "is_default_folders")]
    pub robot_folders: Vec<PathBuf>,
    /// What robots run in, by name (`--sandbox`, ADR 0019); see [`Settings::sandbox`].
    pub sandbox: String,
    /// Keep robot JVMs started between battles, so the next battle's robots start sooner
    /// (about 90 MB of memory each while they wait; see `runner::pool`).
    pub warm_hosts: bool,
    /// Listen for robots started by an IDE's debugger while the app is open, on this port
    /// of 127.0.0.1 (design §10, `crate::ide`).
    pub ide_listen: bool,
    pub ide_port: u16,
    /// Draw each robot's radar scan arc.
    pub scan_arcs: bool,
    /// Bullets in the robots' bullet colours rather than all in one.
    pub colored_bullets: bool,
    /// The rest of the view options (see `view::Style`).
    pub robot_names: bool,
    pub robot_energy: bool,
    pub explosions: bool,
    pub ground: bool,
    pub sentry_border: bool,
    pub rates: bool,
    /// Classic's sound effects (off by default, as in classic), and their volume (0 to 1).
    pub sound: bool,
    pub volume: f32,
    /// The defaults for new battles.
    pub classic: bool,
    pub rounds: i32,
    pub width: i32,
    pub height: i32,
    pub rules: Rules,
    /// New battles start paused, at their first turn.
    pub start_paused: bool,
    /// The robots in the battle when the app last had them ("In the battle"), so the
    /// next start begins with them. Robots from an IDE are left out: their connections
    /// end with the app.
    pub robots: Vec<String>,
    /// The last battle watched (Watch Battle, Remote Server): its address. Its token is
    /// not saved.
    pub watch: String,
    /// Its certificate's fingerprint (`sha256:...`), if it was given; empty: none.
    pub watch_fingerprint: String,
    /// The energy and CPU graphs show the whole battle rather than the round.
    pub graphs_battle: bool,
    /// The most frames a second the animations draw; 0 for the display's refresh rate
    /// (see [`crate::pace`]).
    pub frame_rate: u32,
    /// The tanks wander behind the pages (`crate::backdrop`); off, the backdrop stands
    /// still.
    pub background: bool,
    /// The Run Rumble page's choices (`rumble` in the file).
    pub rumble: RumbleSettings,
    /// Look for a newer release once a day (crate::update).
    pub check_updates: bool,
    /// The colours robots gave their tanks in the battles seen, by robot (see
    /// [`RobotColors`]), so that the loading screen shows them before they are set again.
    #[serde(skip_serializing_if = "RobotColors::is_empty")]
    pub robot_colors: RobotColors,
}

/// A tank's body, gun and radar colours.
pub type TankColors = [crate::sprites::Rgb; 3];

/// The tank colours robots were seen with, by robot: its name without the suffix of a
/// robot that is in a battle more than once (`jk.mega.DrussGT 3.1.16`, `sample.Fire`), or
/// a team's name for its first member. Saved as `"#rrggbb #rrggbb #rrggbb"` per robot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RobotColors(BTreeMap<String, TankColors>);

impl RobotColors {
    /// At most this many robots are remembered.
    const LIMIT: usize = 2000;

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The colours of the robot (or team) called `name`, as a battle or the robot list
    /// names it; else those of another version of it.
    pub fn get(&self, name: &str) -> Option<TankColors> {
        let key = colors_key(name);
        if let Some(&colors) = self.0.get(key) {
            return Some(colors);
        }
        let class = class_of(key);
        self.0
            .iter()
            .find(|(k, _)| class_of(k) == class)
            .map(|(_, &c)| c)
    }

    /// Remembers `colors` for `name`; true when that changed anything.
    pub fn set(&mut self, name: &str, colors: TankColors) -> bool {
        let key = colors_key(name);
        if key.is_empty() || self.0.get(key) == Some(&colors) {
            return false;
        }
        if self.0.len() >= Self::LIMIT && !self.0.contains_key(key) {
            // Full (unlikely): forget another version of it, else any one.
            let class = class_of(key);
            let drop = self
                .0
                .keys()
                .find(|k| class_of(k) == class)
                .or_else(|| self.0.keys().next())
                .cloned();
            if let Some(drop) = drop {
                self.0.remove(&drop);
            }
        }
        self.0.insert(key.to_string(), colors);
        true
    }

    /// Forgets `name`'s colours (it no longer sets any); true when it had some.
    pub fn forget(&mut self, name: &str) -> bool {
        self.0.remove(colors_key(name)).is_some()
    }
}

/// `name` without a duplicate's suffix (`sample.Fire (2)` is `sample.Fire`).
fn colors_key(name: &str) -> &str {
    let name = name.trim();
    if let Some(open) = name.rfind(" (")
        && let Some(n) = name[open + 2..].strip_suffix(')')
        && !n.is_empty()
        && n.bytes().all(|b| b.is_ascii_digit())
    {
        return &name[..open];
    }
    name
}

/// A robot's class name, without its version.
fn class_of(name: &str) -> &str {
    name.split(' ').next().unwrap_or(name)
}

impl Serialize for RobotColors {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|(name, colors)| {
            let hex = colors
                .map(|[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}"))
                .join(" ");
            (name, hex)
        }))
    }
}

impl<'de> Deserialize<'de> for RobotColors {
    /// Entries that don't parse are dropped, so that one bad entry doesn't lose the file.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = BTreeMap::<String, String>::deserialize(deserializer)?;
        let parse = |text: &str| -> Option<TankColors> {
            let mut parts = text.split_whitespace().map(|hex| {
                let hex = hex.strip_prefix('#').filter(|h| h.len() == 6)?;
                let v = u32::from_str_radix(hex, 16).ok()?;
                Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
            });
            let colors = [parts.next()??, parts.next()??, parts.next()??];
            parts.next().is_none().then_some(colors)
        };
        Ok(Self(
            raw.into_iter()
                .filter_map(|(name, text)| Some((name, parse(&text)?)))
                .collect(),
        ))
    }
}

/// The Run Rumble page's choices (docs/rumble-backend.md §13.7).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RumbleSettings {
    /// The rumble's address; empty: the token file's, else the public one
    /// ([`crate::rumble::DEFAULT_SERVER`]). `ROBOCODES_RUMBLE_SERVER` overrides it.
    pub server: String,
    /// Battles at once; none: the client's default (`rumble_client::contributor::default_slots`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parallel: Option<usize>,
    /// The divisions offered, by name (`1v1`, `masked`, `melee`).
    pub divisions: Vec<String>,
    /// Masked was chosen or dropped by hand. Settings from before Masked (0.2.10) don't have
    /// it, and there Masked follows 1v1.
    #[serde(default)]
    pub masked_chosen: bool,
    /// The user agreed to run the rumble's robots without a sandbox (sandbox `none`).
    pub unsandboxed_consent: bool,
}

impl Default for RumbleSettings {
    fn default() -> Self {
        Self {
            server: String::new(),
            parallel: None,
            divisions: Division::ALL.iter().map(|d| d.to_string()).collect(),
            masked_chosen: false,
            unsandboxed_consent: false,
        }
    }
}

impl RumbleSettings {
    /// The divisions chosen (unknown names are dropped).
    pub fn divisions(&self) -> Vec<Division> {
        let named = |d: Division| self.divisions.iter().any(|n| *n == d.to_string());
        Division::ALL
            .into_iter()
            .filter(|&d| {
                named(d)
                    || (d == Division::Masked && !self.masked_chosen && named(Division::OneVsOne))
            })
            .collect()
    }

    /// Chooses or drops a division.
    pub fn set_division(&mut self, division: Division, on: bool) {
        if division == Division::Masked {
            self.masked_chosen = true;
        }
        let name = division.to_string();
        self.divisions.retain(|n| *n != name);
        if on {
            self.divisions.push(name);
        }
    }
}

#[allow(clippy::ptr_arg)] // the signature serde's `skip_serializing_if` wants
fn is_default_folders(folders: &Vec<PathBuf>) -> bool {
    *folders == [robocode_s_runner::local::default_robot_dir()]
}

/// The battle rules besides the rounds and the battlefield size (classic's `BattleRules`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub gun_cooling_rate: f64,
    /// Turns without damage before the robots lose energy.
    pub inactivity_time: i64,
    pub hide_enemy_names: bool,
    /// With `hide_enemy_names`: made-up robot names instead of `#<index>` (ADR 0033).
    pub pseudonyms: bool,
    pub sentry_border: i32,
}

impl Default for Rules {
    fn default() -> Self {
        let rules = robocode_s_engine::BattleRules::default();
        Self {
            gun_cooling_rate: rules.gun_cooling_rate,
            inactivity_time: rules.inactivity_time,
            hide_enemy_names: rules.hide_enemy_names,
            pseudonyms: rules.pseudonyms,
            sentry_border: rules.sentry_border_size,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            // The samples of the release archive or of a built source tree, as
            // `Environment::from_env` assumes.
            robot_folders: vec![robocode_s_runner::local::default_robot_dir()],
            sandbox: Sandbox::default().name().into(),
            warm_hosts: true,
            ide_listen: true,
            ide_port: robocode_s_server::ide::DEFAULT_PORT,
            scan_arcs: false,
            colored_bullets: true,
            robot_names: true,
            robot_energy: true,
            explosions: true,
            ground: true,
            sentry_border: true,
            rates: false,
            sound: false,
            volume: 0.7,
            classic: false,
            rounds: 10,
            width: 800,
            height: 600,
            rules: Rules::default(),
            start_paused: false,
            robots: [
                "sample.Fire",
                "sample.Walls",
                "sample.Crazy",
                "sample.SpinBot",
            ]
            .map(String::from)
            .into(),
            watch: "localhost:7654".into(),
            watch_fingerprint: String::new(),
            graphs_battle: false,
            frame_rate: 0,
            background: true,
            rumble: RumbleSettings::default(),
            check_updates: true,
            robot_colors: RobotColors::default(),
        }
    }
}

impl Settings {
    /// The settings file, if the platform has a config directory; `ROBOCODES_GUI_CONFIG`
    /// names another file.
    pub fn path() -> Option<PathBuf> {
        let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
        if let Some(file) = var("ROBOCODES_GUI_CONFIG") {
            return Some(file.into());
        }
        let dir = if cfg!(windows) {
            var("APPDATA").map(PathBuf::from)
        } else if cfg!(target_os = "macos") {
            var("HOME").map(|h| Path::new(&h).join("Library/Application Support"))
        } else {
            var("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| var("HOME").map(|h| Path::new(&h).join(".config")))
        }?;
        Some(dir.join("robocode-s").join("gui.json"))
    }

    /// The saved settings; the defaults when there are none. A file that can't be read is
    /// reported and left alone (it is overwritten on the next change).
    pub fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text).unwrap_or_else(|e| {
                eprintln!("robocode-s-gui: ignoring {}: {e}", path.display());
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    fn parse(text: &str) -> Result<Self, serde_json::Error> {
        let mut settings: Self = serde_json::from_str(text)?;
        settings.find_samples(&robocode_s_runner::local::default_robot_dir());
        Ok(settings)
    }

    /// Points a source tree's sample folder at `samples`, this program's: files written
    /// before the default folder was left out of them name it, and an installation has
    /// its samples elsewhere.
    fn find_samples(&mut self, samples: &Path) {
        let source = Path::new(robocode_s_runner::local::SOURCE_ROBOTS);
        for folder in &mut self.robot_folders {
            if folder == source {
                *folder = samples.to_path_buf();
            }
        }
        let mut seen = std::collections::HashSet::new();
        self.robot_folders.retain(|f| seen.insert(f.clone()));
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path().ok_or("no config directory (HOME is not set)")?;
        let fail = |e: std::io::Error| format!("{}: {e}", path.display());
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(fail)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        // Written aside and then moved over the file, so that a crash while writing never
        // leaves half a file (which would load as the defaults).
        let mut aside = path.clone().into_os_string();
        aside.push(".tmp");
        std::fs::write(&aside, text + "\n").map_err(fail)?;
        std::fs::rename(&aside, &path).map_err(fail)
    }

    /// The sandbox chosen, if this platform has it (a file from another one may name one
    /// it doesn't); else the platform's default.
    pub fn sandbox(&self) -> Sandbox {
        self.sandbox.parse().unwrap_or_default()
    }

    /// Where the robots are: per robot folder its `.jar` files, then the folder itself if
    /// it holds class files (an IDE's output, read in place as classic's development
    /// path); a folder entry may also name a jar. Then `extra` (from
    /// `ROBOCODES_ROBOT_JARS`). Each once, jars sorted.
    pub fn robot_paths(&self, extra: &[PathBuf]) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        for folder in &self.robot_folders {
            let contents = Contents::of(folder);
            paths.extend(contents.jars);
            if contents.classes {
                paths.push(folder.clone());
            }
        }
        paths.extend(extra.iter().cloned());
        let mut seen = std::collections::HashSet::new();
        paths.retain(|p| seen.insert(p.clone()));
        paths
    }
}

/// What a robot folder holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contents {
    /// The `.jar` files in it (not in its subfolders), sorted.
    pub jars: Vec<PathBuf>,
    /// Class files in it or below: a class folder.
    pub classes: bool,
}

impl Contents {
    /// What `folder` holds; nothing if it can't be read. A jar named as a folder holds
    /// itself.
    pub fn of(folder: &Path) -> Self {
        if is_jar(folder) && folder.is_file() {
            return Self {
                jars: vec![folder.to_path_buf()],
                classes: false,
            };
        }
        let Ok(entries) = std::fs::read_dir(folder) else {
            return Self::default();
        };
        let mut jars: Vec<PathBuf> = entries
            .filter_map(|e| Some(e.ok()?.path()))
            .filter(|p| is_jar(p) && p.is_file())
            .collect();
        jars.sort();
        Self {
            jars,
            classes: has_classes(folder),
        }
    }
}

/// Whether there is a `.class` file in `folder` or a few levels below (its packages),
/// looking at a bounded number of entries so that a large folder stays quick. Hidden
/// folders are skipped.
fn has_classes(folder: &Path) -> bool {
    const DEPTH: usize = 8;
    const ENTRIES: usize = 20_000;
    let mut seen = 0;
    let mut stack = vec![(folder.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > ENTRIES {
                return false;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                let hidden = entry.file_name().to_string_lossy().starts_with('.');
                if depth < DEPTH && !hidden {
                    stack.push((path, depth + 1));
                }
            } else if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("class"))
            {
                return true;
            }
        }
    }
    false
}

fn is_jar(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("jar"))
}

/// `ROBOCODES_ROBOT_JARS`: extra robot jars and class folders (a path list), as for
/// `robocode-s battle`.
pub fn env_jars() -> Vec<PathBuf> {
    env_paths("ROBOCODES_ROBOT_JARS")
}

/// The paths in environment variable `name` (a path list); none when it isn't set.
pub fn env_paths(name: &str) -> Vec<PathBuf> {
    std::env::var_os(name)
        .map(|v| {
            std::env::split_paths(&v)
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_take_defaults() {
        let s = Settings::parse(r#"{"scan_arcs": true, "rounds": 3}"#).unwrap();
        assert!(s.scan_arcs);
        assert_eq!(s.rounds, 3);
        assert_eq!(s.width, Settings::default().width);
        assert_eq!(s.robot_folders, Settings::default().robot_folders);
        assert_eq!(s.rules.inactivity_time, 450);
        assert_eq!(s.sandbox(), Sandbox::default());
    }

    #[test]
    fn the_default_robot_folder_is_not_saved() {
        let text = serde_json::to_string(&Settings::default()).unwrap();
        assert!(!text.contains("robot_folders"), "{text}");
        let s = Settings::parse(&text).unwrap();
        assert_eq!(s.robot_folders, Settings::default().robot_folders);
        let changed = Settings {
            robot_folders: vec!["/mine".into()],
            ..Settings::default()
        };
        let text = serde_json::to_string(&changed).unwrap();
        assert!(text.contains("/mine"), "{text}");
    }

    #[test]
    fn a_source_trees_sample_folder_becomes_the_installations() {
        let mut s = Settings {
            robot_folders: vec![
                "robots/samples/build/libs".into(),
                "/mine".into(),
                "/install/robots".into(),
            ],
            ..Settings::default()
        };
        s.find_samples(Path::new("/install/robots"));
        assert_eq!(
            s.robot_folders,
            [PathBuf::from("/install/robots"), "/mine".into()]
        );
    }

    #[test]
    fn a_sandbox_this_platform_lacks_gives_the_default() {
        let s = Settings::parse(r#"{"sandbox": "chroot"}"#).unwrap();
        assert_eq!(s.sandbox(), Sandbox::default());
        let s = Settings::parse(r#"{"sandbox": "none"}"#).unwrap();
        assert_eq!(s.sandbox(), Sandbox::None);
    }

    #[test]
    fn round_trips() {
        let s = Settings {
            robot_folders: vec!["/robots".into(), "more".into()],
            sandbox: "none".into(),
            warm_hosts: false,
            ide_listen: false,
            ide_port: 9000,
            scan_arcs: true,
            colored_bullets: false,
            robot_names: false,
            robot_energy: true,
            explosions: false,
            ground: true,
            sentry_border: false,
            rates: true,
            sound: true,
            volume: 0.25,
            classic: true,
            rounds: 35,
            width: 1000,
            height: 1000,
            rules: Rules {
                gun_cooling_rate: 0.2,
                inactivity_time: 900,
                hide_enemy_names: true,
                pseudonyms: true,
                sentry_border: 150,
            },
            start_paused: true,
            robots: vec!["sample.Fire".into(), "sample.Fire".into()],
            watch: "server:7654".into(),
            watch_fingerprint: format!("sha256:{}", ["0F"; 32].join(":")),
            graphs_battle: true,
            frame_rate: 60,
            background: false,
            rumble: RumbleSettings {
                server: "https://dev.example".into(),
                parallel: Some(3),
                divisions: vec!["melee".into()],
                masked_chosen: true,
                unsandboxed_consent: true,
            },
            check_updates: false,
            robot_colors: {
                let mut c = RobotColors::default();
                c.set(
                    "sample.Fire",
                    [[255, 153, 0], [255, 153, 0], [255, 255, 255]],
                );
                c
            },
        };
        let text = serde_json::to_string(&s).unwrap();
        assert_eq!(Settings::parse(&text).unwrap(), s);
    }

    #[test]
    fn robot_colors_are_one_line_each_by_robot_and_version() {
        let mut c = RobotColors::default();
        let fire = [[255, 153, 0], [255, 153, 0], [255, 255, 255]];
        let druss = [[1, 2, 3], [4, 5, 6], [7, 8, 9]];
        assert!(c.set("sample.Fire (2)", fire));
        assert!(!c.set("sample.Fire", fire));
        assert!(c.set("jk.mega.DrussGT 3.1.16", druss));
        let s = Settings {
            robot_colors: c.clone(),
            ..Settings::default()
        };
        let text = serde_json::to_string(&s).unwrap();
        assert!(
            text.contains(r##""sample.Fire":"#ff9900 #ff9900 #ffffff""##),
            "{text}"
        );
        assert_eq!(Settings::parse(&text).unwrap().robot_colors, c);
        assert_eq!(c.get("sample.Fire (3)"), Some(fire));
        assert_eq!(c.get("jk.mega.DrussGT 3.1.16"), Some(druss));
        // Another version: the colours of the one seen.
        assert_eq!(c.get("jk.mega.DrussGT 3.2"), Some(druss));
        assert_eq!(c.get("jk.mega.Druss"), None);
        assert_eq!(c.get("sample.Walls"), None);
        let mut forgotten = c.clone();
        assert!(forgotten.forget("sample.Fire (1)"));
        assert!(!forgotten.forget("sample.Fire"));
        assert_eq!(forgotten.get("sample.Fire"), None);
        // A bad entry is dropped, the rest kept.
        let s = Settings::parse(
            r##"{"robot_colors": {"a.B": "#zzzzzz #000000 #000000", "c.D": "#010203 #040506 #070809", "e.F": "#000000"}}"##,
        )
        .unwrap();
        assert_eq!(s.robot_colors.get("c.D"), Some(druss));
        assert_eq!(s.robot_colors.get("a.B"), None);
        assert_eq!(s.robot_colors.get("e.F"), None);
        // None seen: not in the file.
        let text = serde_json::to_string(&Settings::default()).unwrap();
        assert!(!text.contains("robot_colors"), "{text}");
    }

    #[test]
    fn a_duplicates_suffix_is_left_out_of_the_colors_key() {
        assert_eq!(colors_key("sample.Fire (12)"), "sample.Fire");
        assert_eq!(colors_key("a.B 1.0 (2)"), "a.B 1.0");
        assert_eq!(colors_key("a.B (beta)"), "a.B (beta)");
        assert_eq!(colors_key("a.B ()"), "a.B ()");
    }

    #[test]
    fn the_rumble_settings_are_a_camel_case_object_with_defaults() {
        let s = Settings::parse(r#"{"rumble": {"unsandboxedConsent": true}}"#).unwrap();
        assert!(s.rumble.unsandboxed_consent);
        assert_eq!(s.rumble.divisions(), Division::ALL);
        assert_eq!(s.rumble.parallel, None);
        let text = serde_json::to_string(&s).unwrap();
        assert!(text.contains(r#""unsandboxedConsent":true"#), "{text}");
        assert!(!text.contains("parallel"), "{text}");
        // Old files without the object take the defaults.
        let old = Settings::parse("{}").unwrap();
        assert_eq!(old.rumble, RumbleSettings::default());
    }

    #[test]
    fn divisions_are_chosen_and_dropped_by_name() {
        let mut r = RumbleSettings::default();
        r.set_division(Division::Melee, false);
        assert_eq!(r.divisions, ["1v1", "masked"]);
        r.set_division(Division::Melee, true);
        r.set_division(Division::Melee, true);
        assert_eq!(r.divisions(), Division::ALL);
        r.divisions = vec!["bogus".into(), "melee".into()];
        assert_eq!(r.divisions(), [Division::Melee]);
    }

    #[test]
    fn masked_follows_1v1_in_settings_from_before_it() {
        let old = Settings::parse(r#"{"rumble": {"divisions": ["1v1", "melee"]}}"#).unwrap();
        assert_eq!(old.rumble.divisions(), Division::ALL);
        let melee = Settings::parse(r#"{"rumble": {"divisions": ["melee"]}}"#).unwrap();
        assert_eq!(melee.rumble.divisions(), [Division::Melee]);
        // Dropped by hand, it stays dropped.
        let mut r = old.rumble;
        r.set_division(Division::Masked, false);
        assert_eq!(r.divisions(), [Division::OneVsOne, Division::Melee]);
        let text = serde_json::to_string(&r).unwrap();
        assert!(text.contains(r#""maskedChosen":true"#), "{text}");
    }

    #[test]
    fn finds_the_jars_in_the_folders() {
        let dir = std::env::temp_dir().join(format!("robocode-s-gui-jars-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        for f in ["b.jar", "a.JAR", "notes.txt", "sub/c.jar"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        let s = Settings {
            robot_folders: vec![dir.clone(), dir.join("missing"), dir.join("sub/c.jar")],
            ..Settings::default()
        };
        let extra = [dir.join("b.jar"), PathBuf::from("/elsewhere/d.jar")];
        assert_eq!(
            s.robot_paths(&extra),
            vec![
                dir.join("a.JAR"),
                dir.join("b.jar"),
                dir.join("sub/c.jar"),
                PathBuf::from("/elsewhere/d.jar"),
            ]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn finds_class_folders() {
        let dir =
            std::env::temp_dir().join(format!("robocode-s-gui-classes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["out/my/pkg", "empty/a", "hidden/.cache"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        for f in ["out/r.jar", "out/my/pkg/Bot.class", "hidden/.cache/X.class"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        let s = Settings {
            robot_folders: vec![dir.join("out"), dir.join("empty"), dir.join("hidden")],
            ..Settings::default()
        };
        assert_eq!(
            s.robot_paths(&[]),
            vec![dir.join("out/r.jar"), dir.join("out")]
        );
        assert!(Contents::of(&dir.join("out")).classes);
        assert_eq!(Contents::of(&dir.join("empty")), Contents::default());
        assert_eq!(Contents::of(&dir.join("hidden")), Contents::default());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
