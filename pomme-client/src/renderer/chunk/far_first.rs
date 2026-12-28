//! See-through sections in the order they blend, the farthest first, whichever
//! arenas they are in. The GPU's cull can't keep an order, so what the camera
//! sees of them is found here.

use glam::{DVec3, IVec3, Vec3};

/// A section with see-through faces: where they are and what draws them.
#[derive(Clone, Copy, Debug)]
pub(super) struct Section {
    pub origin: IVec3,
    /// Its box, from the origin.
    pub min: Vec3,
    pub max: Vec3,
    /// Its column's slot in the visibility masks and its bit there.
    pub column: u32,
    pub bit: u32,
    pub draw: Draw,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Draw {
    pub arena: u32,
    /// The section's meta slot.
    pub meta: u32,
    pub first_index: u32,
    pub index_count: u32,
    pub vertex_offset: i32,
}

#[derive(Default)]
pub(super) struct FarFirst {
    sections: Vec<Section>,
    /// The section the eye was in when they were put in order.
    from: Option<IVec3>,
    seen: Vec<Draw>,
}

impl FarFirst {
    /// Takes the `sections` anew.
    pub fn list(&mut self, sections: impl Iterator<Item = Section>) {
        self.sections.clear();
        self.sections.extend(sections);
        self.from = None;
    }

    /// Finds what is seen from `eye` through `planes`, which are around it,
    /// and by the columns' `masks`.
    pub fn look(&mut self, eye: DVec3, planes: &[[f32; 4]; 6], masks: &[u32]) {
        // A section only covers another if it is no farther along any axis,
        // so the distance between sections orders them for the whole section
        // the eye is in.
        let from = section_of(eye.floor().as_ivec3());
        if self.from != Some(from) {
            self.from = Some(from);
            self.sections.sort_by_cached_key(|section| {
                let away = (section_of(section.origin) - from).as_i64vec3();
                std::cmp::Reverse(away.length_squared())
            });
        }
        self.seen.clear();
        let shown = self.sections.iter().filter(|section| {
            let mask = masks.get(section.column as usize);
            mask.is_none_or(|mask| mask & section.bit != 0)
                && in_view(section, (section.origin.as_dvec3() - eye).as_vec3(), planes)
        });
        self.seen.extend(shown.map(|section| section.draw));
    }

    /// What [`Self::look`] found, in the order to draw it.
    pub fn seen(&self) -> &[Draw] {
        &self.seen
    }
}

fn section_of(block: IVec3) -> IVec3 {
    block >> 4
}

/// The cull shader's test of a section's box.
fn in_view(section: &Section, origin: Vec3, planes: &[[f32; 4]; 6]) -> bool {
    let (min, max) = (origin + section.min, origin + section.max);
    planes.iter().all(|&[x, y, z, w]| {
        let normal = Vec3::new(x, y, z);
        let corner = Vec3::select(normal.cmpge(Vec3::ZERO), max, min);
        normal.dot(corner) + w >= 0.0
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [[f32; 4]; 6] = [[0.0, 0.0, 0.0, 1.0]; 6];

    fn section(at: [i32; 3], arena: u32) -> Section {
        Section {
            origin: IVec3::from(at) * 16,
            min: Vec3::ZERO,
            max: Vec3::splat(16.0),
            column: 0,
            bit: 1 << arena,
            draw: Draw {
                arena,
                meta: 0,
                first_index: 0,
                index_count: 6,
                vertex_offset: 0,
            },
        }
    }

    fn arenas(sections: &FarFirst) -> Vec<u32> {
        sections.seen().iter().map(|draw| draw.arena).collect()
    }

    #[test]
    fn the_farthest_is_drawn_first_from_either_side() {
        let mut sections = FarFirst::default();
        sections.list((0..4).map(|i| section([i, 0, 0], i as u32)));
        sections.look(DVec3::ZERO, &ALL, &[u32::MAX]);
        assert_eq!(arenas(&sections), [3, 2, 1, 0]);
        let eye = DVec3::new(100.0, 0.0, 0.0);
        sections.look(eye, &ALL, &[u32::MAX]);
        assert_eq!(arenas(&sections), [0, 1, 2, 3]);
    }

    #[test]
    fn hidden_sections_and_those_out_of_view_are_left_out() {
        let mut sections = FarFirst::default();
        sections.list((0..4).map(|i| section([i, 0, 0], i as u32)));
        sections.look(DVec3::ZERO, &ALL, &[0b0110]);
        assert_eq!(arenas(&sections), [2, 1]);
        // Only what is more than 40 blocks along x.
        let mut planes = ALL;
        planes[0] = [1.0, 0.0, 0.0, -40.0];
        sections.look(DVec3::ZERO, &planes, &[u32::MAX]);
        assert_eq!(arenas(&sections), [3, 2]);
    }
}
