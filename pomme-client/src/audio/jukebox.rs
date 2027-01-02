//! `LevelRenderer.playStreamingMusic` of versions before 1.21, whose jukebox
//! event names the record's item.
// TODO: from 1.21 it names a `jukebox_song` entry instead.

use std::collections::HashMap;

use pomme_protocol::registries::{ClientRegistry, RegistryTable};

use super::{Attenuation, AudioEngine, PlayingSound, SoundCategory, SoundRef};
use crate::entity::components::Position;
use crate::position::BlockPos;

/// The last version whose event carries an item.
const LAST_ITEM_PROTOCOL: i32 = 766;
/// `SimpleSoundInstance.forRecord`'s volume, which is how far it carries.
const VOLUME: f32 = 4.0;

/// The records playing, by their jukebox.
#[derive(Default)]
pub struct Jukeboxes {
    playing: HashMap<BlockPos, PlayingSound>,
}

/// The sound event of the record with item id `item` on the wire, and the
/// translation key of what it says it plays.
fn record(protocol: i32, item: u32) -> Option<(String, String)> {
    if protocol > LAST_ITEM_PROTOCOL {
        return None;
    }
    let name = RegistryTable::for_protocol(protocol)?.name_of(ClientRegistry::Item, item)?;
    if let Some(record) = pomme_item::modded::record(name) {
        let space = if name.contains(':') { "" } else { "minecraft." };
        let key = format!("item.{space}{}.desc", name.replace([':', '/'], "."));
        return Some((record.sound.clone(), key));
    }
    let song = name.strip_prefix("music_disc_")?;
    Some((
        format!("music_disc.{song}"),
        format!("jukebox_song.minecraft.{song}"),
    ))
}

impl Jukeboxes {
    /// Starts what the event plays, and returns the key of its description.
    pub fn play(
        &mut self,
        audio: &AudioEngine,
        pos: BlockPos,
        protocol: i32,
        item: u32,
    ) -> Option<String> {
        self.stop(audio, pos);
        let (event, description) = record(protocol, item)?;
        let sound = audio.play_streamed(
            &SoundRef::from_id(&event),
            SoundCategory::Records as u8,
            Position::from(pos.center()),
            VOLUME,
            Attenuation::Linear,
        );
        if let Some(sound) = sound {
            self.playing.insert(pos, sound);
        }
        Some(description)
    }

    pub fn any_plays(&self) -> bool {
        !self.playing.is_empty()
    }

    pub fn stop_all(&mut self, audio: &AudioEngine) {
        for (_, sound) in self.playing.drain() {
            audio.stop(sound.id);
        }
    }

    pub fn stop(&mut self, audio: &AudioEngine, pos: BlockPos) {
        if let Some(sound) = self.playing.remove(&pos) {
            audio.stop(sound.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disc_names_its_song_until_songs_are_registered() {
        let id = |name| {
            RegistryTable::for_protocol(763)
                .unwrap()
                .id_of(ClientRegistry::Item, name)
                .unwrap()
        };
        assert_eq!(
            record(763, id("music_disc_cat")),
            Some((
                "music_disc.cat".to_owned(),
                "jukebox_song.minecraft.cat".to_owned()
            ))
        );
        assert_eq!(record(763, id("stone")), None);
        assert_eq!(record(776, id("music_disc_cat")), None);
    }
}
