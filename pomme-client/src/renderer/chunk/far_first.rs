//! See-through sections in the order they blend, the farthest first, whichever
//! arenas they are in. The GPU's cull can't keep an order, so what the camera
//! sees of them is found here.

use std::collections::HashMap;
use std::sync::Arc;

use glam::{DVec3, IVec3, Vec3};

/// The most indices of faces put in order at once; the sections beyond keep
/// the mesher's.
pub(super) const MAX_SORTED: usize = 1 << 18;
/// The most faces put in order in a frame, but for one section's.
const SORTED_A_FRAME: usize = 1 << 12;
/// How near two faces' planes are to be one.
const SAME_PLANE: f32 = 1e-3;

/// A section's see-through faces, if they can cover each other.
#[derive(Debug)]
pub struct Faces {
    /// Each face's middle, and its six indices.
    middles: Vec<Vec3>,
    indices: Vec<[u32; 6]>,
}

impl Faces {
    /// The faces of `indices` over vertices at `position`; `None` if there is
    /// nothing to put in order, as in a sea.
    pub fn of(indices: &[u32], position: impl Fn(u32) -> Vec3) -> Option<Arc<Self>> {
        let (faces, rest) = indices.as_chunks::<6>();
        if faces.len() < 2 || !rest.is_empty() {
            return None;
        }
        // A face is `[a, b, c, c, d, a]` of its corners.
        let plane = |face: &[u32; 6]| {
            let [a, b, c] = [face[0], face[1], face[2]].map(&position);
            let normal = (b - a).cross(c - a).normalize_or_zero();
            (normal, normal.dot(a))
        };
        let (normal, away) = plane(&faces[0]);
        let flat = faces.iter().all(|face| {
            let (other, other_away) = plane(face);
            // Water has its other side in the same place.
            let side = normal.dot(other).signum();
            normal.abs_diff_eq(other * side, SAME_PLANE)
                && (away - other_away * side).abs() < SAME_PLANE
        });
        if flat {
            return None;
        }
        let middle = |face: &[u32; 6]| (position(face[0]) + position(face[2])) * 0.5;
        Some(Arc::new(Self {
            middles: faces.iter().map(middle).collect(),
            indices: faces.to_vec(),
        }))
    }

    /// The indices with the faces the farthest from `eye` first.
    fn far_first(&self, eye: Vec3) -> Vec<[u32; 6]> {
        let mut order: Vec<(f32, u32)> = self
            .middles
            .iter()
            .zip(0..)
            .map(|(middle, i)| (middle.distance_squared(eye), i))
            .collect();
        order.sort_by(|a, b| b.0.total_cmp(&a.0));
        order
            .iter()
            .map(|&(_, i)| self.indices[i as usize])
            .collect()
    }
}

/// A section's faces in order.
struct Sorted {
    /// Keeps the address it is found by.
    faces: Arc<Faces>,
    /// Where the eye was, from the section's origin.
    from: Vec3,
    indices: Vec<[u32; 6]>,
}

/// A section with see-through faces: where they are and what draws them.
#[derive(Clone, Debug)]
pub(super) struct Section {
    pub origin: IVec3,
    /// Its box, from the origin.
    pub min: Vec3,
    pub max: Vec3,
    /// Its column's slot in the visibility masks and its bit there.
    pub column: u32,
    pub bit: u32,
    pub draw: Draw,
    pub faces: Option<Arc<Faces>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Draw {
    pub arena: u32,
    /// The section's meta slot.
    pub meta: u32,
    pub first_index: u32,
    pub index_count: u32,
    pub vertex_offset: i32,
    /// Whether `first_index` is into [`FarFirst::sorted_indices`] and not the
    /// arena's.
    pub sorted: bool,
}

#[derive(Default)]
pub(super) struct FarFirst {
    sections: Vec<Section>,
    /// The section the eye was in when they were put in order.
    from: Option<IVec3>,
    seen: Vec<Draw>,
    /// The nearest sections' faces in order, by their address.
    sorted: HashMap<usize, Sorted>,
    /// Where each section's sorted faces start in `indices`.
    starts: HashMap<usize, u32>,
    indices: Vec<[u32; 6]>,
}

impl FarFirst {
    /// Takes the `sections` anew.
    pub fn list(&mut self, sections: impl Iterator<Item = Section>) {
        self.sections.clear();
        self.sections.extend(sections);
        self.from = None;
    }

    /// Finds what is seen from `eye` through `planes`, which are around it,
    /// and by the columns' `masks`. Returns whether the sorted indices are
    /// others than before.
    pub fn look(&mut self, eye: DVec3, planes: &[[f32; 4]; 6], masks: &[u32]) -> bool {
        // A section only covers another if it is no farther along any axis,
        // so the distance between sections orders them for the whole section
        // the eye is in.
        let from = section_of(eye.floor().as_ivec3());
        let ordered = self.from != Some(from);
        if ordered {
            self.from = Some(from);
            self.sections.sort_by_cached_key(|section| {
                let away = (section_of(section.origin) - from).as_i64vec3();
                std::cmp::Reverse(away.length_squared())
            });
        }
        let sorted = self.sort_faces(eye, ordered);
        self.seen.clear();
        let shown = self.sections.iter().filter(|section| {
            let mask = masks.get(section.column as usize);
            mask.is_none_or(|mask| mask & section.bit != 0)
                && in_view(section, (section.origin.as_dvec3() - eye).as_vec3(), planes)
        });
        self.seen.extend(shown.map(|section| {
            let start = section.faces.as_ref();
            let start = start.and_then(|faces| self.starts.get(&address(faces)));
            start.map_or(section.draw, |&first_index| Draw {
                first_index,
                sorted: true,
                ..section.draw
            })
        }));
        sorted
    }

    /// Puts the nearest sections' faces in order, those anew from which the
    /// eye has moved enough to tell; `ordered` is whether the sections
    /// changed. Returns whether any index did.
    fn sort_faces(&mut self, eye: DVec3, ordered: bool) -> bool {
        let mut left = MAX_SORTED / 6;
        let near = self.sections.iter().rev().filter_map(|section| {
            let faces = section.faces.as_ref()?;
            left = left.checked_sub(faces.indices.len())?;
            Some((section.origin, faces))
        });
        let mut changed = ordered;
        let mut kept = Vec::new();
        let mut now = 0;
        for (origin, faces) in near {
            let from = (eye - origin.as_dvec3()).as_vec3();
            let key = address(faces);
            kept.push(key);
            let last = self.sorted.get(&key);
            let away = from.distance_squared(Vec3::splat(8.0));
            let enough = (away / 256.0).max(1.0);
            if last.is_some_and(|last| last.from.distance_squared(from) < enough) {
                continue;
            }
            // The nearest first; the others wait as they are.
            if now > 0 && now + faces.indices.len() > SORTED_A_FRAME {
                continue;
            }
            now += faces.indices.len();
            changed = true;
            let indices = faces.far_first(from);
            let faces = Arc::clone(faces);
            self.sorted.insert(
                key,
                Sorted {
                    faces,
                    from,
                    indices,
                },
            );
        }
        if !changed {
            return false;
        }
        self.starts.clear();
        self.indices.clear();
        for key in kept {
            if let Some(sorted) = self.sorted.get(&key) {
                self.starts.insert(key, self.indices.len() as u32 * 6);
                self.indices.extend_from_slice(&sorted.indices);
            }
        }
        let starts = &self.starts;
        self.sorted.retain(|key, sorted| {
            debug_assert_eq!(*key, address(&sorted.faces));
            starts.contains_key(key)
        });
        true
    }

    /// The sorted faces' indices, at most [`MAX_SORTED`].
    pub fn sorted_indices(&self) -> &[u32] {
        self.indices.as_flattened()
    }

    /// What [`Self::look`] found, in the order to draw it.
    pub fn seen(&self) -> &[Draw] {
        &self.seen
    }
}

fn address(faces: &Arc<Faces>) -> usize {
    Arc::as_ptr(faces).addr()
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
                sorted: false,
            },
            faces: None,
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

    /// Unit squares across x at the `x`s, four vertices each.
    fn squares(x: &[f32]) -> Option<Arc<Faces>> {
        let base = (0..x.len() as u32).map(|i| i * 4);
        let indices: Vec<u32> = base
            .flat_map(|b| [b, b + 1, b + 2, b + 2, b + 3, b])
            .collect();
        Faces::of(&indices, |i| {
            let (y, z) = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)][i as usize % 4];
            Vec3::new(x[i as usize / 4], y, z)
        })
    }

    #[test]
    fn a_sea_has_nothing_to_sort() {
        assert!(squares(&[3.0, 3.0, 3.0]).is_none());
        assert!(squares(&[3.0]).is_none());
        assert!(squares(&[3.0, 4.0]).is_some());
    }

    #[test]
    fn faces_are_sorted_anew_once_the_eye_has_moved() {
        let mut sections = FarFirst::default();
        let faces = squares(&[1.0, 9.0]);
        sections.list(std::iter::once(Section {
            faces,
            ..section([0, 0, 0], 0)
        }));
        let firsts = |s: &FarFirst| [s.sorted_indices()[0], s.sorted_indices()[6]];
        assert!(sections.look(DVec3::ZERO, &ALL, &[u32::MAX]));
        assert_eq!(firsts(&sections), [4, 0]);
        assert!(sections.seen()[0].sorted);
        assert!(!sections.look(DVec3::splat(0.1), &ALL, &[u32::MAX]));
        assert!(sections.look(DVec3::new(12.0, 0.0, 0.0), &ALL, &[u32::MAX]));
        assert_eq!(firsts(&sections), [0, 4]);
    }

    #[test]
    fn many_faces_are_sorted_over_some_frames() {
        let mut sections = FarFirst::default();
        let xs: Vec<f32> = (0..SORTED_A_FRAME).map(|i| i as f32).collect();
        sections.list((0..2).map(|i| Section {
            faces: squares(&xs),
            ..section([i, 0, 0], i as u32)
        }));
        let sorted = |s: &FarFirst| s.seen().iter().map(|draw| draw.sorted).collect::<Vec<_>>();
        assert!(sections.look(DVec3::ZERO, &ALL, &[u32::MAX]));
        assert_eq!(sorted(&sections), [false, true]);
        assert!(sections.look(DVec3::ZERO, &ALL, &[u32::MAX]));
        assert_eq!(sorted(&sections), [true, true]);
        assert!(!sections.look(DVec3::ZERO, &ALL, &[u32::MAX]));
    }
}
