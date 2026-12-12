use super::net::H;
/// Promedio de área al reducir, bilineal al ampliar.
pub fn resize(p: &[f32], w: usize, h: usize, nw: usize, nh: usize) -> Vec<f32> {
    fn weights(n: usize, m: usize) -> Vec<Vec<(usize, f32)>> {
        let s = n as f32 / m as f32;
        let rad = s.max(1.0);
        (0..m)
            .map(|i| {
                let c = (i as f32 + 0.5) * s - 0.5;
                let mut v = Vec::new();
                let mut t = 0.0;
                for j in (c - rad).ceil() as i64..=(c + rad).floor() as i64 {
                    let q = 1.0 - (j as f32 - c).abs() / rad;
                    if q > 0.0 {
                        v.push((j.clamp(0, n as i64 - 1) as usize, q));
                        t += q;
                    }
                }
                v.iter_mut().for_each(|x| x.1 /= t);
                v
            })
            .collect()
    }
    let (wx, wy) = (weights(w, nw), weights(h, nh));
    let mut a = vec![0f32; nw * h];
    for y in 0..h {
        for (x, k) in wx.iter().enumerate() {
            a[y * nw + x] = k.iter().map(|(j, q)| p[y * w + j] * q).sum();
        }
    }
    let mut o = vec![0f32; nw * nh];
    for (y, k) in wy.iter().enumerate() {
        for (j, q) in k {
            for x in 0..nw {
                o[y * nw + x] += a[j * nw + x] * q;
            }
        }
    }
    o
}
pub fn prepare(p: &[f32], w: usize, h: usize) -> (usize, Vec<f32>) {
    let nw = ((w * H) as f32 / h as f32).round().max(8.0) as usize;
    let mut x = resize(p, w, h, nw, H);
    let k: f32 = 0.25; // suavizado con el que se midió la v1
    if k > 0.0 {
        let o = x.clone();
        let g = |y: i64, c: i64| {
            o[(y.clamp(0, H as i64 - 1) as usize) * nw + c.clamp(0, nw as i64 - 1) as usize]
        };
        let q = |y: i64, c: i64| (g(y, c - 1) + g(y, c + 1)) * k + g(y, c) * (1.0 - 2.0 * k);
        for y in 0..H as i64 {
            for c in 0..nw as i64 {
                x[y as usize * nw + c as usize] =
                    (q(y - 1, c) + q(y + 1, c)) * k + q(y, c) * (1.0 - 2.0 * k);
            }
        }
    }
    let n = x.len() as f32;
    let m = x.iter().sum::<f32>() / n;
    let s = (x.iter().map(|v| (v - m) * (v - m)).sum::<f32>() / n).sqrt() + 0.02;
    x.iter_mut().for_each(|v| *v = (*v - m) / s);
    (nw, x)
}
