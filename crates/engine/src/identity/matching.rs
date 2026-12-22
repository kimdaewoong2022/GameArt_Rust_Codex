use super::{Comparison, PortraitCrop, RgbImage};

// A summed area table keeps the cost of comparing different sizes constant.
// Only build one for the output (limited to 1,572,864 px by the engine).
struct Sums {
    pixels: Vec<[u32; 3]>,
    stride: usize,
}

impl Sums {
    fn new(image: &RgbImage) -> Self {
        let stride = image.width() as usize + 1;
        let mut pixels = vec![[0; 3]; stride * (image.height() as usize + 1)];
        for (y, row) in image.rows().enumerate() {
            let mut line = [0; 3];
            for (x, p) in row.enumerate() {
                let i = y * stride + x + 1;
                for (c, n) in line.iter_mut().enumerate() {
                    *n += u32::from(p[c]);
                    pixels[i + stride][c] = pixels[i][c] + *n;
                }
            }
        }
        Self { pixels, stride }
    }

    fn mean(&self, x: u32, y: u32, w: u32, h: u32) -> [f32; 3] {
        let a = y as usize * self.stride + x as usize;
        let b = a + h as usize * self.stride;
        std::array::from_fn(|c| {
            let right = self.pixels[b + w as usize][c] - self.pixels[a + w as usize][c];
            let left = self.pixels[b][c] - self.pixels[a][c];
            (right - left) as f32 / (w * h) as f32
        })
    }
}

// Structural contrast on the inner features separately from the surrounding
// hair. A matching silhouette alone must not hide a different face.
#[derive(Default)]
struct Contrast {
    n: f64,
    a: f64,
    b: f64,
    aa: f64,
    bb: f64,
    ab: f64,
}

impl Contrast {
    fn add(&mut self, a: f64, b: f64) {
        self.n += 1.;
        self.a += a;
        self.b += b;
        self.aa += a * a;
        self.bb += b * b;
        self.ab += a * b;
    }

    fn similarity(&self) -> f64 {
        let va = self.aa * self.n - self.a * self.a;
        let vb = self.bb * self.n - self.b * self.b;
        if va.min(vb) < 8.0_f64.powi(2) * self.n * self.n {
            return 0.;
        }
        (2. * (self.ab * self.n - self.a * self.b) / (va + vb)).clamp(0., 1.)
    }
}

struct Template {
    side: u32,
    cells: Vec<[f32; 3]>,
}

impl Template {
    fn new(image: &RgbImage, face: PortraitCrop, side: u32) -> Self {
        let mut cells = Vec::new();
        let at = |i| i * face.size / side;
        // Exclude the border so that a new collar is not a face mismatch.
        for j in 1..side - 1 {
            for i in 1..side - 1 {
                let mut total = [0u32; 3];
                for y in at(j)..at(j + 1) {
                    for x in at(i)..at(i + 1) {
                        let p = image.get_pixel(face.x + x, face.y + y);
                        for c in 0..3 {
                            total[c] += u32::from(p[c]);
                        }
                    }
                }
                let count = (at(i + 1) - at(i)) * (at(j + 1) - at(j));
                cells.push(total.map(|n| n as f32 / count as f32));
            }
        }
        Self { side, cells }
    }

    fn score(&self, target: &Sums, region: PortraitCrop) -> f64 {
        let mut whole = Contrast::default();
        let mut inner = Contrast::default();
        let mut color_delta = 0.;
        let mut cells = self.cells.iter();
        let luma = |p: &[f32; 3]| f64::from((p[0] + 2. * p[1] + p[2]) * 0.25);
        let at = |i| i * region.size / self.side;
        for j in 1..self.side - 1 {
            let y = region.y + at(j);
            let h = at(j + 1) - at(j);
            for i in 1..self.side - 1 {
                let a = cells.next().unwrap();
                let b = target.mean(region.x + at(i), y, at(i + 1) - at(i), h);
                let (p, q) = (luma(a), luma(&b));
                whole.add(p, q);
                if (self.side / 4..self.side * 3 / 4).contains(&i)
                    && (self.side / 3..self.side * 5 / 6).contains(&j)
                {
                    inner.add(p, q);
                }
                for c in 0..3 {
                    color_delta += f64::from((a[c] - b[c]).abs());
                }
            }
        }
        let features = inner.similarity();
        let colors = (1. - color_delta / (3. * whole.n * 100.)).max(0.);
        45. * features + 25. * whole.similarity() + 30. * colors
    }
}

pub(super) fn find(
    source: &RgbImage,
    output: &RgbImage,
    face: PortraitCrop,
    expected: PortraitCrop,
) -> Comparison {
    let (w, h) = output.dimensions();
    let target = Sums::new(output);
    let small = Template::new(source, face, 12);
    let detail = Template::new(source, face, 24);
    let mut best = expected;
    let mut score = detail.score(&target, best);
    // Coarse translation/scale search followed by pixel-level refinement.
    // Include the original coordinates explicitly so a stationary head does
    // not drift merely because it falls between two lattice points.
    if score < 98. {
        let mut stride = (expected.size / 12).max(4) as i32;
        let mut coarse = true;
        loop {
            let center = best;
            let (rx, ry, scale, model) = if coarse {
                (
                    expected.size.max(w / 4) as i32 / stride,
                    expected.size.max(h / 5) as i32 / stride,
                    expected.size as i32 / 10,
                    &small,
                )
            } else {
                (2, 2, stride, &detail)
            };
            score = model.score(&target, best);
            for step in -2..=2 {
                let size = center.size as i32 + step * scale;
                if !(64..=w.min(h) as i32).contains(&size) {
                    continue;
                }
                let shift = (center.size as i32 - size) / 2;
                for dy in -ry..=ry {
                    let y = center.y as i32 + shift + dy * stride;
                    if y < 0 || y + size > h as i32 {
                        continue;
                    }
                    for dx in -rx..=rx {
                        let x = center.x as i32 + shift + dx * stride;
                        if x < 0 || x + size > w as i32 {
                            continue;
                        }
                        let region = PortraitCrop {
                            x: x as u32,
                            y: y as u32,
                            size: size as u32,
                        };
                        let s = model.score(&target, region);
                        if s > score {
                            best = region;
                            score = s;
                        }
                    }
                }
            }
            if stride == 1 {
                break;
            }
            coarse = false;
            stride /= 2;
        }
    }
    let score = score.round() as u32;
    Comparison {
        score,
        located: best,
        issue: (score < 75).then(|| "기준본과 얼굴 특징 또는 머리 모양 차이 확인 필요".to_owned()),
    }
}
