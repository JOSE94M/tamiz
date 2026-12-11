//! Comparación de tablas, por clave o por filas enteras (R-17, H1).

use std::collections::{HashMap, HashSet, VecDeque};

use super::{Kind, Line, Work, seq};
use crate::error::{Code, Res, TzError};
use crate::render::csv_rows;

/// Una tabla y su índice global en el documento (el de `--table`).
#[derive(Clone, Copy, Debug)]
pub struct Table<'a> {
    pub index: usize,
    /// `rows[0]` es la cabecera; todas las filas tienen el mismo ancho.
    pub rows: &'a [Vec<String>],
}

/// Identidad de una columna: nombre exacto y nº de aparición, así las cabeceras
/// repetidas o vacías no se mezclan. `None` es la columna clave de cada lado.
type ColId<'a> = Option<(&'a str, usize)>;

/// Columna llamada `key`, sin distinguir mayúsculas.
pub fn key_column(rows: &[Vec<String>], key: &str) -> Option<usize> {
    let want = key.trim().to_lowercase();
    rows.first()?
        .iter()
        .position(|c| c.trim().to_lowercase() == want)
}

/// Empareja las tablas de una misma sección: primero contenido idéntico, luego
/// cabecera idéntica y por último las restantes en orden.
pub fn pair<'a>(before: &[Table<'a>], after: &[Table<'a>]) -> Vec<(Option<usize>, Option<usize>)> {
    let mut b_left = vec![true; before.len()];
    let mut a_to_b: Vec<Option<usize>> = vec![None; after.len()];

    // Cada fase usa un mapa clave -> índices viejos en orden; la k-ésima
    // coincidencia de un lado va con la k-ésima del otro.
    fn phase<'a, K: std::hash::Hash + Eq>(
        before: &[Table<'a>],
        after: &[Table<'a>],
        b_left: &mut [bool],
        a_to_b: &mut [Option<usize>],
        key: impl Fn(&Table<'a>) -> K,
    ) {
        let mut map: HashMap<K, VecDeque<usize>> = HashMap::new();
        for (i, t) in before.iter().enumerate().filter(|(i, _)| b_left[*i]) {
            map.entry(key(t)).or_default().push_back(i);
        }
        for (j, t) in after.iter().enumerate() {
            if a_to_b[j].is_some() {
                continue;
            }
            if let Some(i) = map.get_mut(&key(t)).and_then(VecDeque::pop_front) {
                a_to_b[j] = Some(i);
                b_left[i] = false;
            }
        }
    }
    phase(before, after, &mut b_left, &mut a_to_b, |t| t.rows);
    phase(before, after, &mut b_left, &mut a_to_b, |t| t.rows.first());

    let mut rest = (0..before.len())
        .filter(|&i| b_left[i])
        .collect::<VecDeque<_>>();
    for slot in a_to_b.iter_mut().filter(|s| s.is_none()) {
        *slot = rest.pop_front();
    }
    let mut out: Vec<_> = a_to_b
        .into_iter()
        .enumerate()
        .map(|(j, b)| (b, Some(j)))
        .collect();
    out.extend(rest.into_iter().map(|i| (Some(i), None)));
    out
}

fn cell(rows: &[Vec<String>], r: usize, c: usize) -> &str {
    rows[r].get(c).map_or("", String::as_str)
}

/// Fila (o lista de celdas) en CSV, sin el salto final.
fn csv(cells: &[String]) -> String {
    let s = csv_rows(&[cells.to_vec()]);
    s.strip_suffix('\n').unwrap_or(&s).to_owned()
}

fn header(t: &Table) -> String {
    t.rows.first().map_or_else(String::new, |h| csv(h))
}

fn row_csv(t: &Table, r: usize) -> String {
    csv(&t.rows[r])
}

fn args_err(msg: String) -> TzError {
    TzError::new(
        Code::Args,
        msg,
        "make the --key column unique and non-empty, or compare without --key",
    )
}

/// Clave vacía o repetida en una tabla que tiene la columna `kc`. No cita valores.
fn validate(t: &Table, kc: usize, side: &str) -> Res<()> {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for r in 1..t.rows.len() {
        let k = cell(t.rows, r, kc);
        if k.trim().is_empty() {
            return Err(args_err(format!(
                "empty key in the \"{side}\" file, table {}, row {}",
                t.index,
                r + 1
            )));
        }
        if let Some(first) = seen.insert(k, r) {
            return Err(args_err(format!(
                "duplicate key in the \"{side}\" file, table {}, rows {} and {}",
                t.index,
                first + 1,
                r + 1
            )));
        }
    }
    Ok(())
}

/// Identidades de las columnas de la cabecera; `kc` queda como `None`.
fn col_ids<'a>(rows: &'a [Vec<String>], kc: Option<usize>) -> Vec<ColId<'a>> {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    rows.first()
        .map(|h| {
            h.iter()
                .enumerate()
                .map(|(i, name)| {
                    if Some(i) == kc {
                        return None;
                    }
                    let n = seen.entry(name.as_str()).or_insert(0);
                    *n += 1;
                    Some((name.as_str(), *n))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Cambios entre dos versiones de una tabla; vacío si no hay ninguno.
pub fn diff(
    before: Option<Table>,
    after: Option<Table>,
    key: Option<&str>,
    work: &mut Work,
) -> Res<Vec<Line>> {
    // La validación va primero: una clave mala es error aunque las tablas coincidan.
    let kcol = |t: &Option<Table>| {
        let t = (*t)?;
        key.and_then(|k| key_column(t.rows, k))
    };
    let (bk, ak) = (kcol(&before), kcol(&after));
    if let (Some(t), Some(c)) = (before, bk) {
        validate(&t, c, "before")?;
    }
    if let (Some(t), Some(c)) = (after, ak) {
        validate(&t, c, "after")?;
    }
    let mut lines = Vec::new();
    match (before, after) {
        (None, None) => {}
        (Some(t), None) => one_side(&t, Kind::Del, &mut lines),
        (None, Some(t)) => one_side(&t, Kind::Add, &mut lines),
        (Some(b), Some(a)) => {
            if b.rows == a.rows {
                return Ok(lines);
            }
            let keys = match (bk, ak) {
                (Some(x), Some(y)) => Some((x, y)),
                (None, None) => None,
                _ => {
                    return Err(args_err(format!(
                        "key column exists in only one of the paired tables ({} before, {} after)",
                        b.index, a.index
                    )));
                }
            };
            two_sides(&b, &a, keys, work, &mut lines);
        }
    }
    Ok(lines)
}

/// Tabla que solo está en un lado: todas sus filas, o la cabecera si no tiene.
fn one_side(t: &Table, kind: Kind, out: &mut Vec<Line>) {
    out.push(Line::new(
        Kind::Context,
        format!("table {}: {}", t.index, header(t)),
    ));
    for r in 1..t.rows.len() {
        out.push(Line::new(kind, row_csv(t, r)));
    }
    if t.rows.len() <= 1 {
        let h = header(t);
        let text = if kind == Kind::Add {
            format!("columns: {{+{h}+}}")
        } else {
            format!("columns: [-{h}-]")
        };
        out.push(Line::new(Kind::Change, text));
    }
}

fn two_sides(
    b: &Table,
    a: &Table,
    keys: Option<(usize, usize)>,
    work: &mut Work,
    out: &mut Vec<Line>,
) {
    let bids = col_ids(b.rows, keys.map(|k| k.0));
    let aids = col_ids(a.rows, keys.map(|k| k.1));
    let by_id: HashMap<ColId, usize> = bids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    // Pares (columna vieja, columna nueva) en el orden de la tabla nueva.
    let common: Vec<(usize, usize)> = aids
        .iter()
        .enumerate()
        .filter_map(|(j, id)| by_id.get(id).map(|&i| (i, j)))
        .collect();
    let in_new: HashSet<ColId> = aids.iter().copied().collect();
    let removed: Vec<String> = (0..bids.len())
        .filter(|&i| !in_new.contains(&bids[i]))
        .map(|i| b.rows[0][i].clone())
        .collect();
    let in_old: HashSet<ColId> = bids.iter().copied().collect();
    let added: Vec<String> = (0..aids.len())
        .filter(|&j| !in_old.contains(&aids[j]))
        .map(|j| a.rows[0][j].clone())
        .collect();

    let mut head = Vec::new();
    if !removed.is_empty() || !added.is_empty() {
        let mut s = String::from("columns: ");
        if !removed.is_empty() {
            s.push_str(&format!("[-{}-]", csv(&removed)));
        }
        if !added.is_empty() {
            s.push_str(&format!("{{+{}+}}", csv(&added)));
        }
        head.push(Line::new(Kind::Change, s));
    }

    let mut body = Vec::new();
    match keys {
        Some((bk, ak)) => keyed(b, a, bk, ak, &common, &mut body),
        None => by_rows(b, a, &common, work, &mut body),
    }

    if head.is_empty() && body.is_empty() {
        return;
    }
    out.push(Line::new(
        Kind::Context,
        format!("table {}: {}", a.index, header(a)),
    ));
    out.extend(head);
    if body.iter().any(|l| l.kind == Kind::Del) && b.rows.first() != a.rows.first() {
        out.push(Line::new(Kind::Context, format!("before: {}", header(b))));
    }
    out.extend(body);
}

fn keyed(
    b: &Table,
    a: &Table,
    bk: usize,
    ak: usize,
    common: &[(usize, usize)],
    out: &mut Vec<Line>,
) {
    let old: HashMap<&str, usize> = (1..b.rows.len())
        .map(|r| (cell(b.rows, r, bk), r))
        .collect();
    let mut used = vec![false; b.rows.len()];
    for r in 1..a.rows.len() {
        let k = cell(a.rows, r, ak);
        let Some(&br) = old.get(k) else {
            out.push(Line::new(Kind::Add, row_csv(a, r)));
            continue;
        };
        used[br] = true;
        let mut parts = Vec::new();
        // La clave ya va en `common` como `None`: solo se comparan las demás.
        for &(i, j) in common.iter().filter(|&&(_, j)| j != ak) {
            let (ov, nv) = (cell(b.rows, br, i), cell(a.rows, r, j));
            if ov == nv {
                continue;
            }
            let name = csv(&[a.rows[0][j].clone()]);
            parts.push(match (ov.is_empty(), nv.is_empty()) {
                (true, _) => format!("{name} {{+{nv}+}}"),
                (_, true) => format!("{name} [-{ov}-]"),
                _ => format!("{name} [-{ov}-]{{+{nv}+}}"),
            });
        }
        if !parts.is_empty() {
            out.push(Line::new(
                Kind::Change,
                format!("{}: {}", csv(&[k.to_owned()]), parts.join("; ")),
            ));
        }
    }
    for r in (1..b.rows.len()).filter(|&r| !used[r]) {
        out.push(Line::new(Kind::Del, row_csv(b, r)));
    }
}

fn by_rows(b: &Table, a: &Table, common: &[(usize, usize)], work: &mut Work, out: &mut Vec<Line>) {
    // Sin columnas comunes nada puede ser "igual": todo borrado y añadido.
    if common.is_empty() {
        out.extend((1..b.rows.len()).map(|r| Line::new(Kind::Del, row_csv(b, r))));
        out.extend((1..a.rows.len()).map(|r| Line::new(Kind::Add, row_csv(a, r))));
        return;
    }
    let project = |t: &Table, side: usize| -> Vec<String> {
        (1..t.rows.len())
            .map(|r| {
                let cells: Vec<String> = common
                    .iter()
                    .map(|&(i, j)| cell(t.rows, r, if side == 0 { i } else { j }).to_owned())
                    .collect();
                csv(&cells)
            })
            .collect()
    };
    let (pb, pa) = (project(b, 0), project(a, 1));
    let rb: Vec<&str> = pb.iter().map(String::as_str).collect();
    let ra: Vec<&str> = pa.iter().map(String::as_str).collect();
    for op in seq::align(&rb, &ra, work) {
        match op {
            seq::Op::Keep(..) => {}
            seq::Op::Del(i) => out.push(Line::new(Kind::Del, row_csv(b, i + 1))),
            seq::Op::Add(j) => out.push(Line::new(Kind::Add, row_csv(a, j + 1))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(r: &[&[&str]]) -> Vec<Vec<String>> {
        r.iter()
            .map(|x| x.iter().map(|c| c.to_string()).collect())
            .collect()
    }

    fn run(b: &[&[&str]], a: &[&[&str]], key: Option<&str>) -> Res<Vec<(Kind, String)>> {
        let (b, a) = (rows(b), rows(a));
        let tb = Table { index: 0, rows: &b };
        let ta = Table { index: 0, rows: &a };
        let mut w = Work(1_000_000);
        diff(Some(tb), Some(ta), key, &mut w)
            .map(|v| v.into_iter().map(|l| (l.kind, l.text)).collect())
    }

    fn l(k: Kind, s: &str) -> (Kind, String) {
        (k, s.to_owned())
    }

    #[test]
    fn key_column_ignores_case_and_takes_first() {
        let r = rows(&[&["a", " SKU ", "sku"]]);
        assert_eq!(key_column(&r, "sku"), Some(1));
        assert_eq!(key_column(&r, "x"), None);
        assert_eq!(key_column(&[], "x"), None);
    }

    #[test]
    fn pair_by_content_then_header_then_order() {
        let t1 = rows(&[&["a"], &["1"]]);
        let t2 = rows(&[&["b"], &["1"]]);
        let t3 = rows(&[&["c"], &["1"]]);
        let n1 = rows(&[&["x"]]);
        let n2 = rows(&[&["b"], &["2"]]);
        let n3 = rows(&[&["a"], &["1"]]);
        let before = [t1, t2, t3];
        let after = [n1, n2, n3];
        let tb: Vec<_> = before
            .iter()
            .enumerate()
            .map(|(i, r)| Table { index: i, rows: r })
            .collect();
        let ta: Vec<_> = after
            .iter()
            .enumerate()
            .map(|(i, r)| Table { index: i, rows: r })
            .collect();
        // n3 = t1 (contenido); n2 = t2 (cabecera); n1 con t3 (resto, en orden).
        assert_eq!(
            pair(&tb, &ta),
            vec![(Some(2), Some(0)), (Some(1), Some(1)), (Some(0), Some(2))]
        );
    }

    #[test]
    fn pair_extra_tables_at_both_ends() {
        let a = rows(&[&["a"]]);
        let b = rows(&[&["b"]]);
        let tb = [Table { index: 0, rows: &a }];
        let ta = [Table { index: 0, rows: &a }, Table { index: 1, rows: &b }];
        assert_eq!(pair(&tb, &ta), vec![(Some(0), Some(0)), (None, Some(1))]);
        assert_eq!(pair(&ta, &tb), vec![(Some(0), Some(0)), (Some(1), None)]);
    }

    #[test]
    fn identical_is_empty_and_reorder_with_key_is_no_change() {
        let t: &[&[&str]] = &[&["sku", "p"], &["A", "1"], &["B", "2"]];
        assert!(run(t, t, Some("sku")).unwrap().is_empty());
        let r: &[&[&str]] = &[&["sku", "p"], &["B", "2"], &["A", "1"]];
        assert!(run(t, r, Some("sku")).unwrap().is_empty());
        // Sin clave, la fila movida sí cuenta.
        assert!(!run(t, r, None).unwrap().is_empty());
    }

    #[test]
    fn column_reorder_is_not_a_change() {
        let b: &[&[&str]] = &[&["sku", "p", "s"], &["A", "1", "2"]];
        let a: &[&[&str]] = &[&["s", "SKU", "p"], &["2", "A", "1"]];
        assert!(run(b, a, Some("sku")).unwrap().is_empty());
        // Sin clave también: las filas se comparan sobre las columnas comunes.
        let a2: &[&[&str]] = &[&["s", "sku", "p"], &["2", "A", "1"]];
        assert!(run(b, a2, None).unwrap().is_empty());
    }

    #[test]
    fn changed_cell_with_reorder() {
        let b: &[&[&str]] = &[
            &["sku", "precio", "stock"],
            &["A1", "10", "3"],
            &["A2", "5", "1"],
        ];
        let a: &[&[&str]] = &[
            &["sku", "precio", "stock"],
            &["A2", "5", "1"],
            &["A1", "12", "4"],
        ];
        assert_eq!(
            run(b, a, Some("sku")).unwrap(),
            vec![
                l(Kind::Context, "table 0: sku,precio,stock"),
                l(Kind::Change, "A1: precio [-10-]{+12+}; stock [-3-]{+4+}"),
            ]
        );
    }

    #[test]
    fn empty_cells_and_escaping() {
        let b: &[&[&str]] = &[&["k", "a,b", "c"], &["x,y", "", "5"]];
        let a: &[&[&str]] = &[&["k", "a,b", "c"], &["x,y", "1", ""]];
        assert_eq!(
            run(b, a, Some("k")).unwrap()[1],
            l(Kind::Change, "\"x,y\": \"a,b\" {+1+}; c [-5-]")
        );
    }

    #[test]
    fn added_and_deleted_rows_with_key() {
        let b: &[&[&str]] = &[&["sku", "n"], &["A", "x"], &["B", "y"], &["C", "z"]];
        let a: &[&[&str]] = &[&["sku", "n"], &["D", "w"], &["A", "x"], &["C", "z"]];
        assert_eq!(
            run(b, a, Some("sku")).unwrap(),
            vec![
                l(Kind::Context, "table 0: sku,n"),
                l(Kind::Add, "D,w"),
                l(Kind::Del, "B,y"),
            ]
        );
    }

    #[test]
    fn key_errors() {
        let ok: &[&[&str]] = &[&["sku", "n"], &["A", "x"]];
        let dup: &[&[&str]] = &[&["sku", "n"], &["A", "x"], &["A", "y"]];
        let empty: &[&[&str]] = &[&["sku", "n"], &["A", "x"], &["", "y"]];
        let e = run(ok, dup, Some("sku")).unwrap_err();
        assert_eq!(e.code, Code::Args);
        assert!(
            e.msg.contains("after") && e.msg.contains("rows 2 and 3") && e.msg.contains("table 0")
        );
        assert!(!e.msg.contains("\"A\""));
        let e = run(empty, ok, Some("SKU")).unwrap_err();
        assert!(e.msg.contains("before") && e.msg.contains("row 3"));
        // También con tablas idénticas.
        assert!(run(dup, dup, Some("sku")).is_err());
        // Una sola tiene la columna.
        let other: &[&[&str]] = &[&["id", "n"], &["A", "x"]];
        assert_eq!(run(ok, other, Some("sku")).unwrap_err().code, Code::Args);
        // Ninguna: filas enteras.
        assert!(run(other, other, Some("sku")).unwrap().is_empty());
    }

    #[test]
    fn columns_added_removed_middle_and_end() {
        let b: &[&[&str]] = &[&["sku", "iva", "p"], &["A", "21", "1"]];
        let a: &[&[&str]] = &[&["sku", "nota", "p", "d"], &["A", "hola", "1", "2"]];
        assert_eq!(
            run(b, a, Some("sku")).unwrap(),
            vec![
                l(Kind::Context, "table 0: sku,nota,p,d"),
                l(Kind::Change, "columns: [-iva-]{+nota,d+}"),
            ]
        );
        // Sin clave: una fila igual en las columnas comunes no sale.
        let a2: &[&[&str]] = &[&["sku", "p", "extra"], &["A", "1", "z"]];
        let b2: &[&[&str]] = &[&["sku", "p"], &["A", "1"]];
        assert_eq!(
            run(b2, a2, None).unwrap(),
            vec![
                l(Kind::Context, "table 0: sku,p,extra"),
                l(Kind::Change, "columns: {+extra+}"),
            ]
        );
    }

    #[test]
    fn repeated_headers_do_not_mix() {
        let b: &[&[&str]] = &[&["k", "x", "x"], &["A", "1", "2"]];
        let a: &[&[&str]] = &[&["k", "x", "x"], &["A", "1", "3"]];
        assert_eq!(
            run(b, a, Some("k")).unwrap()[1],
            l(Kind::Change, "A: x [-2-]{+3+}")
        );
    }

    #[test]
    fn keyless_rows_full_with_before_header() {
        let b: &[&[&str]] = &[&["sku", "iva", "p"], &["A", "21", "1"], &["B", "21", "2"]];
        let a: &[&[&str]] = &[&["sku", "p"], &["A", "1"], &["C", "3"]];
        assert_eq!(
            run(b, a, None).unwrap(),
            vec![
                l(Kind::Context, "table 0: sku,p"),
                l(Kind::Change, "columns: [-iva-]"),
                l(Kind::Context, "before: sku,iva,p"),
                l(Kind::Del, "B,21,2"),
                l(Kind::Add, "C,3"),
            ]
        );
    }

    #[test]
    fn keyless_moved_row_is_del_and_add() {
        let b: &[&[&str]] = &[&["a"], &["1"], &["2"]];
        let a: &[&[&str]] = &[&["a"], &["2"], &["1"]];
        let r = run(b, a, None).unwrap();
        assert_eq!(r.len(), 3);
        assert_eq!(r.iter().filter(|x| x.0 == Kind::Add).count(), 1);
        assert_eq!(r.iter().filter(|x| x.0 == Kind::Del).count(), 1);
        // Texto distinto: 10 y 10.0 no son iguales.
        let r = run(&[&["a"], &["10"]], &[&["a"], &["10.0"]], None).unwrap();
        assert_eq!(r.len(), 3);
    }

    #[test]
    fn no_common_columns_never_equal() {
        let r = run(&[&["a"], &["1"]], &[&["b"], &["1"]], None).unwrap();
        assert_eq!(
            r,
            vec![
                l(Kind::Context, "table 0: b"),
                l(Kind::Change, "columns: [-a-]{+b+}"),
                l(Kind::Context, "before: a"),
                l(Kind::Del, "1"),
                l(Kind::Add, "1"),
            ]
        );
    }

    #[test]
    fn one_sided_tables() {
        let t = rows(&[&["a", "b"], &["1", "2"]]);
        let h = rows(&[&["a", "b"]]);
        let mut w = Work(1000);
        let r = diff(None, Some(Table { index: 3, rows: &t }), None, &mut w).unwrap();
        assert_eq!(r[0], Line::new(Kind::Context, "table 3: a,b"));
        assert_eq!(r[1], Line::new(Kind::Add, "1,2"));
        let r = diff(Some(Table { index: 2, rows: &t }), None, None, &mut w).unwrap();
        assert_eq!(r[1], Line::new(Kind::Del, "1,2"));
        let r = diff(None, Some(Table { index: 3, rows: &h }), None, &mut w).unwrap();
        assert_eq!(r[1], Line::new(Kind::Change, "columns: {+a,b+}"));
        let r = diff(Some(Table { index: 3, rows: &h }), None, None, &mut w).unwrap();
        assert_eq!(r[1], Line::new(Kind::Change, "columns: [-a,b-]"));
    }

    #[test]
    fn irregular_rows_do_not_panic() {
        let b: &[&[&str]] = &[&["k", "a"], &["x"], &["y", "1"]];
        let a: &[&[&str]] = &[&["k", "a"], &["x", "1"]];
        assert!(run(b, a, Some("k")).is_ok());
        assert!(run(b, a, None).is_ok());
    }

    #[test]
    fn big_keyed_table_is_fast() {
        let mk = |n: usize, off: usize| -> Vec<Vec<String>> {
            std::iter::once(vec!["k".to_owned(), "v".to_owned()])
                .chain((0..n).map(|i| vec![i.to_string(), (i + off).to_string()]))
                .collect()
        };
        let (b, a) = (mk(100_000, 0), mk(100_000, 1));
        let mut w = Work(0);
        let r = diff(
            Some(Table { index: 0, rows: &b }),
            Some(Table { index: 0, rows: &a }),
            Some("k"),
            &mut w,
        )
        .unwrap();
        assert_eq!(r.len(), 100_001);
    }
}
