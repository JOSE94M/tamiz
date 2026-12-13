//! Dónde hay texto: componentes conexas sobre contraste local, unidas en líneas.
#[derive(Clone, Copy, Debug)]
pub struct Caja {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
}
impl Caja {
    pub fn w(&self) -> usize {
        self.x1 - self.x0
    }
    pub fn h(&self) -> usize {
        self.y1 - self.y0
    }
    fn une(&mut self, o: &Caja) {
        self.x0 = self.x0.min(o.x0);
        self.y0 = self.y0.min(o.y0);
        self.x1 = self.x1.max(o.x1);
        self.y1 = self.y1.max(o.y1);
    }
    fn solapa(&self, o: &Caja) -> f32 {
        let v = self.y1.min(o.y1) as f32 - self.y0.max(o.y0) as f32;
        v / self.h().min(o.h()) as f32
    }
}
/// Línea de texto: su borde superior en `x` es `y0 + m * x`.
#[derive(Clone, Copy, Debug)]
pub struct Linea {
    pub x0: usize,
    pub x1: usize,
    pub y0: f32,
    pub y1: f32,
    pub m: f32,
}
impl Linea {
    fn de(cs: &[Caja]) -> Linea {
        let n = cs.len() as f32;
        let cx = |c: &Caja| (c.x0 + c.x1) as f32 / 2.0;
        let cy = |c: &Caja| (c.y0 + c.y1) as f32 / 2.0;
        let (mx, my) = (
            cs.iter().map(cx).sum::<f32>() / n,
            cs.iter().map(cy).sum::<f32>() / n,
        );
        let (sxy, sxx) = cs.iter().fold((0.0, 0.0), |a, c| {
            (
                a.0 + (cx(c) - mx) * (cy(c) - my),
                a.1 + (cx(c) - mx).powi(2),
            )
        });
        let x0 = cs.iter().map(|c| c.x0).min().unwrap();
        let x1 = cs.iter().map(|c| c.x1).max().unwrap();
        // Con pocas letras la pendiente es ruido de ascendentes y descendentes.
        let m = if cs.len() >= 12 {
            (sxy / sxx).clamp(-0.08, 0.08)
        } else {
            0.0
        };
        // Menos de dos píxeles de caída en toda la línea no es inclinación.
        let m = if m.abs() * (x1 - x0) as f32 >= 2.0 {
            m
        } else {
            0.0
        };
        Linea {
            x0,
            x1,
            m,
            y0: cs
                .iter()
                .map(|c| c.y0 as f32 - m * cx(c))
                .fold(f32::MAX, f32::min),
            y1: cs
                .iter()
                .map(|c| c.y1 as f32 - m * cx(c))
                .fold(f32::MIN, f32::max),
        }
    }
    pub fn h(&self) -> f32 {
        self.y1 - self.y0
    }
    /// Recorte enderezado, con margen.
    pub fn recorte(&self, p: &[f32], w: usize, h: usize) -> (Vec<f32>, usize, usize) {
        let g = (self.h() * 0.12).max(2.0);
        let (a, b) = (
            self.x0.saturating_sub(g as usize),
            (self.x1 + g as usize).min(w),
        );
        let (top, nh) = (self.y0 - g, (self.h() + 2.0 * g).ceil() as usize);
        let mut o = vec![0f32; nh * (b - a)];
        for y in 0..nh {
            for x in a..b {
                let v = (top + self.m * x as f32 + y as f32).clamp(0.0, (h - 1) as f32);
                let k = v as usize;
                let f = v - k as f32;
                o[y * (b - a) + x - a] =
                    p[k * w + x] * (1.0 - f) + p[(k + 1).min(h - 1) * w + x] * f;
            }
        }
        (o, b - a, nh)
    }
}
/// Tope de manchas de tinta por página: una página densa real tiene unas 15 000.
pub const MAX_MANCHAS: usize = 60_000;
/// `None` si la página tiene más manchas que `MAX_MANCHAS` (agruparlas en líneas crecería al cuadrado).
pub fn buscar(p: &[f32], w: usize, h: usize, remaining: &mut usize) -> Option<Vec<Linea>> {
    // Fondo: la mediana de alrededor, en una rejilla de 4 píxeles. La tinta es lo que se aparta de él.
    let rad = (w.max(h) / 90).clamp(8, 40);
    let g = 4;
    let q: Vec<u8> = p.iter().map(|v| (v * 63.0) as u8).collect();
    let (gw, gh) = (w.div_ceil(g), h.div_ceil(g));
    let mut fondo = vec![0f32; gw * gh];
    for gy in 0..gh {
        let (a, b) = ((gy * g).saturating_sub(rad), (gy * g + rad + 1).min(h));
        let mut hist = [0u32; 64];
        let (mut l, mut r) = (0, 0);
        for gx in 0..gw {
            let (c, d) = ((gx * g).saturating_sub(rad), (gx * g + rad + 1).min(w));
            while r < d {
                for y in a..b {
                    hist[q[y * w + r] as usize] += 1;
                }
                r += 1;
            }
            while l < c {
                for y in a..b {
                    hist[q[y * w + l] as usize] -= 1;
                }
                l += 1;
            }
            let mut n = ((b - a) * (d - c) / 2) as i64;
            let mut k = 0;
            while k < 63 {
                n -= hist[k] as i64;
                if n < 0 {
                    break;
                }
                k += 1;
            }
            fondo[gy * gw + gx] = (k as f32 + 0.5) / 63.0;
        }
    }
    // Grano: lo que cada píxel se aparta de la media de sus vecinos de fila.
    let suave = |p: &[f32]| {
        let mut o = p.to_vec();
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let mut t = 0.0;
                for yy in y - 1..y + 2 {
                    for xx in x - 1..x + 2 {
                        t += p[yy * w + xx];
                    }
                }
                o[y * w + x] = t / 9.0;
            }
        }
        o
    };
    let mut gr: Vec<f32> = p
        .windows(3)
        .step_by(7)
        .map(|v| (v[1] - (v[0] + v[2]) / 2.0).abs())
        .collect();
    gr.sort_by(f32::total_cmp);
    let limpio;
    let p = if gr[gr.len() / 2] > 0.008 {
        limpio = suave(p);
        &limpio[..]
    } else {
        p
    };
    let mut ink = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let v = p[y * w + x] - fondo[y / g * gw + x / g];
            ink[y * w + x] = if v < -0.16 {
                1
            } else if v > 0.16 {
                2
            } else {
                0
            };
        }
    }
    let mut todas = Vec::new();
    for pol in [1u8, 2] {
        let mut seen = vec![false; w * h];
        let mut comps = Vec::new();
        let mut st = Vec::new();
        for i in 0..w * h {
            if ink[i] != pol || seen[i] {
                continue;
            }
            let mut b = Caja {
                x0: w,
                y0: h,
                x1: 0,
                y1: 0,
            };
            let mut n = 0usize;
            seen[i] = true;
            st.push(i);
            while let Some(q) = st.pop() {
                let (x, y) = (q % w, q / w);
                n += 1;
                b.une(&Caja {
                    x0: x,
                    y0: y,
                    x1: x + 1,
                    y1: y + 1,
                });
                for yy in y.saturating_sub(1)..(y + 2).min(h) {
                    for xx in x.saturating_sub(1)..(x + 2).min(w) {
                        let k = yy * w + xx;
                        if ink[k] == pol && !seen[k] {
                            seen[k] = true;
                            st.push(k);
                        }
                    }
                }
            }
            // Fuera motas, filetes y manchas grandes.
            let (bw, bh) = (b.w(), b.h());
            if n < 4
                || bh > h / 8
                || bw > w / 3
                || (bh <= 3 && bw > 40)
                || (bw <= 4 && bh > rad * 4)
                || bw > 14 * bh.max(4)
            {
                continue;
            }
            comps.push(b);
            *remaining = remaining.checked_sub(1)?;
        }
        let mut hs: Vec<usize> = comps.iter().map(|c| c.h()).filter(|h| *h >= 6).collect();
        if hs.is_empty() {
            continue;
        }
        hs.sort_unstable();
        // Letras primero; puntos, tildes y comas se pegan después a su línea.
        let min = (hs[hs.len() / 2] as f32 * 0.45) as usize;
        let (mut big, small): (Vec<_>, Vec<_>) =
            comps.into_iter().partition(|c| c.h() >= min.max(6));
        big.sort_by_key(|c| (c.x0, c.y0));
        let mut lin: Vec<(Caja, Caja, Vec<usize>, Vec<Caja>)> = Vec::new();
        for c in big {
            let mut best: Option<(usize, i64)> = None;
            for (i, (b, last, hh, _)) in lin.iter().enumerate() {
                let m = hh.iter().sum::<usize>() as f32 / hh.len() as f32;
                let gap = c.x0 as i64 - b.x1 as i64;
                let g = m.max(c.h() as f32);
                let r = c.h() as f32 / m;
                if gap as f32 <= 1.15 * g
                    && gap as f32 > -1.5 * g
                    && last.solapa(&c) > 0.45
                    && r < 3.0
                    && r > 0.33
                    && best.is_none_or(|b| gap.abs() < b.1)
                {
                    best = Some((i, gap.abs()));
                }
            }
            match best {
                Some((i, _)) => {
                    lin[i].0.une(&c);
                    lin[i].1 = c;
                    lin[i].2.push(c.h());
                    lin[i].3.push(c);
                }
                None => lin.push((c, c, vec![c.h()], vec![c])),
            }
        }
        let mut puntos = Vec::new();
        for s in small {
            let mut best: Option<(usize, i64)> = None;
            for (i, (b, _, hh, cs)) in lin.iter().enumerate() {
                let m = (hh.iter().sum::<usize>() / hh.len()) as i64;
                let dx = (b.x0 as i64 - s.x1 as i64)
                    .max(s.x0 as i64 - b.x1 as i64)
                    .max(0);
                if dx > m {
                    continue;
                }
                let b = cs
                    .iter()
                    .min_by_key(|c| (c.x0 + c.x1).abs_diff(s.x0 + s.x1))
                    .unwrap();
                let dy = (b.y0 as i64 - s.y1 as i64)
                    .max(s.y0 as i64 - b.y1 as i64)
                    .max(0);
                if dx <= m && dy <= m / 2 && best.is_none_or(|q| dx + 2 * dy < q.1) {
                    best = Some((i, dx + 2 * dy));
                }
            }
            if let Some((i, _)) = best {
                lin[i].0.une(&s);
                puntos.push((i, s));
            }
        }
        for (i, s) in puntos {
            lin[i].3.push(s);
        }
        todas.extend(
            lin.into_iter()
                .filter(|l| l.0.w() >= 5)
                .map(|l| Linea::de(&l.3)),
        );
    }
    // La otra polaridad ve los huecos de las letras: de dos cajas que se pisan queda la mayor.
    todas.sort_by(|a: &Linea, b: &Linea| {
        ((b.x1 - b.x0) as f32 * b.h())
            .total_cmp(&((a.x1 - a.x0) as f32 * a.h()))
            .then(a.y0.total_cmp(&b.y0))
            .then(a.x0.cmp(&b.x0))
    });
    let mut out: Vec<Linea> = Vec::new();
    for c in todas {
        let pisa = |o: &Linea| {
            let (a, b) = (c.x0.max(o.x0), c.x1.min(o.x1));
            if a >= b {
                return false;
            }
            let x = (a + b) as f32 / 2.0;
            let y = (c.y1 + c.m * x).min(o.y1 + o.m * x) - (c.y0 + c.m * x).max(o.y0 + o.m * x);
            y.max(0.0) * (b - a) as f32 * 2.0 > (c.x1 - c.x0) as f32 * c.h()
        };
        if !out.iter().any(pisa) {
            out.push(c);
        }
    }
    out.sort_by(|a, b| {
        (a.y0 + a.m * a.x0 as f32)
            .total_cmp(&(b.y0 + b.m * b.x0 as f32))
            .then(a.x0.cmp(&b.x0))
    });
    Some(out)
}

/// R-26. Busca dos columnas de prosa entre títulos de ancho completo.
/// Un salto de lado aislado no demuestra que las columnas se intercalen.
pub(super) fn by_column(lines: &mut [(usize, usize, String)], width: usize, min_pairs: usize) {
    if lines.len() < 2 * min_pairs {
        return;
    }
    let prose: Vec<_> = lines
        .iter()
        .map(|(x0, x1, text)| {
            (x1 - x0) * 5 >= width
                && text
                    .split_whitespace()
                    .filter(|w| w.chars().any(char::is_alphabetic))
                    .take(2)
                    .count()
                    == 2
        })
        .collect();
    // Se mide la evidencia en ambos lados del corte. Los títulos lo atraviesan.
    let mut best = 0;
    let mut ranges = Vec::new();
    for pct in 40..=60 {
        let cut = width * pct / 100;
        let mut start = 0;
        let mut count = [0usize; 2];
        let mut changes = 0;
        let mut score = 0;
        let mut spans = Vec::new();
        for i in 0..=lines.len() {
            if i == lines.len() || (lines[i].0 < cut && lines[i].1 > cut) {
                let pairs = count[0].min(count[1]);
                if pairs >= min_pairs && changes >= 4 {
                    score += pairs;
                    spans.push((start, i, cut));
                }
                start = i + 1;
                count = [0, 0];
                changes = 0;
            } else {
                let right = lines[i].0 >= cut;
                if prose[i] {
                    count[usize::from(right)] += 1;
                }
                if i > start && (lines[i - 1].0 >= cut) != right {
                    changes += 1;
                }
            }
        }
        if score > best {
            best = score;
            ranges = spans;
        }
    }
    for (a, b, cut) in ranges {
        lines[a..b].sort_by_key(|l| l.0 >= cut);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn headings_and_amounts_keep_their_position() {
        let heading = (10, 90, "Título general".to_owned());
        let mut lines = vec![heading.clone()];
        for _ in 0..6 {
            lines.push((5, 40, "columna de la izquierda".into()));
            lines.push((54, 91, "columna de la derecha".into()));
        }
        lines.push(heading.clone());
        let mut table = lines.clone();
        for row in &mut table {
            if row.0 == 54 {
                row.2 = "234,00".into();
            }
        }
        let original = table.clone();
        by_column(&mut table, 100, 3);
        assert_eq!(table, original);
        let mut short = lines[1..7].to_vec();
        by_column(&mut short, 100, 3);
        assert!(short[..3].iter().all(|l| l.0 == 5));
        by_column(&mut lines, 100, 5);
        assert_eq!(lines[0], heading);
        assert_eq!(lines[13], heading);
        assert!(lines[1..7].iter().all(|l| l.0 == 5));
        assert!(lines[7..13].iter().all(|l| l.0 == 54));
    }
}
