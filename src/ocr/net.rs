//! Inferencia de la red propia, sin dependencias. Solo sumas y productos f32 en
//! orden fijo: el resultado no depende de la CPU.
pub const ALPHABET: &str = " 0123456789abcdefghijklmnñopqrstuvwxyzáéíóúüABCDEFGHIJKLMNÑOPQRSTUVWXYZÁÉÍÓÚÜ.,;:¡!¿?()[]{}<>@#$%&/\\|*+-=_'\"«»“”’–—…€ºª°·•©àèòçÇâêîôûäöß";
pub const H: usize = 32;
struct C2 {
    i: usize,
    o: usize,
    kh: usize,
    kw: usize,
    pad: usize,
    w: Vec<f32>,
    b: Vec<f32>,
    pool: (usize, usize),
}
struct C1 {
    i: usize,
    o: usize,
    k: usize,
    dil: usize,
    w: Vec<f32>,
    b: Vec<f32>,
}
pub struct Net {
    c: Vec<C2>,
    t: Vec<C1>,
    out: C1,
    abc: Vec<char>,
}
fn axpy(d: &mut [f32], s: &[f32], k: f32) {
    for (d, s) in d.iter_mut().zip(s) {
        *d += k * s;
    }
}
impl Net {
    pub fn load(bytes: &[u8]) -> Option<Net> {
        let f: Vec<f32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        let mut p = 0;
        let mut take = |n: usize| {
            let v = f.get(p..p + n)?.to_vec();
            p += n;
            Some(v)
        };
        let mut c = Vec::new();
        for (n, &(i, o, k)) in [
            (1, 32, 3),
            (32, 64, 3),
            (64, 96, 3),
            (96, 128, 3),
            (128, 160, 3),
            (160, 192, 2),
        ]
        .iter()
        .enumerate()
        {
            let (kh, kw) = if k == 3 { (3, 3) } else { (2, 1) };
            let (mut w, mut b) = (take(i * o * kh * kw)?, take(o)?);
            let (g, be, m, v) = (take(o)?, take(o)?, take(o)?, take(o)?);
            // La normalización se funde en la convolución.
            for q in 0..o {
                let s = g[q] / (v[q] + 1e-5).sqrt();
                w[q * i * kh * kw..(q + 1) * i * kh * kw]
                    .iter_mut()
                    .for_each(|x| *x *= s);
                b[q] = (b[q] - m[q]) * s + be[q];
            }
            c.push(C2 {
                i,
                o,
                kh,
                kw,
                pad: usize::from(k == 3),
                w,
                b,
                pool: match n {
                    0 | 1 => (2, 2),
                    2 | 4 => (2, 1),
                    _ => (1, 1),
                },
            });
        }
        let abc: Vec<char> = ALPHABET.chars().collect();
        let mut t = Vec::new();
        for dil in [1, 2, 4] {
            t.push(C1 {
                i: 192,
                o: 192,
                k: 5,
                dil,
                w: take(192 * 192 * 5)?,
                b: take(192)?,
            });
        }
        let n = abc.len() + 1;
        let out = C1 {
            i: 192,
            o: n,
            k: 1,
            dil: 1,
            w: take(192 * n)?,
            b: take(n)?,
        };
        (p == f.len()).then_some(Net { c, t, out, abc })
    }
    /// Texto y confianza media de una línea ya normalizada.
    pub fn read(&self, mut w: usize, x: &[f32]) -> (String, f32) {
        let (mut h, mut x) = (H, x.to_vec());
        for c in &self.c {
            let oh = h + 2 * c.pad + 1 - c.kh;
            let (ph, pw) = c.pool;
            let (nh, nw) = (oh / ph, w / pw);
            let mut y = vec![0f32; c.o * nh * nw];
            let mut a = vec![0f32; oh * w];
            for o in 0..c.o {
                a.fill(c.b[o]);
                for i in 0..c.i {
                    for ky in 0..c.kh {
                        for kx in 0..c.kw {
                            let k = c.w[((o * c.i + i) * c.kh + ky) * c.kw + kx];
                            for yy in 0..oh {
                                let sy = yy + ky;
                                if sy < c.pad || sy - c.pad >= h {
                                    continue;
                                }
                                let s = &x[(i * h + sy - c.pad) * w..][..w];
                                let d = &mut a[yy * w..][..w];
                                match (c.pad, kx) {
                                    (1, 0) => axpy(&mut d[1..], &s[..w - 1], k),
                                    (1, 2) => axpy(&mut d[..w - 1], &s[1..], k),
                                    _ => axpy(d, s, k),
                                }
                            }
                        }
                    }
                }
                for yy in 0..nh {
                    for xx in 0..nw {
                        let mut m = 0f32;
                        for dy in 0..ph {
                            for dx in 0..pw {
                                m = m.max(a[(yy * ph + dy) * w + xx * pw + dx]);
                            }
                        }
                        y[(o * nh + yy) * nw + xx] = m;
                    }
                }
            }
            (h, w, x) = (nh, nw, y);
        }
        for t in &self.t {
            let y = t.run(&x, w);
            x.iter_mut().zip(&y).for_each(|(a, b)| *a += b.max(0.0));
        }
        let y = self.out.run(&x, w);
        let n = self.out.o;
        let (mut s, mut last, mut conf, mut k) = (String::new(), 0, 0f32, 0);
        for q in 0..w {
            let (mut b, mut m) = (0, f32::MIN);
            for c in 0..n {
                let v = y[c * w + q];
                if v > m {
                    (b, m) = (c, v);
                }
            }
            if b != 0 && b != last {
                s.push(self.abc[b - 1]);
                let z: f32 = (0..n).map(|c| (y[c * w + q] - m).exp()).sum();
                conf += 1.0 / z;
                k += 1;
            }
            last = b;
        }
        (
            s.split_whitespace().collect::<Vec<_>>().join(" "),
            if k > 0 { conf / k as f32 } else { 0.0 },
        )
    }
}
impl C1 {
    fn run(&self, x: &[f32], w: usize) -> Vec<f32> {
        let mut y = vec![0f32; self.o * w];
        let half = self.k / 2;
        for o in 0..self.o {
            let d = &mut y[o * w..][..w];
            d.fill(self.b[o]);
            for i in 0..self.i {
                let s = &x[i * w..][..w];
                for k in 0..self.k {
                    let v = self.w[(o * self.i + i) * self.k + k];
                    let off = (k as i64 - half as i64) * self.dil as i64;
                    let a = off.unsigned_abs() as usize;
                    if a >= w {
                        continue;
                    }
                    if off >= 0 {
                        axpy(&mut d[..w - a], &s[a..], v)
                    } else {
                        axpy(&mut d[a..], &s[..w - a], v)
                    }
                }
            }
        }
        y
    }
}
