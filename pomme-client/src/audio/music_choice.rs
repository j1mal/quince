//! Which song plays where, as Biome Music has it: songs of like biomes, of
//! caves, the night and water beside the biome's own, sooner after another,
//! fading in, and out once the place no longer fits.
//!
//! Its config isn't in the export, so these are its defaults.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::Deserialize;

use super::biome::{Music, Surroundings, UNDER_WATER};
use super::cave::CaveDetector;
use super::{AudioEngine, SoundCategory};

const MENU: &str = "biomemusic:music.menu";
/// What `stopPlaying` adds to the time until the next song.
const STOPPED_DELAY: i32 = 100;
/// A song plays at least this long before it fades out.
const SETTLE_TICKS: u32 = 300;
/// How loud a song starts, and how quiet it ends.
const QUIET: f32 = 0.1;

#[derive(Deserialize)]
struct Rule {
    /// What it multiplies the time between songs by.
    delay: f64,
    /// Songs by a part of the biome's name.
    named: BTreeMap<String, Vec<String>>,
    /// Songs by the biome's tag.
    tagged: BTreeMap<String, Vec<String>>,
}

static RULE: LazyLock<Option<Rule>> =
    LazyLock::new(|| crate::ui::pack_tooltips::section("music_choice"));

pub fn is_on() -> bool {
    RULE.is_some()
}

/// A vanilla delay between songs, as the pack has it.
pub fn delay(ticks: i32) -> i32 {
    RULE.as_ref()
        .map_or(ticks, |rule| scaled(ticks, rule.delay))
}

fn scaled(ticks: i32, by: f64) -> i32 {
    (f64::from(ticks) * by) as i32
}

/// The menu's song: one time in five the mod's own, if the pack has any.
pub fn menu_event(audio: &AudioEngine, vanilla: &'static str) -> &'static str {
    if is_on() && fastrand::i32(0..5) == 0 && has_sound(audio, MENU) {
        MENU
    } else {
        vanilla
    }
}

fn has_sound(audio: &AudioEngine, event: &str) -> bool {
    audio.sounds.has_sound(event)
}

/// What the choice goes by, beside the [`Surroundings`].
pub struct Scene<'a> {
    /// The biome's name, without its namespace.
    pub biome_name: &'a str,
    pub biome_tag: &'a dyn Fn(&str) -> bool,
    /// Whether a block closes a place in.
    pub closes: &'a dyn Fn([i32; 3]) -> bool,
    pub feet: [i32; 3],
    /// The first free height above the column one stands in.
    pub surface: i32,
    pub has_sky: bool,
    pub fixed_time: bool,
    pub day_time: u64,
    pub spectator: bool,
    /// A jukebox plays.
    pub record: bool,
}

/// `MusicEnvironment`, what the categories ask about.
#[derive(Clone, Copy, Default, PartialEq)]
struct Place {
    end: bool,
    nether: bool,
    overworld: bool,
    other: bool,
    cave: bool,
    night: bool,
    water: bool,
}

/// Songs are the same only from the same list: the mod compares objects.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Source {
    Category,
    Biome(u32),
    Listed,
}

#[derive(Clone, Debug, PartialEq)]
struct Track {
    source: Source,
    /// The list's name for [`Source::Listed`].
    list: String,
    music: Music,
}

impl Track {
    fn new(source: Source, list: &str, music: Music) -> Self {
        Self {
            source,
            list: list.to_owned(),
            music,
        }
    }
}

struct Fade {
    out: bool,
    gain: f32,
}

#[derive(Default)]
pub struct MusicChooser {
    caves: CaveDetector,
    place: Place,
    possible: Vec<Track>,
    last: Option<Track>,
    last_played: bool,
    /// The song last started, and for how long.
    started: Option<(Track, u32)>,
    fade: Option<Fade>,
    record: bool,
}

/// `MusicManager`'s own state.
pub struct Manager<'a> {
    pub current: &'a mut Option<String>,
    pub delay: &'a mut i32,
}

impl Manager<'_> {
    /// `stopPlaying`.
    fn stop(&mut self, audio: &mut AudioEngine) {
        audio.stop_music();
        *self.current = None;
        *self.delay = self.delay.wrapping_add(STOPPED_DELAY);
    }
}

impl MusicChooser {
    /// Before the manager's tick: a playing song's fade.
    pub fn fade(&mut self, audio: &mut AudioEngine, manager: &mut Manager, record: bool) {
        if record && !std::mem::replace(&mut self.record, record) {
            manager.stop(audio);
        }
        self.record = record;
        let Some((track, age)) = &mut self.started else {
            return;
        };
        *age = age.saturating_add(1);
        let (age, misfit) = (*age, !self.possible.contains(track));
        let volume = audio.volumes[SoundCategory::Music as usize];
        if let Some(fade) = &mut self.fade
            && (!fade.out || age > SETTLE_TICKS)
        {
            let (to, step) = if fade.out {
                (QUIET, -volume / 400.0)
            } else {
                (volume, volume / 400.0)
            };
            fade.gain = (fade.gain + step).min(volume);
            let (gain, done) = (fade.gain, (fade.gain - to).abs() < 0.01 || volume <= QUIET);
            let out = fade.out;
            audio.set_music_gain(gain);
            if done {
                self.fade = None;
                if out {
                    self.started = None;
                    manager.stop(audio);
                    *manager.delay /= 2;
                    return;
                }
                audio.set_music_gain(volume);
            }
        }
        let fades_out = self.fade.as_ref().is_some_and(|fade| fade.out);
        if misfit && !fades_out && fastrand::i32(0..20) == 0 {
            tracing::debug!("{} no longer fits, fading out", track.music.event);
            self.fade = Some(Fade {
                out: true,
                gain: volume,
            });
        }
    }

    /// The manager started what was chosen last.
    pub fn started(&mut self, audio: &AudioEngine) {
        self.started = self.last.clone().map(|track| (track, 0));
        if let Some((track, _)) = &self.started {
            tracing::debug!("Playing {} ({:?})", track.music.event, track.source);
        }
        self.fade = Some(Fade {
            out: false,
            gain: QUIET,
        });
        audio.set_music_gain(QUIET.min(audio.volumes[SoundCategory::Music as usize]));
    }

    /// `MusicChoice.chooseMusic`.
    pub fn choose(
        &mut self,
        audio: &AudioEngine,
        at: &Surroundings,
        scene: &Scene,
        biome_music: Option<&Music>,
        manager: &mut Manager,
    ) -> Option<Music> {
        let rule = RULE.as_ref()?;
        let in_cave = self.caves.tick(at, scene);
        let place = place(at, scene, in_cave);
        if std::mem::replace(&mut self.place, place) != place {
            *manager.delay /= 2;
        }
        let mut tracks = tracks(rule, at, scene, place, biome_music);
        tracks.retain(|track| {
            !track.music.event.starts_with("biomemusic:") || has_sound(audio, &track.music.event)
        });
        self.possible.clone_from(&tracks);
        if let Some(last) = &self.last
            && tracks.contains(last)
        {
            let plays = manager.current.as_deref() == Some(last.music.event.as_str());
            self.last_played |= plays;
            if !self.last_played || plays {
                return Some(last.music.clone());
            }
        }
        if let Some(last) = &self.last
            && tracks.iter().any(|track| track != last)
        {
            tracks.retain(|track| track != last);
        }
        if tracks.is_empty() {
            *manager.delay = 2400;
            return None;
        }
        let track = tracks.swap_remove(fastrand::usize(..tracks.len()));
        self.last_played = false;
        let music = track.music.clone();
        self.last = Some(track);
        Some(music)
    }
}

fn place(at: &Surroundings, scene: &Scene, cave: bool) -> Place {
    let end = at.dimension == "minecraft:the_end";
    let nether = at.dimension == "minecraft:the_nether";
    let overworld = at.dimension == "minecraft:overworld";
    Place {
        end,
        nether,
        overworld,
        other: !(end || nether || overworld),
        cave,
        night: scene.has_sky && !scene.fixed_time && scene.day_time % 24000 > 12600,
        water: at.under_water,
    }
}

/// Every song that fits, as often as it is likely.
fn tracks(
    rule: &Rule,
    at: &Surroundings,
    scene: &Scene,
    place: Place,
    biome_music: Option<&Music>,
) -> Vec<Track> {
    let mut all = Vec::new();
    let mut add = |times: usize, track: &Track| {
        all.extend(std::iter::repeat_n(track, times).cloned());
    };
    let song = |event: &str, source, list: &str| {
        Track::new(source, list, Music::game(event).sooner(rule.delay))
    };
    let category = |event: &str| song(event, Source::Category, "");
    if place.end {
        let end = Music::new("music.end", 6000, 24000, true).sooner(rule.delay);
        add(1, &Track::new(Source::Category, "", end));
        add(2, &category("biomemusic:music.end"));
    }
    if place.nether {
        add(2, &category("biomemusic:music.nether"));
    }
    let closed = place.end || place.nether || place.water;
    if place.night && !place.cave && !closed {
        add(2, &category("biomemusic:music.night"));
    }
    if place.cave && !closed {
        add(6, &category("biomemusic:music.cave"));
        for event in rule.named.get("cave").into_iter().flatten() {
            add(2, &song(event, Source::Listed, "cave"));
        }
    }
    if !closed {
        if at.creative {
            add(1, &category("music.creative"));
        }
        add(2, &category("music.game"));
        add(2, &category("biomemusic:music.game"));
    }
    if place.water && !place.end && !place.nether {
        add(3, &category(UNDER_WATER));
        add(2, &category("biomemusic:music.water"));
    }
    if let Some(music) = biome_music {
        let music = music.clone().sooner(rule.delay);
        add(5, &Track::new(Source::Biome(at.biome), "", music));
    }
    let tagged = rule.tagged.iter().filter(|(tag, _)| (scene.biome_tag)(tag));
    let named = rule.named.iter();
    // A cave's are in already, where it is one.
    let named = named.filter(|(part, _)| {
        scene.biome_name.contains(part.as_str())
            && !(part.as_str() == "cave" && place.cave && !closed)
    });
    for (list, events) in tagged.chain(named) {
        for event in events {
            add(2, &song(event, Source::Listed, list));
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::biome::BiomeSounds;

    fn rule() -> Rule {
        let file = include_str!("../../../modded/compat/biomemusic.json");
        let mut file: serde_json::Value = serde_json::from_str(file).unwrap();
        serde_json::from_value(file["music_choice"].take()).unwrap()
    }

    fn with<T>(run: impl FnOnce(&mut Surroundings, &mut Scene) -> T) -> T {
        let sounds = BiomeSounds::default();
        let mut at = Surroundings {
            biome: 1,
            sounds: Some(&sounds),
            eyes: crate::entity::components::Position::new(0.5, 65.62, 0.5),
            dimension: "minecraft:overworld",
            under_water: false,
            creative: false,
            light: &|_| (15, 0),
            scene: None,
        };
        let mut scene = Scene {
            biome_name: "plains",
            biome_tag: &|_| false,
            closes: &|_| false,
            feet: [0, 64, 0],
            surface: 64,
            has_sky: true,
            fixed_time: false,
            day_time: 6000,
            spectator: false,
            record: false,
        };
        run(&mut at, &mut scene)
    }

    fn count(tracks: &[Track], event: &str) -> usize {
        tracks.iter().filter(|t| t.music.event == event).count()
    }

    #[test]
    fn a_biomes_song_is_joined_by_those_of_its_name_and_tags() {
        with(|at, scene| {
            scene.biome_name = "desert";
            scene.biome_tag = &|tag| tag == "minecraft:is_hill";
            let own = Music::game("music.overworld.desert");
            let place = place(at, scene, false);
            let tracks = tracks(&rule(), at, scene, place, Some(&own));
            assert_eq!(count(&tracks, "music.overworld.desert"), 5 + 2);
            assert_eq!(count(&tracks, "music.overworld.jagged_peaks"), 2);
            assert_eq!(count(&tracks, "music.game"), 2);
            assert_eq!(count(&tracks, "biomemusic:music.night"), 0);
            assert_eq!(
                (tracks[0].music.min_delay, tracks[0].music.max_delay),
                (4200, 8400)
            );
        });
    }

    #[test]
    fn water_and_night_and_caves_shut_others_out() {
        with(|at, scene| {
            scene.day_time = 24000 + 13000;
            let night = place(at, scene, false);
            let songs = tracks(&rule(), at, scene, night, None);
            assert_eq!(count(&songs, "biomemusic:music.night"), 2);
            let cave = tracks(&rule(), at, scene, place(at, scene, true), None);
            assert_eq!(count(&cave, "biomemusic:music.night"), 0);
            assert_eq!(count(&cave, "music.overworld.lush_caves"), 2);
            at.under_water = true;
            let water = tracks(&rule(), at, scene, place(at, scene, true), None);
            assert_eq!(count(&water, UNDER_WATER), 3);
            assert_eq!(count(&water, "music.game"), 0);
        });
    }

    #[test]
    fn a_song_that_no_longer_fits_fades_out_and_the_next_comes_sooner() {
        let (mut audio, _events, _commands) = AudioEngine::for_test();
        let track = Track::new(Source::Biome(1), "", Music::game("music.game"));
        let mut chooser = MusicChooser {
            last: Some(track),
            ..Default::default()
        };
        chooser.started(&audio);
        let (mut current, mut delay) = (Some("music.game".to_owned()), 8400);
        let ticks = (1..5000).find(|_| {
            let mut manager = Manager {
                current: &mut current,
                delay: &mut delay,
            };
            chooser.fade(&mut audio, &mut manager, false);
            chooser.started.is_none()
        });
        // Its first 300 ticks are kept, and the fade takes 360 at most.
        assert!((600..1000).contains(&ticks.unwrap()), "{ticks:?}");
        assert!(current.is_none());
        assert_eq!(delay, (8400 + 100) / 2);
    }
}
