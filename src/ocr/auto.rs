//! R-19. Se estima el ángulo en una cuadrícula pequeña y se remuestrea una sola vez.
use super::{Budget, Gray, Reader};

fn check(w: usize, h: usize) -> Result<(), String> {
    if w.max(h) > 8192 || w * h > 12_000_000 {
        return Err("auto OCR input limit".into());
    }
    Ok(())
}

/// R-26. Descartar el 1 % más claro y oscuro solo al estimar el rango.
/// El recorte de niveles no modifica las dimensiones ni el orden de las filas.
fn stretch(g: &Gray) -> Option<Gray> {
    let bin = |v: f32| (v * 255.).round() as u8 as usize;
    let mut hist = [0usize; 256];
    for &p in &g.px {
        hist[bin(p)] += 1;
    }
    let trim = g.px.len() / 100;
    let mut n = 0;
    let lo = hist.iter().position(|v| {
        n += v;
        n > trim
    })?;
    n = 0;
    let hi = hist.iter().rposition(|v| {
        n += v;
        n > trim
    })?;
    if lo >= hi || (lo == 0 && hi == 255) {
        return None;
    }
    let px =
        g.px.iter()
            .map(|&v| {
                let level = bin(v).clamp(lo, hi) - lo;
                (level * 255 / (hi - lo)) as f32 / 255.
            })
            .collect();
    Some(Gray { px, w: g.w, h: g.h })
}

pub(super) fn photo(reader: &Reader, g: Gray, threads: usize) -> Result<Vec<String>, String> {
    check(g.w, g.h)?;
    let mut left = Budget::new();
    if let Some(adjusted) = stretch(&g) {
        let lines = reader.read(&adjusted, threads, &mut left, super::Layout::Plain)?;
        if !lines.is_empty() {
            return Ok(lines);
        }
    }
    reader.read(&g, threads, &mut left, super::Layout::Plain)
}

fn correct(mut g: Gray) -> Result<Gray, String> {
    let (w, h) = (g.w, g.h);
    check(w, h)?;
    let step = w.max(h).div_ceil(400);
    let stride = w.div_ceil(step);
    let mut bg = vec![0f32; stride * h.div_ceil(step)];
    let tile = |i: usize| i / w / step * stride + i % w / step;
    for (i, &v) in g.px.iter().enumerate() {
        bg[tile(i)] = bg[tile(i)].max(v);
    }
    let mut light = bg.clone();
    for (i, b) in light.iter_mut().enumerate() {
        let (x, y) = (i % stride, i / stride);
        for row in bg
            .chunks_exact(stride)
            .skip(y.saturating_sub(6))
            .take(y.min(6) + 7)
        {
            for &v in &row[x.saturating_sub(6)..stride.min(x + 7)] {
                *b = b.max(v);
            }
        }
    }
    let mut hist = [0usize; 256];
    for (i, v) in g.px.iter_mut().enumerate() {
        *v = light[tile(i)] - *v;
        hist[(*v * 255.) as usize] += 1;
    }
    let mut n = 0;
    let peak = (0..256)
        .rev()
        .find(|&i| {
            n += hist[i];
            n > w * h / 200
        })
        .unwrap_or(0)
        .max(12);
    let mut ink = Vec::new();
    for (i, v) in g.px.iter_mut().enumerate() {
        *v = (1. - *v * 255. / peak as f32).max(0.);
        if *v < 0.63 && (i % w).is_multiple_of(step) && (i / w).is_multiple_of(step) {
            ink.push(((i % w) as f32, (i / w) as f32));
        }
    }
    let score = |a: i32| {
        let (s, c) = (a as f32 / 5.).to_radians().sin_cos();
        let mut rows = vec![0u64; 2 * (w + h) + 1];
        for &(x, y) in &ink {
            rows[((w + h) as f32 + c * y - s * x).round() as usize] += 1;
        }
        rows.iter().map(|r| r * r).sum::<u64>()
    };
    let best = |a: &i32| (score(*a), -a.abs());
    let coarse = (0..=1)
        .flat_map(|axis| (-9..=9).map(move |x| axis * 450 + x * 5))
        .max_by_key(best)
        .unwrap();
    let a = (coarse - 4..=coarse + 4).max_by_key(best).unwrap();
    if a.abs() < 2 {
        return Ok(g);
    }
    let (s, c) = if (a - 450).abs() < 2 {
        (1f32, 0f32)
    } else {
        (a as f32 / 5.).to_radians().sin_cos()
    };
    let nw = (w as f32 * c.abs() + h as f32 * s.abs()).ceil() as usize;
    let nh = (w as f32 * s.abs() + h as f32 * c.abs()).ceil() as usize;
    if nw * nh > 16_000_000 {
        return Err("auto OCR rotation limit".into());
    }
    let mut px = vec![1.; nw * nh];
    for (i, v) in px.iter_mut().enumerate() {
        let x = (i % nw) as f32 - (nw - 1) as f32 / 2.;
        let y = (i / nw) as f32 - (nh - 1) as f32 / 2.;
        let u = c * x - s * y + (w - 1) as f32 / 2.;
        let t = s * x + c * y + (h - 1) as f32 / 2.;
        if u >= 0. && t >= 0. && u <= (w - 1) as f32 && t <= (h - 1) as f32 {
            let j = t as usize * w + u as usize;
            let sample = |k: usize| {
                g.px[k] * (1. - u.fract()) + g.px[k + usize::from(k % w < w - 1)] * u.fract()
            };
            *v = sample(j) * (1. - t.fract())
                + sample(j + w * usize::from(j / w < h - 1)) * t.fract();
        }
    }
    Ok(Gray { px, w: nw, h: nh })
}

fn gutter(g: &Gray) -> Option<usize> {
    let mut marked = vec![false; g.w];
    for row in g.px.chunks_exact(g.w) {
        for (m, v) in marked.iter_mut().zip(row) {
            *m |= *v < 0.59;
        }
    }
    let mut xs = marked
        .iter()
        .enumerate()
        .filter_map(|(i, b)| b.then_some(i));
    let first = xs.next()?;
    let mut last = first;
    let mut gap = (0, 0);
    for x in xs {
        gap = gap.max((x - last - 1, (x + last).div_ceil(2)));
        last = x;
    }
    let (size, cut) = gap;
    (size >= 45 && size * 10 > last - first && cut * 10 > 3 * g.w && cut * 10 < 7 * g.w)
        .then_some(cut)
}

pub(super) fn read(reader: &Reader, g: Gray, threads: usize) -> Result<Vec<String>, String> {
    check(g.w, g.h)?;
    let mut left = Budget::new();
    let original = reader.read(&g, threads, &mut left, super::Layout::Auto)?;
    let corrected = correct(g).and_then(|page| orient(reader, page, threads, &mut left));
    choose(original, corrected)
}

fn score(lines: &[String]) -> usize {
    lines
        .iter()
        .flat_map(|s| s.chars())
        .filter(|c| c.is_alphanumeric())
        .count()
}

fn choose(
    original: Vec<String>,
    corrected: Result<Vec<String>, String>,
) -> Result<Vec<String>, String> {
    match corrected {
        Ok(lines) if !lines.is_empty() => Ok(lines),
        Err(e) if original.is_empty() => Err(e),
        _ => Ok(original),
    }
}

fn orient(
    reader: &Reader,
    mut page: Gray,
    threads: usize,
    left: &mut Budget,
) -> Result<Vec<String>, String> {
    let mut best = Vec::new();
    let mut high = 0;
    for _ in 0..2 {
        let lines = if let Some(cut) = gutter(&page) {
            let mut lines = Vec::new();
            for (a, b) in [(0, cut), (cut, page.w)] {
                let px = page
                    .px
                    .chunks_exact(page.w)
                    .flat_map(|row| row[a..b].iter().copied())
                    .collect();
                lines.extend(reader.read(
                    &Gray {
                        px,
                        w: b - a,
                        h: page.h,
                    },
                    threads,
                    left,
                    super::Layout::Plain,
                )?);
            }
            lines
        } else {
            reader.read(&page, threads, left, super::Layout::Auto)?
        };
        let score = score(&lines);
        if score > high {
            best = lines;
            high = score;
        }
        page.px.reverse();
    }
    Ok(best)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stretch_clips_outliers_but_leaves_uniform_pages_alone() {
        let mut g = Gray {
            px: vec![0.4; 100],
            w: 10,
            h: 10,
        };
        assert!(stretch(&g).is_none());
        g.px[50..].fill(0.6);
        g.px[0] = 0.;
        g.px[99] = 1.;
        let out = stretch(&g).unwrap();
        assert_eq!((out.w, out.h), (10, 10));
        assert!(out.px[..50].iter().all(|v| *v == 0.));
        assert!(out.px[50..].iter().all(|v| *v == 1.));
    }

    #[test]
    fn preserve_original_when_transform_fails_or_is_empty() {
        let raw = vec!["Total factura".to_owned()];
        assert_eq!(choose(raw.clone(), Err("limit".into())).unwrap(), raw);
        assert_eq!(choose(raw.clone(), Ok(vec![])).unwrap(), raw);
        assert!(choose(vec![], Err("limit".into())).is_err());
        assert_eq!(choose(vec![], Ok(raw.clone())).unwrap(), raw);
    }

    #[test]
    fn rejects_extreme_shapes_before_work() {
        assert!(
            correct(Gray {
                w: 8193,
                h: 8,
                px: vec![]
            })
            .is_err()
        );
    }
    #[test]
    fn vertical_lines_turn_horizontal() {
        let mut g = Gray {
            w: 80,
            h: 140,
            px: vec![1.; 80 * 140],
        };
        for y in 10..130 {
            g.px[y * 80 + 20] = 0.;
            g.px[y * 80 + 60] = 0.;
        }
        let out = correct(g).unwrap();
        assert_eq!((out.w, out.h), (140, 80));
        assert_eq!(out.px.iter().filter(|&&v| v == 0.).count(), 240);
    }
    #[test]
    fn gutter_requires_a_continuous_gap() {
        let mut g = Gray {
            w: 180,
            h: 20,
            px: vec![1.; 180 * 20],
        };
        g.px[40] = 0.;
        g.px[140] = 0.;
        assert_eq!(gutter(&g), Some(90));
        g.px[180 + 80..180 + 100].fill(0.);
        assert_eq!(gutter(&g), None);
    }
}
