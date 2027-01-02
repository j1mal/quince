//! What a biome sounds like on servers older than environment attributes
//! (1.21.11), which sync it in the biome's `effects`: the loop, the additions
//! and the cave mood of 1.20.1's `BiomeAmbientSoundsHandler`, and the music
//! its `MusicManager` picks.
// TODO: 1.21.4 to 1.21.10 sync a weighted list of music, read as none here.

use glam::{DVec3, dvec3};
use simdnbt::owned::NbtCompound;

use super::music_choice::{Manager, MusicChooser, Scene};
use super::{Attenuation, AudioEngine, CATEGORY_AMBIENT, PlayingSound, SoundRef};
use crate::entity::components::Position;

/// `BiomeAmbientSoundsHandler.LOOP_SOUND_CROSS_FADE_TIME`.
const CROSS_FADE_TICKS: i32 = 40;
/// `SKY_MOOD_RECOVERY_RATE`.
const SKY_MOOD_RECOVERY: f32 = 0.001;
pub(super) const UNDER_WATER: &str = "music.under_water";
/// Bounds what a server can make the mood search and the delays do.
const MAX_EXTENT: i32 = 64;

/// `AmbientMoodSettings`.
#[derive(Clone, Debug, PartialEq)]
struct Mood {
    event: String,
    tick_delay: i32,
    search_extent: i32,
    offset: f64,
}

/// A biome's sounds, or nothing of each it has none of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BiomeSounds {
    ambient_loop: Option<String>,
    mood: Option<Mood>,
    /// The event and its chance each tick.
    additions: Option<(String, f64)>,
    music: Option<Music>,
}

/// Vanilla `Music`.
#[derive(Clone, Debug, PartialEq)]
pub struct Music {
    pub(super) event: String,
    pub(super) min_delay: i32,
    pub(super) max_delay: i32,
    replace_current: bool,
}

impl Music {
    pub(super) fn new(event: &str, min_delay: i32, max_delay: i32, replace_current: bool) -> Self {
        Self {
            event: event.to_owned(),
            min_delay,
            max_delay,
            replace_current,
        }
    }

    /// `Musics.createGameMusic`.
    pub(super) fn game(event: &str) -> Self {
        Self::new(event, 12000, 24000, false)
    }

    /// With its delays multiplied.
    pub(super) fn sooner(mut self, by: f64) -> Self {
        for delay in [&mut self.min_delay, &mut self.max_delay] {
            *delay = (f64::from(*delay) * by) as i32;
        }
        self
    }
}

/// `SoundEvent.CODEC`: an event's name, or one with its own range.
fn event(compound: &NbtCompound, key: &str) -> Option<String> {
    let name = compound
        .string(key)
        .or_else(|| compound.compound(key)?.string("sound_id"))?;
    Some(name.to_string())
}

impl BiomeSounds {
    /// The sounds of a synced `biome`; `None` for one described the new way.
    pub fn read(biome: &NbtCompound) -> Option<Self> {
        let effects = biome.compound("effects")?;
        // The old codec required it, and the new one moved it out.
        effects.int("fog_color")?;
        let mood = effects.compound("mood_sound").and_then(|mood| {
            Some(Mood {
                event: event(mood, "sound")?,
                tick_delay: mood.int("tick_delay")?.max(1),
                search_extent: mood.int("block_search_extent")?.clamp(0, MAX_EXTENT),
                offset: mood.double("offset")?,
            })
        });
        let additions = effects
            .compound("additions_sound")
            .and_then(|added| Some((event(added, "sound")?, added.double("tick_chance")?)));
        let music = effects.compound("music").and_then(|music| {
            let min_delay = music.int("min_delay")?.max(0);
            Some(Music {
                event: event(music, "sound")?,
                min_delay,
                max_delay: music.int("max_delay")?.max(min_delay),
                replace_current: music.byte("replace_current_music")? != 0,
            })
        });
        Some(Self {
            ambient_loop: event(effects, "ambient_sound"),
            mood,
            additions,
            music,
        })
    }
}

/// Where the player is, for what it hears.
pub struct Surroundings<'a> {
    pub biome: u32,
    /// `None` when the server doesn't describe biomes the old way.
    pub sounds: Option<&'a BiomeSounds>,
    pub eyes: Position,
    pub dimension: &'a str,
    /// Under water in a biome with `plays_underwater_music`.
    pub under_water: bool,
    pub creative: bool,
    /// The sky and block light at a position.
    pub light: &'a dyn Fn([i32; 3]) -> (u8, u8),
    /// What a pack that chooses its music goes by.
    pub scene: Option<&'a Scene<'a>>,
}

struct Loop {
    biome: u32,
    sound: PlayingSound,
    /// `LoopSoundInstance.fadeTime` and `fadeDirection`.
    fade: i32,
    fading_in: bool,
}

/// `BiomeAmbientSoundsHandler` and `MusicManager`.
pub struct BiomeAudio {
    biome: Option<u32>,
    loops: Vec<Loop>,
    moodiness: f32,
    current_music: Option<String>,
    next_song_delay: i32,
    chooser: MusicChooser,
}

impl Default for BiomeAudio {
    fn default() -> Self {
        Self {
            biome: None,
            loops: Vec::new(),
            moodiness: 0.0,
            current_music: None,
            next_song_delay: 100,
            chooser: MusicChooser::default(),
        }
    }
}

impl BiomeAudio {
    /// `SoundManager.stop` and a new player's handler, as a level is left. The
    /// music manager outlives it and picks its next song in its own time.
    pub fn leave_level(&mut self, audio: &mut AudioEngine) {
        audio.stop_music();
        for playing in self.loops.drain(..) {
            audio.stop(playing.sound.id);
        }
        self.biome = None;
        self.moodiness = 0.0;
    }

    pub fn tick(&mut self, audio: &mut AudioEngine, at: &Surroundings) {
        let Some(sounds) = at.sounds else {
            return;
        };
        self.tick_loops(audio, at, sounds.ambient_loop.as_deref());
        if let Some((event, chance)) = &sounds.additions
            && fastrand::f64() < *chance
        {
            audio.play_world_sound(
                &SoundRef::from_id(event),
                CATEGORY_AMBIENT,
                at.eyes,
                1.0,
                1.0,
                fastrand::u64(..),
            );
        }
        if let Some(mood) = &sounds.mood
            && let Some(pos) = self.tick_mood(mood, at)
        {
            audio.play_world_sound(
                &SoundRef::from_id(&mood.event),
                CATEGORY_AMBIENT,
                pos,
                1.0,
                1.0,
                fastrand::u64(..),
            );
        }
        let music = situational_music(at, sounds, self.current_music.as_deref());
        let Some(scene) = at.scene else {
            self.tick_music(audio, &music, false);
            return;
        };
        let mut manager = Manager {
            current: &mut self.current_music,
            delay: &mut self.next_song_delay,
        };
        self.chooser.fade(audio, &mut manager, scene.record);
        let own = sounds.music.as_ref();
        let chosen = self.chooser.choose(audio, at, scene, own, &mut manager);
        if self.tick_music(audio, &chosen.unwrap_or(music), scene.record) {
            self.chooser.started(audio);
        }
    }

    fn tick_loops(&mut self, audio: &AudioEngine, at: &Surroundings, event: Option<&str>) {
        if self.biome.replace(at.biome) != Some(at.biome) {
            for playing in &mut self.loops {
                playing.fade = playing.fade.min(CROSS_FADE_TICKS);
                playing.fading_in = false;
            }
            let again = self.loops.iter_mut().find(|l| l.biome == at.biome);
            if let Some(playing) = again {
                playing.fade = playing.fade.max(0);
                playing.fading_in = true;
            } else if let Some(event) = event {
                let started = audio.play_looping_sound(
                    &SoundRef::from_id(event),
                    CATEGORY_AMBIENT,
                    at.eyes,
                    // A silent one is refused a source.
                    1.0 / CROSS_FADE_TICKS as f32,
                    1.0,
                    Attenuation::None,
                );
                self.loops.extend(started.map(|sound| Loop {
                    biome: at.biome,
                    sound,
                    fade: 0,
                    fading_in: true,
                }));
            }
        }
        self.loops.retain_mut(|playing| {
            if playing.fade < 0 {
                audio.stop(playing.sound.id);
                return false;
            }
            playing.fade += if playing.fading_in { 1 } else { -1 };
            let volume = (playing.fade as f32 / CROSS_FADE_TICKS as f32).clamp(0.0, 1.0);
            audio.update_sound(&playing.sound, at.eyes, volume, 1.0);
            true
        });
    }

    /// Looks at one block nearby, the dark ones adding up to the place a mood
    /// sound comes from.
    fn tick_mood(&mut self, mood: &Mood, at: &Surroundings) -> Option<Position> {
        let near = |c: f64| {
            let offset = fastrand::i32(0..mood.search_extent * 2 + 1) - mood.search_extent;
            (c + f64::from(offset)).floor() as i32
        };
        let block = [near(at.eyes.x), near(at.eyes.y), near(at.eyes.z)];
        let (sky, block_light) = (at.light)(block);
        if sky > 0 {
            self.moodiness -= f32::from(sky) / 15.0 * SKY_MOOD_RECOVERY;
        } else {
            self.moodiness -= (f32::from(block_light) - 1.0) / mood.tick_delay as f32;
        }
        if self.moodiness < 1.0 {
            self.moodiness = self.moodiness.max(0.0);
            return None;
        }
        self.moodiness = 0.0;
        let centre = block.map(|c| f64::from(c) + 0.5);
        let towards: DVec3 = DVec3::from(centre) - dvec3(at.eyes.x, at.eyes.y, at.eyes.z);
        let distance = towards.length();
        Some(at.eyes + towards / distance.max(1.0e-6) * (distance + mood.offset))
    }

    /// `MusicManager.tick`, and whether it started a song; a `muted` one is
    /// over at once.
    fn tick_music(&mut self, audio: &mut AudioEngine, music: &Music, muted: bool) -> bool {
        if let Some(current) = &self.current_music {
            if music.event != *current && music.replace_current {
                audio.stop_music();
                self.next_song_delay = fastrand::i32(0..=music.min_delay / 2);
            }
            if !audio.music_plays() {
                self.current_music = None;
                let delay = fastrand::i32(music.min_delay..=music.max_delay);
                self.next_song_delay = self.next_song_delay.min(delay);
            }
        }
        self.next_song_delay = self.next_song_delay.min(music.max_delay);
        if self.current_music.is_none() {
            self.next_song_delay = self.next_song_delay.saturating_sub(1);
            if self.next_song_delay <= 0 {
                let plays = !muted && audio.play_music(&music.event);
                self.current_music = Some(music.event.clone());
                self.next_song_delay = i32::MAX;
                return plays;
            }
        }
        false
    }
}

/// `Minecraft.getSituationalMusic`, but for what a screen or a boss bar picks.
// TODO: the dragon's music, which the boss bar's `play_music` flag starts.
fn situational_music(at: &Surroundings, sounds: &BiomeSounds, current: Option<&str>) -> Music {
    match at.dimension {
        "minecraft:the_end" => Music::new("music.end", 6000, 24000, true),
        _ if at.under_water || current == Some(UNDER_WATER) => Music::game(UNDER_WATER),
        dimension if at.creative && dimension != "minecraft:the_nether" => {
            Music::game("music.creative")
        }
        _ => sounds
            .music
            .clone()
            .unwrap_or_else(|| Music::game("music.game")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{AudioCommand, SoundsIndex};

    /// The effects BoP's visceral heap syncs, as 1.20.1 writes them.
    fn heap() -> NbtCompound {
        let mut mood = NbtCompound::new();
        mood.insert("sound", "minecraft:ambient.soul_sand_valley.mood");
        mood.insert("tick_delay", 6000);
        mood.insert("block_search_extent", 8);
        mood.insert("offset", 2.0_f64);
        let mut additions = NbtCompound::new();
        additions.insert("sound", "minecraft:ambient.crimson_forest.additions");
        additions.insert("tick_chance", 0.0111_f64);
        let mut music = NbtCompound::new();
        music.insert("sound", "biomesoplenty:music.nether.visceral_heap");
        music.insert("min_delay", 12000);
        music.insert("max_delay", 24000);
        music.insert("replace_current_music", 0_i8);
        let mut ambient = NbtCompound::new();
        ambient.insert("sound_id", "minecraft:ambient.nether_wastes.loop");
        let mut effects = NbtCompound::new();
        effects.insert("fog_color", 0x601F18);
        effects.insert("ambient_sound", ambient);
        effects.insert("mood_sound", mood);
        effects.insert("additions_sound", additions);
        effects.insert("music", music);
        let mut biome = NbtCompound::new();
        biome.insert("effects", effects);
        biome
    }

    fn at<'a>(
        sounds: &'a BiomeSounds,
        light: &'a dyn Fn([i32; 3]) -> (u8, u8),
    ) -> Surroundings<'a> {
        let feet = Position::new(0.5, 40.0, 0.5);
        Surroundings {
            biome: 3,
            sounds: Some(sounds),
            eyes: feet + dvec3(0.0, 1.62, 0.0),
            dimension: "minecraft:the_nether",
            under_water: false,
            creative: true,
            light,
            scene: None,
        }
    }

    #[test]
    fn effects_read_as_the_biomes_sounds() {
        let sounds = BiomeSounds::read(&heap()).unwrap();
        assert_eq!(
            sounds.ambient_loop.as_deref(),
            Some("minecraft:ambient.nether_wastes.loop")
        );
        assert_eq!(sounds.mood.as_ref().unwrap().search_extent, 8);
        assert_eq!(sounds.additions.as_ref().unwrap().1, 0.0111);
        let music = situational_music(&at(&sounds, &|_| (0, 0)), &sounds, None);
        assert_eq!(
            music,
            Music::game("biomesoplenty:music.nether.visceral_heap")
        );

        // Later versions sync colours alone.
        let mut new = NbtCompound::new();
        new.insert("effects", NbtCompound::new());
        assert_eq!(BiomeSounds::read(&new), None);
    }

    #[test]
    fn a_dark_place_builds_a_mood_and_a_lit_one_calms_it() {
        let sounds = BiomeSounds::read(&heap()).unwrap();
        let mood = sounds.mood.clone().unwrap();
        let mut ambience = BiomeAudio::default();
        let dark = at(&sounds, &|_| (0, 0));
        let ticks = (1..).find(|_| ambience.tick_mood(&mood, &dark).is_some());
        // One in 6000 a tick, give or take the float's rounding.
        assert!((5990..6010).contains(&ticks.unwrap()), "{ticks:?}");
        ambience.moodiness = 0.5;
        let lit = at(&sounds, &|_| (0, 15));
        assert!(ambience.tick_mood(&mood, &lit).is_none());
        assert!(ambience.moodiness < 0.5);
    }

    #[test]
    fn a_biomes_loop_fades_out_once_left() {
        let (mut audio, _events, commands) = AudioEngine::for_test();
        audio.sounds = SoundsIndex::for_test_event("ambient.nether_wastes.loop");
        let sounds = BiomeSounds::read(&heap()).unwrap();
        let mut ambience = BiomeAudio::default();
        let mut here = at(&sounds, &|_| (15, 0));
        let ambient_loop = sounds.ambient_loop.as_deref();
        for _ in 0..60 {
            ambience.tick_loops(&audio, &here, ambient_loop);
        }
        assert!(
            commands
                .try_iter()
                .any(|c| matches!(c, AudioCommand::Play(p) if p.looping))
        );
        here.biome = 4;
        let left = (0..100).find(|_| {
            ambience.tick_loops(&audio, &here, None);
            ambience.loops.is_empty()
        });
        assert_eq!(left, Some(CROSS_FADE_TICKS + 1));
        assert!(
            commands
                .try_iter()
                .any(|c| matches!(c, AudioCommand::Stop(_)))
        );
    }

    #[test]
    fn the_first_song_starts_after_five_seconds_and_the_next_much_later() {
        let (mut audio, events, commands) = AudioEngine::for_test();
        let event = "biomesoplenty:music.nether.visceral_heap";
        audio.sounds = SoundsIndex::for_test_event(event);
        let music = Music::game(event);
        let mut manager = BiomeAudio::default();
        let plays = |manager: &mut BiomeAudio, audio: &mut AudioEngine, limit| {
            (1..=limit).find(|_| {
                manager.tick_music(audio, &music, false);
                commands
                    .try_iter()
                    .any(|c| matches!(c, AudioCommand::Play(_)))
            })
        };
        assert_eq!(plays(&mut manager, &mut audio, 200), Some(100));
        assert_eq!(plays(&mut manager, &mut audio, 30000), None);
        let playing = audio.music_id.unwrap();
        events
            .send(crate::audio::AudioEvent::Finished(playing))
            .unwrap();
        audio.poll_events();
        let next = plays(&mut manager, &mut audio, 30000).unwrap();
        assert!((12000..=24000).contains(&next), "{next}");
    }
}
