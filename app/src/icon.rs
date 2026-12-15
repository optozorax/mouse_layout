// The icon, drawn by code: a mouse with the layer colors around its back. Also included by
// build.rs, which puts it into the executable.

const DESIGN: f32 = 32.0;

fn mix(a: [f32; 4], b: [f32; 4], part: f32) -> [f32; 4] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * part)
}

/// Distance to a rounded box, negative inside.
fn rounded_box(x: f32, y: f32, half_width: f32, half_height: f32, radius: f32) -> f32 {
    let (dx, dy) = (x.abs() - half_width + radius, y.abs() - half_height + radius);
    (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - radius
}

fn sample(x: f32, y: f32) -> [f32; 4] {
    let (cx, cy) = (x - DESIGN / 2.0, y - DESIGN / 2.0);
    let body = rounded_box(cx, cy, 10.5, 15.0, 10.5);
    if body > 0.0 {
        return [0.0; 4];
    }
    const GREEN: [f32; 4] = [0.10, 0.85, 0.35, 1.0];
    const BLUE: [f32; 4] = [0.20, 0.48, 1.0, 1.0];
    const RED: [f32; 4] = [1.0, 0.27, 0.22, 1.0];
    const BODY: [f32; 4] = [0.13, 0.14, 0.17, 1.0];
    const LIGHT: [f32; 4] = [0.93, 0.94, 0.96, 1.0];
    if rounded_box(cx, cy + 7.5, 1.7, 3.6, 1.7) < 0.0 {
        return LIGHT; // wheel
    }
    if body > -3.2 && cy > -1.0 {
        let across = (cx / 10.5 + 1.0) / 2.0; // the lit strip
        return if across < 0.5 { mix(GREEN, BLUE, across * 2.0) } else { mix(BLUE, RED, across * 2.0 - 1.0) };
    }
    if body > -1.3 {
        return LIGHT;
    }
    BODY
}

/// Square, with straight alpha.
pub fn rgba(size: usize) -> Vec<u8> {
    const SAMPLES: usize = 4;
    let scale = DESIGN / size as f32;
    let mut out = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let mut sum = [0.0_f32; 4];
            for k in 0..SAMPLES * SAMPLES {
                let at = |pixel: usize, part: usize| (pixel as f32 + (part as f32 + 0.5) / SAMPLES as f32) * scale;
                let color = sample(at(x, k % SAMPLES), at(y, k / SAMPLES));
                for c in 0..3 {
                    sum[c] += color[c] * color[3];
                }
                sum[3] += color[3];
            }
            let alpha = sum[3].max(1e-6);
            out.extend([sum[0] / alpha, sum[1] / alpha, sum[2] / alpha].map(|c| (c * 255.0).round() as u8));
            out.push((sum[3] / (SAMPLES * SAMPLES) as f32 * 255.0).round() as u8);
        }
    }
    out
}
