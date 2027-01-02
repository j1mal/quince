//! Where a recorded mob's hands and limbs are, for what it holds and wears.
//! The exporter recorded each as a quad nobody sees: the place's origin and
//! one block along each of its axes, so it moves as the mob's own quads do.

use std::collections::BTreeMap;
use std::sync::Arc;

use glam::{Mat3, Mat4, Vec3};
use pomme_item::components::EquipmentSlot;
use pomme_item::{ItemStack, ItemStackData};

use super::follow::{self, Follow};
use super::{
    Blend, Look, MAX_FRAMES, Moment, POSITION_SIZE, Part, Recording, STEPS, Walk, is_hidden,
};
use crate::entity::worn;
use crate::renderer::pipelines::entity_renderer::equipment_render_info;
use crate::renderer::trims;

/// The marks, hands first and then as [`worn::LIMBS`].
const NAMES: [&str; 8] = [
    "right_hand",
    "left_hand",
    "head",
    "body",
    "right_arm",
    "left_arm",
    "right_leg",
    "left_leg",
];

/// Where each of [`NAMES`] is in the file.
pub(super) type Marks = BTreeMap<String, usize>;

/// A look's marks, each a part of one quad.
pub(super) fn read(
    marks: &Marks,
    frames: usize,
    data: &mut dyn FnMut(usize, usize) -> Option<Vec<u8>>,
) -> Vec<Option<Part>> {
    if frames > MAX_FRAMES || marks.is_empty() {
        return Vec::new();
    }
    let mut read = |name: &&str| {
        let positions = data(*marks.get(*name)?, 4 * frames * POSITION_SIZE)?;
        let short = |b: &[u8]| i16::from_le_bytes([b[0], b[1]]);
        Some(Part {
            texture: 0,
            blend: Blend::Cutout,
            looks: vec![Default::default(); 4],
            positions: positions
                .as_chunks::<POSITION_SIZE>()
                .0
                .iter()
                .map(|p| [short(&p[0..2]), short(&p[2..4]), short(&p[4..6])])
                .collect(),
        })
    };
    NAMES.iter().map(&mut read).collect()
}

/// Whom each mark of `look` follows in an action its quads follow by `rows`.
pub(super) fn follow(look: &Look, parts: &[Part], rows: &[Vec<Follow>]) -> Vec<Option<Follow>> {
    let (idle, walk) = (look.motion.idle_frames.max(1), look.motion.walk_frames);
    // Arms hardly move while standing, which tells little.
    let times = match walk {
        0 => [0, idle / 3, idle * 2 / 3],
        _ => [0, idle + walk / 12, idle + walk / 4],
    };
    let marks: Vec<_> = look.marks().iter().map(Option::as_ref).collect();
    follow::fixed(parts, rows, &marks, times)
}

/// Where a mob's hands and limbs are, from its feet; none for a place it
/// doesn't have.
#[derive(Default)]
pub struct Places {
    /// The right hand's and the left one's, before the item's own turn.
    pub hands: [Option<Mat4>; 2],
    /// As [`worn::LIMBS`], if it has all.
    pub limbs: Option<[Mat4; 6]>,
}

impl Recording {
    /// The look for one that has something in its main hand.
    pub fn holding(&self, look: usize) -> usize {
        let armed = self.looks.get(look).and_then(|look| look.armed);
        armed.unwrap_or(look)
    }

    /// See [`Recording::pose`].
    pub fn places(
        &self,
        look: usize,
        age: f32,
        walk: &Walk,
        partial: f32,
        y_rot: f32,
        action: Option<(usize, f32)>,
    ) -> Places {
        let index = if look < self.looks.len() { look } else { 0 };
        let look = &self.looks[index];
        let parts = self.parts(look);
        if look.marks().is_empty() {
            return Places::default();
        }
        let action = self.acting(index, action);
        let moment = Moment::new(look, age, walk, partial);
        let turn = Mat3::from_rotation_y(-y_rot.to_radians());
        let mut at = look.marks().iter().enumerate().map(|(mark, part)| {
            let part = part.as_ref()?;
            let follows = action.as_ref().and_then(|action| action.follows);
            let follow = follows.and_then(|follows| *follows.marks.get(mark)?);
            let acted = match (&action, follow) {
                (Some(action), Some(follow)) => {
                    Some(action.moved(follow, parts, moment.idle, part, 0))
                }
                _ => None,
            };
            let quad = moment.quad(part, 0, acted)?;
            (!is_hidden(&quad)).then(|| frame(turn, quad))
        });
        let mut next = || at.next().flatten();
        let hands = [next(), next()];
        let limbs: [Option<Mat4>; 6] = std::array::from_fn(|_| next());
        let limbs = limbs.iter().all(Option::is_some).then(|| {
            // What is worn is measured from where a player's limb turns,
            // which the mark is at.
            limbs.map(Option::unwrap_or_default)
        });
        Places { hands, limbs }
    }
}

/// The place a mark's corners stand for.
fn frame(turn: Mat3, [origin, x, y, z]: [Vec3; 4]) -> Mat4 {
    let along = |to: Vec3| (turn * ((to - origin) / STEPS)).extend(0.0);
    let origin = (turn * (origin / STEPS)).extend(1.0);
    Mat4::from_cols(along(x), along(y), along(z), origin)
}

/// Something a recorded mob wears.
#[derive(Clone)]
struct Piece {
    slot: EquipmentSlot,
    name: Arc<str>,
    dye: Option<u32>,
    trim: Option<Arc<trims::Key>>,
    shines: bool,
}

/// What a recorded mob holds and wears, as the server said.
#[derive(Clone, Default)]
pub struct Gear {
    /// In its main hand and the other.
    pub hands: [Option<ItemStackData>; 2],
    worn: Vec<Piece>,
}

impl Gear {
    pub fn set(&mut self, slot: EquipmentSlot, item: &ItemStack) {
        let hand = match slot {
            EquipmentSlot::Mainhand => 0,
            EquipmentSlot::Offhand => 1,
            _ => {
                self.worn.retain(|piece| piece.slot != slot);
                if item.as_present().is_some() {
                    self.worn.push(Piece::new(slot, item));
                }
                return;
            }
        };
        self.hands[hand] = item.as_present().cloned();
    }

    pub fn is_empty(&self) -> bool {
        self.hands.iter().all(Option::is_none) && self.worn.is_empty()
    }

    /// What it wears that was recorded.
    pub fn worn(&self) -> impl Iterator<Item = worn::Gear> + '_ {
        let pieces = self.worn.iter();
        pieces.filter_map(|piece| {
            Some(worn::Gear {
                worn: worn::armor(&piece.name)?,
                dye: piece.dye,
                trim: piece.trim.clone(),
                shines: piece.shines,
            })
        })
    }
}

impl Piece {
    fn new(slot: EquipmentSlot, item: &ItemStack) -> Self {
        let info = equipment_render_info(item);
        Self {
            slot,
            name: item.kind().to_str().into(),
            trim: info.as_ref().and_then(|info| {
                worn::trim_of(info, item.kind().to_str(), slot == EquipmentSlot::Legs)
            }),
            dye: info.as_ref().and_then(|info| info.dyed_color),
            shines: info.is_some_and(|info| info.foil),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Cue, LOOK_SIZE, Recordings, Row};
    use super::*;

    /// A mob of one quad with a mark a block above it; holding something, both
    /// are a block to the side. It swings two blocks up.
    fn recording() -> Recording {
        let quad =
            r#""parts":[{"texture":"mod:textures/a.png","blend":"cutout","vertices":4,"offset":0"#;
        let row: Row = serde_json::from_str(&format!(
            r#"{{"width":1,"height":2,"living":true,"file":"a.bin","idle_frames":1,"idle_ticks":20,
            {quad},"positions":48}}],"marks":{{"right_hand":72,"tail":0}},
            "looks":[{{"when":{{}},"holds":true,"width":1,"height":2,"idle_frames":1,{quad},
            "positions":96}}],"marks":{{"right_hand":120,"left_hand":9999}}}}],
            "actions":[{{"kind":"swing","number":0,"idle_frames":1,"idle_ticks":6,{quad},
            "positions":144}}]}}]}}"#
        ))
        .unwrap();
        let mut all = Recordings::new([("mod:a".to_owned(), row)].into());
        let recording = all.types.remove("mod:a").unwrap();
        let mut data = Vec::new();
        for corner in 0..4u8 {
            data.extend(f32::from(corner).to_le_bytes());
            data.extend([0; LOOK_SIZE - 4]);
        }
        let square = [[0, 0, 0], [512, 0, 0], [512, 0, 512], [0, 0, 512]];
        let axes = [[0, 0, 0], [512, 0, 0], [0, 512, 0], [0, 0, 512]];
        for (shape, [x, y]) in [
            (square, [0, 0]),
            (axes, [0, 512]),
            (square, [512, 0]),
            (axes, [512, 512]),
            (square, [0, 1024]),
        ] {
            for corner in shape {
                let at = [corner[0] + x, corner[1] + y, corner[2]];
                data.extend(at.iter().flat_map(|step: &i16| step.to_le_bytes()));
            }
        }
        let mut get = |at: usize, length: usize| Some(data.get(at..at + length)?.to_vec());
        let actions = recording.actions.iter().map(|action| &action.look);
        for look in recording.looks.iter().chain(actions) {
            assert!(look.parts.set(look.read_parts(&mut get).unwrap()).is_ok());
            let marks = read(&look.motion.marks, 1, &mut get);
            assert!(look.marks.set(marks).is_ok());
        }
        recording
    }

    #[test]
    fn a_hand_goes_where_its_arm_goes() {
        let recording = recording();
        assert_eq!(recording.look_for(&[(16, vec![1])].into()), 0);
        assert_eq!(recording.holding(0), 1);
        let hand = |look, action| {
            let places = recording.places(look, 0.0, &Walk::default(), 1.0, 0.0, action);
            assert!(places.hands[1].is_none() && places.limbs.is_none());
            places.hands[0].unwrap().w_axis.truncate()
        };
        assert_eq!(hand(0, None), Vec3::Y);
        assert_eq!(hand(1, None), Vec3::new(1.0, 1.0, 0.0));
        let swing = recording.action(&Cue::Swing).map(|swing| (swing, 1.0));
        let up = hand(0, swing);
        assert!((up - Vec3::new(0.0, 3.0, 0.0)).length() < 1.0e-3, "{up}");
    }

    #[test]
    fn gear_is_kept_by_slot() {
        use pomme_registry::builtin::ItemKind;
        let item = |kind| ItemStack::from(ItemStackData::new(kind, 1));
        let mut gear = Gear::default();
        gear.set(EquipmentSlot::Offhand, &item(ItemKind::Shield));
        gear.set(EquipmentSlot::Head, &item(ItemKind::IronHelmet));
        gear.set(EquipmentSlot::Head, &item(ItemKind::GoldenHelmet));
        assert_eq!(gear.worn.len(), 1);
        assert_eq!(&*gear.worn[0].name, "minecraft:golden_helmet");
        assert!(gear.hands[0].is_none() && gear.hands[1].is_some());
        gear.set(EquipmentSlot::Head, &ItemStack::Empty);
        gear.set(EquipmentSlot::Offhand, &ItemStack::Empty);
        assert!(gear.is_empty());
    }
}
