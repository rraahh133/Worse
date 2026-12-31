//! Clawd with what it holds, made solid: a clip picture says only which cells are filled, so the parts are told apart
//! by colour and place. Its body is a box with thin arms and legs; things before it lie on the box, a hat sits on it,
//! and what floats around it is flat.

use super::voxel::Solid;

/// Cells of one picture in `art/clawd.png`. Clawd stands in the middle of the lower edge.
pub(super) const CELLS: (usize, usize) = (41, 27);
/// Clawd itself, without what is around it.
pub(super) const BODY: (f32, f32) = (15.0, 9.0);
/// Half the depth of the box.
const DEEP: f32 = 4.0;
/// Half the depth of what lies in front of the box: it stands out on both sides.
const REACH: f32 = 5.0;
const SKIN: [u8; 4] = [0xDE, 0x88, 0x6D, 255];

fn is_skin(c: [u8; 4]) -> bool {
    c[3] > 0 && (0..3).all(|i| c[i].abs_diff(SKIN[i]) < 14)
}

/// The stretches of a row that belong to Clawd, `first..=last`. A face or a newspaper inside of one is part of it.
fn runs(row: &[[u8; 4]]) -> Vec<(usize, usize)> {
    let mut found: Vec<(usize, usize)> = Vec::new();
    for x in (0..row.len()).filter(|x| is_skin(row[*x])) {
        match found.last_mut() {
            Some(run) if row[run.1..x].iter().all(|c| c[3] > 0) => run.1 = x,
            _ => found.push((x, x)),
        }
    }
    found
}

pub(super) fn solid(front: Vec<[u8; 4]>) -> Solid {
    let (w, h) = CELLS;
    let rows: Vec<_> = (0..h).map(|y| runs(&front[y * w..(y + 1) * w])).collect();
    let mut depth = vec![(1.0, 0.0); w * h];
    let mut skin = front.clone();
    let mut mine = vec![false; w * h];
    // The box, by its upper edge: a row that goes on past it has arms.
    let (top, left, right) = rows
        .iter()
        .enumerate()
        .find_map(|(y, row)| {
            let head = row.iter().find(|r| r.1 - r.0 >= 8)?;
            Some((y, head.0, head.1))
        })
        .unwrap_or((h, 1, 0));
    for (y, row) in rows.iter().enumerate() {
        let legs = row.len() >= 3 && row.iter().all(|r| r.1 - r.0 < 2);
        for (n, &(a, b)) in row.iter().enumerate() {
            let long = b - a + 1;
            for x in a..=b {
                let i = y * w + x;
                mine[i] = true;
                skin[i] = SKIN;
                depth[i] = if legs {
                    // The outer legs stand behind, the inner ones in front.
                    (
                        1.0,
                        if n == 0 || n + 1 == row.len() {
                            -2.0
                        } else {
                            2.0
                        },
                    )
                } else if long < 9 || (long > 12 && (x < left || x > right)) {
                    (1.5, 0.0)
                } else {
                    (DEEP, 0.0)
                };
            }
        }
    }
    for x in left..=right {
        // What it holds: something wide goes all around the box, a small thing is held before it.
        for (y, row) in rows.iter().enumerate().skip(top) {
            if !mine[y * w + x] {
                let wide = row.is_empty() || row.iter().any(|r| r.1 - r.0 >= 8);
                let filled = (left..=right).all(|x| front[y * w + x][3] > 0);
                depth[y * w + x] = if wide && filled {
                    (REACH, 0.0)
                } else {
                    (1.0, REACH - 1.0)
                };
            }
        }
        for y in (0..top).rev() {
            if front[y * w + x][3] == 0 {
                break;
            }
            depth[y * w + x] = (DEEP - 1.0, 0.0);
        }
    }
    Solid::carved(CELLS, front, skin, depth, REACH)
}

#[cfg(test)]
mod tests {
    use super::{runs, SKIN};

    #[test]
    fn a_face_is_part_of_the_body_and_a_leg_is_not() {
        let (s, e, o) = (SKIN, [0, 0, 0, 255], [0; 4]);
        assert_eq!(runs(&[o, s, e, s, s, e, s, o]), [(1, 6)]);
        assert_eq!(runs(&[s, o, s, o, o, s, o, s]).len(), 4);
        assert_eq!(runs(&[s, s, e, e]), [(0, 1)]);
    }
}
