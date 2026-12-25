//! What was seen of the current dimension, kept on disk between games.

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use crossbeam_channel::{Receiver, Sender};
use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;

use super::ground::{COLUMNS, Tile};
use crate::position::ChunkPos;

/// Chunks along a region's side; a region is a file.
const SIDE: i32 = 32;
const TILES: usize = (SIDE * SIDE) as usize;
const HEADER: &[u8; 8] = b"QNCMAP02";
/// Updates a region stays in memory after it was last looked at.
const KEEP: u64 = 1200;
/// Updates between saves of what changed.
const SAVE_EVERY: u64 = 6000;

type RegionPos = (i32, i32);

struct Region {
    tiles: Vec<Option<Box<Tile>>>,
    changed: bool,
    /// Whether what the disk has is in `tiles`; until then a save has to add
    /// it.
    merged: bool,
    used: u64,
}

impl Region {
    fn new(used: u64) -> Self {
        Self {
            tiles: vec![None; TILES],
            changed: false,
            merged: false,
            used,
        }
    }
}

enum Job {
    Load(u32, RegionPos, PathBuf),
    Save {
        path: PathBuf,
        tiles: Tiles,
        /// Whether `tiles` holds all the file does.
        merged: bool,
    },
}

type Tiles = Vec<Option<Box<Tile>>>;
/// `None` when the file couldn't be read, though it may be there.
type Loaded = (u32, RegionPos, Option<Tiles>);

/// Reads and writes in order, so a region is never read before it's written.
struct Disk {
    jobs: Option<Sender<Job>>,
    loaded: Receiver<Loaded>,
    thread: Option<JoinHandle<()>>,
}

impl Disk {
    fn start() -> Option<Self> {
        let (jobs, job_rx) = crossbeam_channel::unbounded();
        let (loaded_tx, loaded) = crossbeam_channel::unbounded();
        let thread = std::thread::Builder::new()
            .name("mod-map".into())
            .spawn(move || {
                for job in job_rx {
                    match job {
                        Job::Load(level, pos, path) => {
                            let tiles = load(&path).inspect_err(|error| {
                                tracing::warn!("Failed to read {}: {error}", path.display());
                            });
                            let _ = loaded_tx.send((level, pos, tiles.ok()));
                        }
                        Job::Save {
                            path,
                            mut tiles,
                            merged,
                        } => {
                            // A file that can't be read isn't written over.
                            let old = if merged { Ok(Vec::new()) } else { load(&path) };
                            let saved = old.and_then(|old| {
                                merge(&mut tiles, old);
                                save(&path, &tiles)
                            });
                            if let Err(error) = saved {
                                tracing::warn!("Failed to save {}: {error}", path.display());
                            }
                        }
                    }
                }
            })
            .ok()?;
        Some(Self {
            jobs: Some(jobs),
            loaded,
            thread: Some(thread),
        })
    }

    fn send(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(job);
        }
    }
}

impl Drop for Disk {
    /// Waits for what's left to write.
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[derive(Default)]
pub struct Store {
    /// This server's or world's folder; without one, nothing is kept.
    root: Option<PathBuf>,
    folder: Option<PathBuf>,
    disk: Option<Disk>,
    regions: HashMap<RegionPos, Region>,
    /// Counts dimensions entered, to tell late answers.
    level: u32,
    now: u64,
}

impl Store {
    pub fn new(root: Option<PathBuf>) -> Self {
        let mut store = Self::default();
        store.disk = root.as_ref().and_then(|_| Disk::start());
        store.root = root;
        store
    }

    pub fn enter(&mut self, dimension: &str) {
        self.save();
        self.regions.clear();
        self.level += 1;
        let name = crate::renderer::distant::worker::folder_name(dimension);
        self.folder = self.root.as_ref().map(|root| root.join(name));
    }

    /// The chunk at `pos` as last seen; asks for its region if that isn't in
    /// memory.
    pub fn tile(&mut self, pos: ChunkPos) -> Option<&Tile> {
        let region = self.region(region_of(pos));
        region.tiles[index_of(pos)].as_deref()
    }

    /// Whether this changed what is known of `pos`.
    pub fn set(&mut self, pos: ChunkPos, tile: Box<Tile>) -> bool {
        let region = self.region(region_of(pos));
        let slot = &mut region.tiles[index_of(pos)];
        if slot.as_ref() == Some(&tile) {
            return false;
        }
        *slot = Some(tile);
        region.changed = true;
        true
    }

    fn region(&mut self, pos: RegionPos) -> &mut Region {
        let now = self.now;
        let region = self.regions.entry(pos).or_insert_with(|| {
            if let (Some(disk), Some(folder)) = (&self.disk, &self.folder) {
                disk.send(Job::Load(self.level, pos, path(folder, pos)));
            }
            Region::new(now)
        });
        region.used = now;
        region
    }

    /// Once a tick. True when regions came in from disk.
    pub fn update(&mut self) -> bool {
        self.now += 1;
        let answers: Vec<Loaded> = self
            .disk
            .iter()
            .flat_map(|disk| disk.loaded.try_iter())
            .collect();
        let mut came = false;
        for (level, pos, tiles) in answers {
            let region = self.regions.get_mut(&pos).filter(|_| level == self.level);
            let (Some(region), Some(tiles)) = (region, tiles) else {
                continue;
            };
            came |= !tiles.is_empty();
            merge(&mut region.tiles, tiles);
            region.merged = true;
        }
        if self.now.is_multiple_of(SAVE_EVERY) {
            self.save();
        }
        if self.now.is_multiple_of(KEEP) && self.folder.is_some() {
            let now = self.now;
            self.save();
            self.regions.retain(|_, region| now - region.used < KEEP);
        }
        came
    }

    fn save(&mut self) {
        let (Some(disk), Some(folder)) = (&self.disk, &self.folder) else {
            return;
        };
        for (&pos, region) in self.regions.iter_mut().filter(|(_, region)| region.changed) {
            region.changed = false;
            disk.send(Job::Save {
                path: path(folder, pos),
                tiles: region.tiles.clone(),
                merged: region.merged,
            });
        }
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        self.save();
    }
}

fn region_of(pos: ChunkPos) -> RegionPos {
    (pos.x.div_euclid(SIDE), pos.z.div_euclid(SIDE))
}

fn index_of(pos: ChunkPos) -> usize {
    (pos.z.rem_euclid(SIDE) * SIDE + pos.x.rem_euclid(SIDE)) as usize
}

fn path(folder: &Path, (x, z): RegionPos) -> PathBuf {
    folder.join(format!("{x}_{z}.map"))
}

/// Adds what is on disk to `tiles`, where what was seen since is newer.
fn merge(tiles: &mut [Option<Box<Tile>>], old: Tiles) {
    for (slot, tile) in tiles.iter_mut().zip(old) {
        if slot.is_none() {
            *slot = tile;
        }
    }
}

/// What the file holds, nothing if there is none. A broken one is moved aside.
fn load(path: &Path) -> std::io::Result<Tiles> {
    let bytes = match std::fs::read(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        bytes => bytes?,
    };
    if let Some(tiles) = decode(&bytes) {
        return Ok(tiles);
    }
    tracing::warn!("Unreadable map file {}", path.display());
    std::fs::rename(path, path.with_extension("broken"))?;
    Ok(Vec::new())
}

/// Written beside the old file first, so a crash leaves one of them whole.
fn save(path: &Path, tiles: &[Option<Box<Tile>>]) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let new = path.with_extension("new");
    std::fs::write(&new, encode(tiles)?)?;
    std::fs::rename(new, path)
}

/// Per chunk a byte that says whether it was seen, then its colours, lights and
/// heights.
fn encode(tiles: &[Option<Box<Tile>>]) -> std::io::Result<Vec<u8>> {
    let mut out = ZlibEncoder::new(HEADER.to_vec(), Compression::fast());
    for tile in tiles {
        out.write_all(&[u8::from(tile.is_some())])?;
        if let Some(tile) = tile {
            out.write_all(tile.colors.as_flattened())?;
            out.write_all(&tile.lights)?;
            for height in tile.heights {
                out.write_all(&height.to_le_bytes())?;
            }
        }
    }
    out.finish()
}

fn decode(bytes: &[u8]) -> Option<Vec<Option<Box<Tile>>>> {
    let mut input = ZlibDecoder::new(bytes.strip_prefix(HEADER)?);
    let mut tiles = Vec::with_capacity(TILES);
    for _ in 0..TILES {
        let mut seen = [0];
        input.read_exact(&mut seen).ok()?;
        if seen[0] == 0 {
            tiles.push(None);
            continue;
        }
        let mut tile = Box::new(Tile {
            colors: [[0; 3]; COLUMNS],
            heights: [0; COLUMNS],
            lights: [0; COLUMNS],
        });
        input.read_exact(tile.colors.as_flattened_mut()).ok()?;
        input.read_exact(&mut tile.lights).ok()?;
        for height in &mut tile.heights {
            let mut bytes = [0; 2];
            input.read_exact(&mut bytes).ok()?;
            *height = i16::from_le_bytes(bytes);
        }
        tiles.push(Some(tile));
    }
    Some(tiles)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(n: u8) -> Box<Tile> {
        Box::new(Tile {
            colors: [[n, 2, 3]; COLUMNS],
            heights: [-5; COLUMNS],
            lights: [n; COLUMNS],
        })
    }

    #[test]
    fn what_was_seen_is_there_the_next_time() {
        let folder = tempfile::tempdir().unwrap();
        let root = Some(folder.path().to_path_buf());
        let pos = ChunkPos::new(-1, 40);
        let mut store = Store::new(root.clone());
        store.enter("minecraft:overworld");
        assert!(store.set(pos, tile(1)));
        assert!(!store.set(pos, tile(1)));
        store.enter("minecraft:the_nether");
        assert!(store.tile(pos).is_none());
        drop(store);

        let mut store = Store::new(root);
        store.enter("minecraft:overworld");
        assert!(store.tile(pos).is_none());
        for _ in 0..500 {
            if store.update() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(store.tile(pos).is_some_and(|seen| *seen == *tile(1)));
        assert!(store.tile(ChunkPos::new(0, 40)).is_none());
    }

    #[test]
    fn leaving_before_the_file_was_read_keeps_what_it_held() {
        let folder = tempfile::tempdir().unwrap();
        let (old, new) = (ChunkPos::new(1, 1), ChunkPos::new(2, 1));
        for (pos, n) in [(old, 1), (new, 2)] {
            // Without an `update`, no answer ever arrives.
            let mut store = Store::new(Some(folder.path().to_path_buf()));
            store.enter("minecraft:overworld");
            store.set(pos, tile(n));
        }
        let level = std::fs::read_dir(folder.path()).unwrap().next().unwrap();
        let file = path(&level.unwrap().path(), (0, 0));
        let tiles = load(&file).unwrap();
        assert!(tiles[index_of(old)] == Some(tile(1)));
        assert!(tiles[index_of(new)] == Some(tile(2)));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_written_over() {
        let folder = tempfile::tempdir().unwrap();
        // Reading a folder fails, and not because it is missing.
        assert!(load(folder.path()).is_err());
        let broken = folder.path().join("0_0.map");
        std::fs::write(&broken, b"no map").unwrap();
        assert!(load(&broken).unwrap().is_empty());
        assert!(broken.with_extension("broken").exists());
    }

    #[test]
    fn a_broken_file_is_refused() {
        let mut tiles = vec![None; TILES];
        tiles[7] = Some(tile(9));
        let bytes = encode(&tiles).unwrap();
        assert!(decode(&bytes).is_some_and(|read| read == tiles));
        assert!(decode(&bytes[..bytes.len() / 2]).is_none());
        assert!(decode(HEADER).is_none());
        assert!(decode(b"").is_none());
    }
}
