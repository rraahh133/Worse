//! Turns a pixel drawing into a solid made of cubes and draws it from any side. Runs on the CPU and only when a view
//! is seen for the first time; `art.rs` keeps the pictures.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::many_single_char_names
)]

/// Rays per picture point along each axis.
const FINE: usize = 2;
/// The camera looks down on the scene by this angle.
pub(super) const PITCH: f32 = 0.24;
/// Where the light comes from: above, left, in front (y points down).
const LIGHT: [f32; 3] = [-0.34, -0.73, 0.59];

/// One drawing with its depth. `w` x `h` cells.
pub(super) struct Solid {
    w: usize,
    h: usize,
    front: Vec<[u8; 4]>,
    /// Colour behind the front layer: the drawing without its face.
    skin: Vec<[u8; 4]>,
    /// Half thickness and middle of each cell along z.
    depth: Vec<(f32, f32)>,
    reach: f32,
    /// Corners of the filled part: rays beside it need no walk.
    low: [f32; 3],
    high: [f32; 3],
}

/// A drawn view, `side` x `tall` points, RGBA with straight alpha.
pub(super) struct View {
    pub side: usize,
    pub tall: usize,
    pub rgba: Vec<u8>,
}

impl Solid {
    /// A solid with a given depth: half thickness and middle along z of each cell, and the colour behind its front.
    pub fn carved(
        (w, h): (usize, usize),
        front: Vec<[u8; 4]>,
        skin: Vec<[u8; 4]>,
        depth: Vec<(f32, f32)>,
        reach: f32,
    ) -> Self {
        let (mut low, mut high) = ([w as f32, h as f32, -reach], [0.0, 0.0, reach]);
        for (i, _) in front.iter().enumerate().filter(|(_, c)| c[3] > 0) {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            (low[0], low[1]) = (low[0].min(x), low[1].min(y));
            (high[0], high[1]) = (high[0].max(x + 1.0), high[1].max(y + 1.0));
        }
        Self {
            w,
            h,
            front,
            skin,
            depth,
            reach,
            low,
            high,
        }
    }

    /// Thick in the middle, thin at the outline.
    pub fn new(w: usize, h: usize, front: Vec<[u8; 4]>, outline: usize) -> Self {
        let filled = |x: i32, y: i32| {
            x >= 0
                && y >= 0
                && x < w as i32
                && y < h as i32
                && front[y as usize * w + x as usize][3] > 0
        };
        let round = w as f32 * 0.32;
        let mut depth = Vec::with_capacity(w * h);
        let mut skin = Vec::with_capacity(w * h);
        for y in 0..h {
            let row = &front[y * w..(y + 1) * w];
            let first = row.iter().position(|c| c[3] > 0).unwrap_or(0);
            let last = row.iter().rposition(|c| c[3] > 0).unwrap_or(0);
            for x in 0..w {
                let d = edge(&filled, x as i32, y as i32, round);
                let k = 1.0 - (d / round).min(1.0);
                // A dark outline stays a line: thick, it is a black band from the side.
                let line = d < outline as f32;
                let half = round * (1.0 - k * k).sqrt();
                depth.push((if line { 1.0 } else { half.max(1.0) }, 0.0));
                // The face is on the front only: behind it the row continues in the colour beside its outline.
                let inside = x >= first + outline && x + outline <= last;
                let from = if x * 2 < first + last {
                    first + outline
                } else {
                    last.saturating_sub(outline)
                };
                skin.push(if inside && row[from.min(w - 1)][3] > 0 {
                    row[from.min(w - 1)]
                } else {
                    row[x]
                });
            }
        }
        let reach = depth
            .iter()
            .map(|&(half, mid): &(f32, f32)| half + mid.abs())
            .fold(1.0, f32::max)
            .ceil();
        Self::carved((w, h), front, skin, depth, reach)
    }

    /// Width and height of a view in cells, the same for every angle: as wide as what is drawn, the middle kept,
    /// and no air above it.
    pub fn frame(&self) -> (f32, f32) {
        let middle = self.w as f32 / 2.0;
        let w = 2.0 * (middle - self.low[0]).max(self.high[0] - middle).max(1.0);
        (
            w.hypot(2.0 * self.reach) + 1.0,
            self.h as f32 * PITCH.cos() + 2.0 * self.reach * PITCH.sin() + 1.0 - self.air(),
        )
    }

    /// From the middle of the view down to the ground under the feet, in cells.
    pub fn feet(&self) -> f32 {
        (self.h as f32 * PITCH.cos() - self.air()) / 2.0
    }

    /// Empty rows above the drawing, as high as they look in a view.
    fn air(&self) -> f32 {
        self.low[1].clamp(0.0, self.h as f32) * PITCH.cos()
    }

    fn cell(&self, x: i32, y: i32, z: i32) -> Option<(usize, bool)> {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return None;
        }
        let i = y as usize * self.w + x as usize;
        let (half, mid) = self.depth[i];
        let solid = |z: i32| (z as f32 + 0.5 - mid).abs() < half;
        (self.front[i][3] > 0 && solid(z)).then(|| (i, !solid(z + 1)))
    }

    /// The colour a ray meets first. `at` and `dir` in the space of the drawing, the front towards +z.
    fn hit(&self, at: [f32; 3], dir: [f32; 3], light: [f32; 3]) -> Option<[f32; 3]> {
        let (low, size) = (self.low, self.high);
        let (mut enter, mut leave, mut axis) = (f32::MIN, f32::MAX, 2);
        for i in 0..3 {
            if dir[i].abs() < 1e-6 {
                if at[i] < low[i] || at[i] > size[i] {
                    return None;
                }
                continue;
            }
            let (a, b) = ((low[i] - at[i]) / dir[i], (size[i] - at[i]) / dir[i]);
            if a.min(b) > enter {
                enter = a.min(b);
                axis = i;
            }
            leave = leave.min(a.max(b));
        }
        if enter >= leave {
            return None;
        }
        let start = enter + 1e-3;
        let mut cell = [0_i32; 3];
        let (mut next, mut step) = ([f32::MAX; 3], [f32::MAX; 3]);
        for i in 0..3 {
            let p = at[i] + dir[i] * start;
            cell[i] = p.floor() as i32;
            if dir[i].abs() >= 1e-6 {
                step[i] = 1.0 / dir[i].abs();
                let wall = cell[i] as f32 + f32::from(u8::from(dir[i] > 0.0));
                next[i] = start + (wall - p) / dir[i];
            }
        }
        let mut t = start;
        while t < leave {
            if let Some((i, face)) = self.cell(cell[0], cell[1], cell[2]) {
                let color = if face && axis == 2 && dir[2] < 0.0 {
                    self.front[i]
                } else {
                    self.skin[i]
                };
                // The face looks against the ray.
                let shade = 0.68 - 0.55 * light[axis] * dir[axis].signum();
                return Some([0, 1, 2].map(|c| f32::from(color[c]) * shade.clamp(0.55, 1.12)));
            }
            axis = if next[0] < next[1] && next[0] < next[2] {
                0
            } else if next[1] < next[2] {
                1
            } else {
                2
            };
            t = next[axis];
            next[axis] += step[axis];
            cell[axis] += if dir[axis] > 0.0 { 1 } else { -1 };
        }
        None
    }

    /// Draws the solid turned by `yaw` (0 = towards the viewer, positive = to the right), `scale` points per cell.
    pub fn view(&self, yaw: f32, scale: f32) -> View {
        let (fw, fh) = self.frame();
        let side = (fw * scale).ceil() as usize;
        let tall = (fh * scale).ceil() as usize;
        let (sin, cos) = yaw.sin_cos();
        let (down, level) = PITCH.sin_cos();
        // From the scene into the space of the drawing: turn back by `yaw`.
        let turn = |v: [f32; 3]| [v[0] * cos - v[2] * sin, v[1], v[0] * sin + v[2] * cos];
        let dir = turn([0.0, down, -level]);
        let light = turn(LIGHT);
        let far = fw + fh;
        let mut rgba = Vec::with_capacity(side * tall * 4);
        for py in 0..tall {
            for px in 0..side {
                let (mut sum, mut hits) = ([0.0_f32; 3], 0_u8);
                for s in 0..FINE * FINE {
                    let sub = |i: usize| (i as f32 + 0.5) / FINE as f32;
                    let u = (px as f32 + sub(s % FINE) - side as f32 / 2.0) / scale;
                    let v =
                        (py as f32 + sub(s / FINE) - tall as f32 / 2.0) / scale + self.air() / 2.0;
                    let mut at = turn([u, v * level - down * far, v * down + level * far]);
                    at[0] += self.w as f32 / 2.0;
                    at[1] += self.h as f32 / 2.0;
                    if let Some(c) = self.hit(at, dir, light) {
                        hits += 1;
                        for i in 0..3 {
                            sum[i] += c[i];
                        }
                    }
                }
                let n = f32::from(hits.max(1));
                rgba.extend(sum.map(|c| (c / n).min(255.0) as u8));
                rgba.push((usize::from(hits) * 255 / (FINE * FINE)) as u8);
            }
        }
        View { side, tall, rgba }
    }
}

/// Distance from a cell to the nearest empty one, up to `far`.
fn edge(filled: &impl Fn(i32, i32) -> bool, x: i32, y: i32, far: f32) -> f32 {
    let r = far.ceil() as i32;
    let mut best = far;
    for dy in -r..=r {
        for dx in -r..=r {
            if !filled(x + dx, y + dy) {
                best = best.min((dx as f32).hypot(dy as f32) - 0.5);
            }
        }
    }
    best.max(0.0)
}
