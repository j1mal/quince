//! How a look moves in an action. Actions are recorded in the plain look only,
//! so a look with other quads (glowing eyes, a saddle, no wool) borrows the
//! movement: a quad the action has too moves as it does there, and any other
//! goes along with the one it is fixed to.

use std::collections::HashMap;

use glam::{Mat3, Vec3};

use super::{Part, is_hidden};

/// Whom a look's quad follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Follow {
    /// The action's quad, by part and place.
    Same(usize, usize),
    /// Fixed to a quad of the look, which follows the action's.
    With((usize, usize), (usize, usize)),
    /// Nothing: this look doesn't show it, where the plain one does.
    Hidden,
}

/// Looks sharing no more than this part of them with the action don't use it.
const SHARED: f32 = 0.5;
/// How many quads one may be fixed to are tried.
const CANDIDATES: usize = 1024;
/// Movement too small to tell two quads apart, in the recording's steps.
const STILL: f32 = 8.0;

/// Whom each quad of `look`, part by part, follows in the action drawn with
/// `acting`; `None` if they have too little in common. `frames` is how many
/// `look` has standing.
pub(super) fn follow(
    look: &[Part],
    plain: &[Part],
    acting: &[Part],
    frames: usize,
) -> Option<Vec<Vec<Follow>>> {
    let sizes = |parts: &[Part]| parts.iter().map(|p| p.looks.len()).collect::<Vec<_>>();
    let quads = |part: &Part| 0..part.looks.len() / 4;
    if sizes(look) == sizes(acting) {
        let left_out = |index: usize, quad: usize| {
            let never =
                |part: &Part| (0..frames).all(|at| is_hidden(&part.quad((at, at, 0.0), quad)));
            let part = plain.get(index).filter(|_| sizes(plain) == sizes(look));
            part.is_some_and(|part| !is_hidden(&part.quad((0, 0, 0.0), quad)))
                && never(&look[index])
        };
        let same = |(index, part)| {
            let follow = |quad| match left_out(index, quad) {
                true => Follow::Hidden,
                false => Follow::Same(index, quad),
            };
            quads(part).map(follow).collect()
        };
        return Some(look.iter().enumerate().map(same).collect());
    }
    let uvs = |part: &Part, quad: usize| -> [[u32; 2]; 4] {
        std::array::from_fn(|corner| part.looks[quad * 4 + corner].0.to_array().map(f32::to_bits))
    };
    let mut known: HashMap<_, Vec<_>> = HashMap::new();
    for (index, part) in acting.iter().enumerate() {
        for quad in quads(part) {
            let same = known.entry(uvs(part, quad)).or_default();
            same.push((index, quad));
        }
    }
    let stand = |part: &Part, quad: usize| part.quad((0, 0, 0.0), quad);
    let bits = |at: [Vec3; 4]| at.map(|corner| corner.to_array().map(f32::to_bits));

    // By their place on the texture, in the order they are drawn: left and
    // right limbs share theirs. A layer drawn over the mob repeats places.
    let mut used: HashMap<_, usize> = HashMap::new();
    let mut placed = HashMap::new();
    let mut found: Vec<Vec<Option<(usize, usize)>>> = Vec::new();
    let (mut shared, mut total) = (0, 0);
    for part in look {
        let mut row = Vec::new();
        for quad in quads(part) {
            total += 1;
            let at = stand(part, quad);
            let place = bits(at);
            let twin = placed.get(&place).filter(|_| !is_hidden(&at)).copied();
            let to = twin.or_else(|| {
                let key = uvs(part, quad);
                let same = known.get(&key)?;
                let count = used.entry(key).or_default();
                *count += 1;
                Some(same[(*count - 1) % same.len()])
            });
            if let Some(to) = to {
                placed.entry(place).or_insert(to);
                shared += 1;
            }
            row.push(to);
        }
        found.push(row);
    }
    if shared as f32 <= total as f32 * SHARED {
        return None;
    }

    let times = [0, frames / 3, frames * 2 / 3];
    let anchors = Anchors::new(look, &found, times);
    let rows = look.iter().zip(&found).map(|(part, row)| {
        let row = row.iter().enumerate();
        row.map(|(quad, to)| {
            to.map(|(part, quad)| Follow::Same(part, quad))
                .or_else(|| anchors.of(part, quad))
        })
        .collect()
    });
    rows.collect()
}

/// Whom quads that only `look` has follow, the others going by `rows`: each of
/// `parts` is one quad, and the one it is fixed to is found by these frames.
pub(super) fn fixed(
    look: &[Part],
    rows: &[Vec<Follow>],
    parts: &[Option<&Part>],
    times: [usize; 3],
) -> Vec<Option<Follow>> {
    let shared = |follow: &Follow| match *follow {
        Follow::Same(part, quad) => Some((part, quad)),
        Follow::With(..) | Follow::Hidden => None,
    };
    let found: Vec<Vec<_>> = rows
        .iter()
        .map(|row| row.iter().map(shared).collect())
        .collect();
    let anchors = Anchors::new(look, &found, times);
    parts.iter().map(|part| anchors.of((*part)?, 0)).collect()
}

/// A quad's place in a look or an action, by part.
type At = (usize, usize);

/// The quads of a look that an action has too, which others may be fixed to.
struct Anchors {
    times: [usize; 3],
    all: Vec<(At, At, [Axes; 3])>,
}

impl Anchors {
    fn new(look: &[Part], found: &[Vec<Option<At>>], times: [usize; 3]) -> Self {
        let all = found
            .iter()
            .enumerate()
            .flat_map(|(part, row)| {
                let row = row.iter().enumerate();
                row.filter_map(move |(quad, to)| Some(((part, quad), (*to)?)))
            })
            .filter_map(|((part, quad), to)| {
                let axes = times.map(|time| Axes::of(look[part].quad((time, time, 0.0), quad)));
                let [Some(a), Some(b), Some(c)] = axes else {
                    return None;
                };
                Some(((part, quad), to, [a, b, c]))
            })
            .collect();
        Self { times, all }
    }

    /// The one a quad of `part` keeps its place beside best.
    fn of(&self, part: &Part, quad: usize) -> Option<Follow> {
        let Self { times, all } = self;
        let step = all.len().div_ceil(CANDIDATES).max(1);
        let at = times.map(|time| part.quad((time, time, 0.0), quad));
        let score = |axes: &[Axes; 3]| {
            let first = at[0].map(|corner| axes[0].inside(corner));
            let moved = |time: usize| {
                let now = at[time].map(|corner| axes[time].inside(corner));
                (0..4).fold(0.0f32, |most, i| most.max(now[i].distance(first[i])))
            };
            let far = first.iter().map(|corner| corner.length()).sum::<f32>() / 4.0;
            ((moved(1).max(moved(2)) / STILL).floor(), far)
        };
        all.iter()
            .step_by(step)
            .map(|(anchor, to, axes)| (score(axes), *anchor, *to))
            .min_by(|(a, ..), (b, ..)| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))
            .map(|(_, anchor, to)| Follow::With(anchor, to))
    }
}

/// A quad's own directions, and where it is.
struct Axes {
    turn: Mat3,
    origin: Vec3,
}

impl Axes {
    /// `None` for a quad without an area.
    fn of([a, b, c, d]: [Vec3; 4]) -> Option<Self> {
        let along = (b - a).try_normalize().or((c - d).try_normalize())?;
        let normal = (c - a).cross(d - b).try_normalize()?;
        let across = normal.cross(along).try_normalize()?;
        Some(Self {
            turn: Mat3::from_cols(along, across, normal),
            origin: a,
        })
    }

    fn inside(&self, at: Vec3) -> Vec3 {
        self.turn.transpose() * (at - self.origin)
    }
}

/// `quad` moved as the one it is fixed to is, from `from` to `to`.
pub(super) fn carried(quad: [Vec3; 4], from: [Vec3; 4], to: [Vec3; 4]) -> Option<[Vec3; 4]> {
    let (from, to) = (Axes::of(from)?, Axes::of(to)?);
    Some(quad.map(|corner| to.origin + to.turn * from.inside(corner)))
}

/// How large `look` is beside the action, by the quads they share: a young
/// mob's are smaller. The one in the middle counts, as heads differ.
pub(super) fn scale(look: &[Part], acting: &[Part], rows: &[Vec<Follow>]) -> f32 {
    let size = |part: &Part, quad: usize| {
        let [a, b, c, d] = part.quad((0, 0, 0.0), quad);
        (c - a).length() + (d - b).length()
    };
    let quads = look.iter().zip(rows).flat_map(|(part, row)| {
        row.iter().enumerate().filter_map(move |(quad, follow)| {
            let Follow::Same(to, place) = *follow else {
                return None;
            };
            let (own, plain) = (size(part, quad), size(&acting[to], place));
            (own > 0.0 && plain > 0.0).then_some(own / plain)
        })
    });
    let mut ratios: Vec<f32> = quads.collect();
    ratios.sort_by(f32::total_cmp);
    ratios.get(ratios.len() / 2).copied().unwrap_or(1.0)
}

#[cfg(test)]
mod tests {
    use glam::Vec2;

    use super::super::Blend;
    use super::*;

    /// Quads at these heights in each frame, told apart by their place on the
    /// texture.
    fn part(quads: &[(f32, &[i16])]) -> Part {
        let frames = quads.first().map_or(0, |quad| quad.1.len());
        let corners = [[0, 0], [16, 0], [16, 16], [0, 16]];
        let positions = (0..frames).flat_map(|frame| {
            let quads = quads.iter();
            quads.flat_map(move |quad| corners.map(|[x, z]| [x, quad.1[frame], z]))
        });
        Part {
            texture: 0,
            blend: Blend::Cutout,
            looks: quads
                .iter()
                .flat_map(|quad| [0.0, 1.0, 2.0, 3.0].map(|v| (Vec2::new(quad.0, v), [255; 4])))
                .collect(),
            positions: positions.collect(),
        }
    }

    #[test]
    fn glowing_eyes_follow_the_head() {
        // A body that stands still, a head that nods; the eyes are drawn
        // twice, the second time glowing.
        let body: &[i16] = &[0, 0, 0];
        let head: &[i16] = &[100, 120, 110];
        let eyes: &[i16] = &[101, 121, 111];
        let leg = (4.0, &[50i16, 50, 50][..]);
        let plain = [part(&[(1.0, body), (2.0, head), leg])];
        let look = [
            part(&[(1.0, body), (2.0, head), (3.0, eyes), leg]),
            part(&[(3.0, eyes)]),
        ];
        let rows = follow(&look, &plain, &plain, 3);
        let eyes = Follow::With((0, 1), (0, 1));
        assert_eq!(
            rows,
            Some(vec![
                vec![
                    Follow::Same(0, 0),
                    Follow::Same(0, 1),
                    eyes,
                    Follow::Same(0, 2)
                ],
                vec![eyes]
            ])
        );
        // The head goes down 50 in the action, and the eyes with it.
        let at = |part: &Part, frame| part.quad((frame, frame, 0.0), 0);
        let acted = at(&part(&[(2.0, &[50])]), 0);
        let moved = carried(at(&look[1], 0), look[0].quad((0, 0, 0.0), 1), acted).unwrap();
        assert!(
            (moved[2] - Vec3::new(16.0, 51.0, 16.0)).length() < 0.01,
            "{moved:?}"
        );
    }

    #[test]
    fn a_look_keeps_its_wool_off_and_another_shape_is_no_match() {
        let shorn = [part(&[(1.0, &[0]), (2.0, &[0])])];
        let mut wool_off = part(&[(1.0, &[0]), (2.0, &[0])]);
        wool_off.positions[4..].fill([0; 3]);
        let rows = follow(&[wool_off], &shorn, &shorn, 1);
        assert_eq!(rows, Some(vec![vec![Follow::Same(0, 0), Follow::Hidden]]));
        let mut young = part(&[(1.0, &[0]), (2.0, &[0])]);
        let halves = young.positions.iter_mut().flatten();
        halves.for_each(|step| *step /= 2);
        let rows = follow(std::slice::from_ref(&young), &shorn, &shorn, 1).unwrap();
        assert_eq!(scale(&[young], &shorn, &rows), 0.5);
        let other = [part(&[(6.0, &[0]), (7.0, &[0]), (8.0, &[0])])];
        assert_eq!(follow(&other, &shorn, &shorn, 1), None);
    }
}
