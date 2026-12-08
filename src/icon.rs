//! The app icon (docs/logo/bromos-icon.svg), drawn in code so the window and
//! Dock can show it without an image decoder: a struck drum (coral) and its
//! sound rippling out (amber, teal, violet), the accents of the multicolour
//! skin, on its navy chassis.

/// The icon as `n`×`n` straight-alpha RGBA.
pub fn rgba(n: u32) -> Vec<u8> {
    let k = 512.0 / n as f32; // icon units per pixel
    let cov = |d: f32| (0.5 - d / k).clamp(0.0, 1.0);
    let glow = |d: f32| 0.45 * (-(d.max(0.0) / 14.0).powi(2)).exp();
    let hex = |c: u32| [(c >> 16) as f32, ((c >> 8) & 255) as f32, (c & 255) as f32];
    let lerp = |a: [f32; 3], b: [f32; 3], t: f32| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0));
    let over = |c: &mut [f32; 3], col: [f32; 3], a: f32| *c = lerp(*c, col, a);
    let (cx, cy) = (170.0, 256.0);
    let half = 50f32.to_radians();
    // (radius, stroke width, gradient bottom, gradient top)
    let arcs = [(120.0, 30.0, 0xFF7A3D, 0xFFD166), (175.0, 26.0, 0x2FB5A8, 0xA6F5E8), (230.0, 22.0, 0x7A4CFF, 0xFF6BD6)];
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for py in 0..n {
        for px in 0..n {
            let (x, y) = ((px as f32 + 0.5) * k, (py as f32 + 0.5) * k);
            // rounded square, 16..496 with corner radius 108
            let (qx, qy) = ((x - 256.0).abs() - 132.0, (y - 256.0).abs() - 132.0);
            let sq = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - 108.0;
            let mut c = lerp(hex(0x3B3D51), hex(0x1F2029), (y - 16.0) / 480.0);
            over(&mut c, [255.0; 3], 0.08 * cov((sq + 1.0).abs() - 1.0));
            let (dx, dy) = (x - cx, y - cy);
            // shapes: signed distance and colour at this pixel
            let mut shapes = vec![(dx.hypot(dy) - 62.0, lerp(hex(0xFF4F7A), hex(0xFF9F5A), (318.0 - y) / 124.0))];
            for (r, w, lo, hi) in arcs {
                let a = dy.atan2(dx);
                let d = if a.abs() <= half {
                    (dx.hypot(dy) - r).abs()
                } else {
                    let ey = r * half.sin() * a.signum();
                    (dx - r * half.cos()).hypot(dy - ey)
                } - w * 0.5;
                let top = cy - r * half.sin();
                shapes.push((d, lerp(hex(lo), hex(hi), (cy + r * half.sin() - y) / (2.0 * (cy - top)))));
            }
            for &(d, col) in &shapes {
                over(&mut c, col, glow(d) * (1.0 - cov(d)));
            }
            for &(d, col) in &shapes {
                over(&mut c, col, cov(d));
            }
            out.extend_from_slice(&[c[0] as u8, c[1] as u8, c[2] as u8, (cov(sq) * 255.0) as u8]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn size_and_transparent_corners() {
        let px = super::rgba(64);
        assert_eq!(px.len(), 64 * 64 * 4);
        assert_eq!(px[3], 0, "corner outside the rounded square");
        assert_eq!(px[(32 * 64 + 32) * 4 + 3], 255, "centre is opaque");
    }
}
