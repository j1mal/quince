//! The lines between quests: straight ones with one bend in the middle, side
//! by side where several would share a way (`QuestTracks.route`).

use std::collections::BTreeMap;

pub type Point = (i32, i32);

/// The most lines beside each other.
const LANES: usize = 5;

/// From one quest's middle to another's.
pub fn connect(a: Point, b: Point) -> Vec<Point> {
    let (dx, dy) = (b.0.abs_diff(a.0), b.1.abs_diff(a.1));
    if dx >= dy {
        let bend = (a.0.saturating_add(b.0)).div_euclid(2);
        tidy([a, (bend, a.1), (bend, b.1), b])
    } else {
        let bend = (a.1.saturating_add(b.1)).div_euclid(2);
        tidy([a, (a.0, bend), (b.0, bend), b])
    }
}

/// Without the corners that aren't any.
fn tidy(all: [Point; 4]) -> Vec<Point> {
    let mut path: Vec<Point> = Vec::with_capacity(all.len());
    for point in all {
        if path.last() == Some(&point) {
            continue;
        }
        if let [.., before, last] = path[..]
            && (before.0 == last.0 && last.0 == point.0 || before.1 == last.1 && last.1 == point.1)
        {
            path.pop();
        }
        path.push(point);
    }
    path
}

/// A straight part of a path, on the line `at` down or across.
struct Run {
    path: usize,
    part: usize,
    low: i32,
    high: i32,
}

/// Moves the parts of different lines that share a way `step` apart.
pub fn route(paths: &mut [Vec<Point>], step: i32) {
    let mut ways: BTreeMap<(bool, i32), Vec<Run>> = BTreeMap::new();
    for (path, points) in paths.iter().enumerate() {
        for (part, ends) in points.windows(2).enumerate() {
            let (a, b) = (ends[0], ends[1]);
            let down = a.0 == b.0;
            let (at, from, to) = if down {
                (a.0, a.1, b.1)
            } else {
                (a.1, a.0, b.0)
            };
            ways.entry((down, at)).or_default().push(Run {
                path,
                part,
                low: from.min(to),
                high: from.max(to),
            });
        }
    }
    let mut moved: Vec<Vec<i32>> = paths
        .iter()
        .map(|points| vec![0; points.len().saturating_sub(1)])
        .collect();
    for runs in ways.values_mut().filter(|runs| runs.len() > 1) {
        runs.sort_by_key(|run| (run.low, std::cmp::Reverse(run.high)));
        let mut lanes = [i32::MIN; LANES];
        for run in runs {
            let free = lanes.iter().position(|high| *high <= run.low);
            let lane = free.unwrap_or_else(|| {
                let soonest = (0..LANES).min_by_key(|lane| lanes[*lane]);
                soonest.unwrap_or_default()
            });
            lanes[lane] = lanes[lane].max(run.high);
            let side = if lane % 2 == 1 { 1 } else { -1 };
            moved[run.path][run.part] = lane.div_ceil(2) as i32 * side * step;
        }
    }
    for (points, moved) in paths.iter_mut().zip(moved) {
        *points = shifted(points, &moved);
    }
}

/// The path with each of its parts moved to the side by its own amount.
fn shifted(points: &[Point], moved: &[i32]) -> Vec<Point> {
    if moved.iter().all(|by| *by == 0) {
        return points.to_vec();
    }
    let mut out: Vec<Point> = points.to_vec();
    for (part, by) in moved.iter().enumerate() {
        let down = points[part].0 == points[part + 1].0;
        for point in &mut out[part..part + 2] {
            if down {
                point.0 += by;
            } else {
                point.1 += by;
            }
        }
    }
    if let (Some(end), Some(last)) = (points.last(), out.last())
        && end != last
    {
        out.push(*end);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_bends_halfway_along_its_longer_side() {
        assert_eq!(connect((0, 0), (10, 4)), [(0, 0), (5, 0), (5, 4), (10, 4)]);
        assert_eq!(connect((0, 0), (4, 11)), [(0, 0), (0, 5), (4, 5), (4, 11)]);
        assert_eq!(connect((0, 3), (9, 3)), [(0, 3), (9, 3)]);
        assert_eq!(connect((2, 2), (2, 2)), [(2, 2)]);
    }

    #[test]
    fn lines_of_one_quest_lie_beside_each_other() {
        let start = (100, 100);
        let mut paths: Vec<_> = [60, 100, 140]
            .map(|x| connect(start, (x, 20)))
            .into_iter()
            .collect();
        route(&mut paths, 4);
        let mut first: Vec<_> = paths.iter().map(|path| path[0].0).collect();
        first.sort_unstable();
        assert_eq!(first, [96, 100, 104]);
        for (path, x) in paths.iter().zip([60, 100, 140]) {
            assert_eq!(path.last(), Some(&(x, 20)));
            let straight = |ends: &[Point]| ends[0].0 == ends[1].0 || ends[0].1 == ends[1].1;
            assert!(path.windows(2).all(straight), "{path:?}");
        }
    }

    #[test]
    fn more_lines_than_lanes_still_arrive() {
        let mut paths: Vec<_> = (0..12).map(|_| connect((0, 0), (50, 9))).collect();
        route(&mut paths, 4);
        assert!(paths.iter().all(|path| path.last() == Some(&(50, 9))));
    }
}
