//! Farsight: chunks the server takes back stay until they are well out of
//! sight, and how far one sees is one's own choice, whatever the server says.

use std::collections::HashSet;

use crate::pack_features::Feature;
use crate::position::ChunkPos;

/// How far past the render distance a chunk stays (`EXTRA_CHUNK_DATA_LEEWAY`).
const LEEWAY: u32 = 10;
/// The mod's `maxRenderDistance`, in place of the server's view distance.
// TODO: a pack's own, which the export doesn't have. The mod's default is 64.
const FARTHEST: u32 = 32;

/// The chunks the server has taken back that are still here.
#[derive(Default)]
pub struct KeptChunks(HashSet<ChunkPos>);

impl KeptChunks {
    /// The chunks to drop now that the server takes `pos` back, for a player
    /// in the chunk `player` who sees `distance` chunks far.
    pub fn taken_back(&mut self, pos: ChunkPos, player: ChunkPos, distance: u32) -> Vec<ChunkPos> {
        if !Feature::Farsight.is_on() {
            return vec![pos];
        }
        self.keep(pos, player, distance)
    }

    fn keep(&mut self, pos: ChunkPos, player: ChunkPos, distance: u32) -> Vec<ChunkPos> {
        let far = |at: &ChunkPos| {
            let apart = at.x.abs_diff(player.x).max(at.z.abs_diff(player.z));
            apart > distance.saturating_add(LEEWAY)
        };
        if far(&pos) {
            self.0.remove(&pos);
            return vec![pos];
        }
        self.0.insert(pos);
        self.0.extract_if(far).collect()
    }

    /// The server has sent `pos` again.
    pub fn sent(&mut self, pos: ChunkPos) {
        self.0.remove(&pos);
    }
}

/// How far the client may see where the server sends `distance` chunks.
pub fn view_distance(distance: u32) -> u32 {
    match Feature::Farsight.is_on() {
        true => FARTHEST,
        false => distance,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_stay_until_they_are_far_off() {
        let mut kept = KeptChunks::default();
        let here = ChunkPos::new(0, 0);
        assert_eq!(kept.keep(ChunkPos::new(9, 0), here, 12), []);
        assert_eq!(kept.keep(ChunkPos::new(0, 22), here, 12), []);
        let far = ChunkPos::new(23, 0);
        assert_eq!(kept.keep(far, here, 12), [far]);
        // Walking off drops the ones left behind, but none the server sent
        // again.
        kept.sent(ChunkPos::new(0, 22));
        let there = ChunkPos::new(40, 0);
        let gone = kept.keep(ChunkPos::new(30, 0), there, 12);
        assert_eq!(gone, [ChunkPos::new(9, 0)]);
    }

    #[test]
    fn without_the_mod_nothing_is_kept() {
        let pos = ChunkPos::new(1, 1);
        assert_eq!(KeptChunks::default().taken_back(pos, pos, 32), [pos]);
        assert_eq!(view_distance(8), 8);
    }
}
