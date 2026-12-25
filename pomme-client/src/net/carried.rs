//! Blocks players carry in their arms (Carry On). The mod keeps what is
//! carried in a tag of the player's entity data, which translation sets aside.

use std::collections::HashMap;

use glam::{DVec3, Mat4, Vec3};
use pomme_item::ItemStackData;
use pomme_registry::builtin::ItemKind;
use simdnbt::owned::NbtCompound;

/// What a player holds in both arms.
#[derive(Clone, Debug)]
pub struct Carried {
    /// The carried block's item, `None` for a creature.
    pub item: Option<ItemStackData>,
    /// A chest is carried with its lock towards the player.
    turned: bool,
    /// The hotbar slot the player is kept on.
    slot: u8,
}

impl Carried {
    /// `None` for a tag that isn't the mod's, `Some(None)` for empty arms.
    pub fn read(tag: &NbtCompound) -> Option<Option<Self>> {
        tag.byte("keyPressed")?;
        let kind = tag.string("type")?.to_str();
        let item = match &*kind {
            "BLOCK" => tag.compound("block").and_then(|block| {
                let name = block.string("Name")?.to_str();
                Some(ItemStackData::new(name.parse::<ItemKind>().ok()?, 1))
            }),
            "ENTITY" | "PLAYER" => None,
            _ => return Some(None),
        };
        let turned = item.as_ref().is_some_and(|item| {
            use ItemKind as I;
            matches!(item.kind, I::Chest | I::TrappedChest | I::EnderChest)
        });
        let slot = tag.int("selected").and_then(|slot| slot.try_into().ok());
        Some(Some(Self {
            item,
            turned,
            slot: slot.filter(|slot| *slot < 9).unwrap_or(0),
        }))
    }

    /// Where the block is in front of the camera, for a mesh centred on its
    /// origin.
    pub fn first_person(&self) -> Mat4 {
        let turn = if self.turned {
            Mat4::from_rotation_y(std::f32::consts::PI)
                * Mat4::from_rotation_x((-8f32).to_radians())
        } else {
            Mat4::from_rotation_x(8f32.to_radians())
        };
        Mat4::from_scale(Vec3::splat(2.5))
            * Mat4::from_translation(Vec3::new(0.0, -0.5, -1.0))
            * turn
    }

    /// Where it is on a player standing at `feet`, turned by `yaw` degrees.
    // TODO: the poses of swimming and gliding, and lower blocks sitting lower.
    pub fn third_person(&self, feet: DVec3, yaw: f32, sneaking: bool) -> Mat4 {
        let up = if sneaking { 1.2 } else { 1.6 };
        let turn = if self.turned {
            std::f32::consts::PI
        } else {
            0.0
        };
        Mat4::from_translation(feet.as_vec3())
            * Mat4::from_rotation_y(-yaw.to_radians())
            * Mat4::from_scale(Vec3::splat(0.6))
            * Mat4::from_translation(Vec3::new(0.0, up, 0.65))
            * Mat4::from_rotation_y(turn)
    }
}

/// Everyone who carries something, by entity id.
#[derive(Default)]
pub struct Carriers(HashMap<i32, Carried>);

impl Carriers {
    pub fn apply(&mut self, entity: i32, carried: Option<Carried>) {
        match carried {
            Some(carried) => self.0.insert(entity, carried),
            None => self.0.remove(&entity),
        };
    }

    pub fn remove(&mut self, ids: &[i32]) {
        for id in ids {
            self.0.remove(id);
        }
    }

    pub fn get(&self, entity: i32) -> Option<&Carried> {
        self.0.get(&entity)
    }

    /// The hotbar slot `entity` can't leave.
    pub fn slot(&self, entity: i32) -> Option<u8> {
        self.get(entity).map(|carried| carried.slot)
    }

    pub fn iter(&self) -> impl Iterator<Item = (i32, &Carried)> {
        self.0.iter().map(|(id, carried)| (*id, carried))
    }
}

#[cfg(test)]
mod tests {
    use simdnbt::owned::NbtTag;

    use super::*;

    fn tag(kind: &str, slot: i32) -> NbtCompound {
        let block = NbtCompound::from_values(vec![(
            "Name".into(),
            NbtTag::String("minecraft:chest".into()),
        )]);
        NbtCompound::from_values(vec![
            ("type".into(), NbtTag::String(kind.into())),
            ("keyPressed".into(), NbtTag::Byte(1)),
            ("selected".into(), NbtTag::Int(slot)),
            ("block".into(), NbtTag::Compound(block)),
        ])
    }

    #[test]
    fn arms_hold_a_block_a_creature_or_nothing() {
        let block = Carried::read(&tag("BLOCK", 3)).unwrap().unwrap();
        assert_eq!(block.item.unwrap().kind, ItemKind::Chest);
        assert_eq!(block.slot, 3);
        let creature = Carried::read(&tag("ENTITY", 77)).unwrap().unwrap();
        assert!(creature.item.is_none() && creature.slot == 0);
        assert!(Carried::read(&tag("INVALID", 0)).unwrap().is_none());
        assert!(Carried::read(&NbtCompound::new()).is_none());
    }
}
