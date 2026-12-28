//! The coloured swirls round whoever has an effect, as `LivingEntity` of
//! 1.20.1 gives them off.
// TODO: 1.20.5 and later send a list of particles in place of the colour.

use super::MetaValue;
use crate::particle::ServerParticleKind;

/// What the server says of an entity's swirls.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Swirls {
    /// `DATA_EFFECT_COLOR_ID`, 0 for none.
    color: i32,
    /// `DATA_EFFECT_AMBIENCE_ID`: from a beacon, say.
    ambient: bool,
}

impl Swirls {
    pub fn read(&mut self, index: u8, value: &MetaValue) {
        match (index, value) {
            (10, MetaValue::Int(color)) => self.color = *color,
            (11, MetaValue::Bool(ambient)) => self.ambient = *ambient,
            _ => {}
        }
    }

    /// `LivingEntity.tickEffects`: the one given off this tick, if any.
    pub fn give(self, invisible: bool) -> Option<ServerParticleKind> {
        if self.color <= 0 {
            return None;
        }
        let one_in = if invisible { 15 } else { 2 } * if self.ambient { 5 } else { 1 };
        if fastrand::u32(..one_in) != 0 {
            return None;
        }
        let name = if self.ambient {
            "minecraft:ambient_entity_effect"
        } else {
            "minecraft:entity_effect"
        };
        ServerParticleKind::swirl(name, crate::renderer::chunk::mesher::int_to_rgb(self.color))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_the_colour_and_whether_it_is_ambient() {
        let mut swirls = Swirls::default();
        swirls.read(10, &MetaValue::Bool(true));
        swirls.read(11, &MetaValue::Int(5));
        assert_eq!(swirls, Swirls::default());
        assert_eq!(swirls.give(false), None);
        swirls.read(10, &MetaValue::Int(0x1F1FA1));
        swirls.read(11, &MetaValue::Bool(true));
        assert_eq!((swirls.color, swirls.ambient), (0x1F1FA1, true));
        swirls.read(10, &MetaValue::Int(-1));
        assert!((0..200).all(|_| swirls.give(false).is_none()));
    }
}
