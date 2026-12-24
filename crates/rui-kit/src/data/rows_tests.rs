use super::{PAGE, Row, Rows};
use std::{hint::black_box, rc::Rc, time::Instant};

fn row(i: usize) -> Row {
    Row::new(
        format!("{i:06}"),
        [
            format!("Item {i}"),
            (i % 3).to_string(),
            (i / 100).to_string(),
        ],
    )
}

#[test]
fn streaming_index_rehashes_full_and_partial_pages_by_source_id() {
    let n = 17 * PAGE + 13;
    let key = |i| format!("目录/🚀/{i:05}\0尾");
    let stream = || {
        (0..n)
            .filter(|_| true) // No positive lower bound for preallocation.
            .map(|i| Row::new(key(i), [i.to_string()]))
    };
    let rows = Rows::new(stream());
    let mut sorted = rows.sorted_by(|a, b| b.id.cmp(&a.id));
    for i in 0..n {
        let id = key(i);
        assert_eq!(sorted.0.as_ref().unwrap().position(&id), Some(n - 1 - i));
        assert_eq!(sorted.get(&id).unwrap().cells[0], i.to_string());
        assert!(sorted.replace(Row::new(&id, ["changed"])).unwrap());
        assert_eq!(sorted.get(&id).unwrap().cells[0], "changed");
        assert_eq!(rows.get(&id).unwrap().cells[0], i.to_string());
    }
    assert_eq!(sorted.get(&key(n)), None);
    assert_eq!(rows.get("目录/🚀/00000"), None);
}

#[test]
fn duplicate_stops_even_for_unbounded_or_cross_page_input() {
    let repeated = Rows::new(std::iter::repeat_with(|| row(0)));
    assert_eq!(repeated.0.unwrap_err(), "Rui: duplicate row ID \"000000\"");
    let stream = (0..PAGE * 3)
        .map(row)
        .chain([row(PAGE - 1)])
        .chain(std::iter::once_with(|| panic!("read past duplicate")));
    assert_eq!(
        Rows::new(stream).0.unwrap_err(),
        format!("Rui: duplicate row ID {:?}", row(PAGE - 1).id)
    );
}

#[test]
fn edit_shares_other_cells_and_preserves_sorted_selection() {
    let n = 2 * PAGE + 1;
    let original = Rows::new((0..n).map(row));
    let sorted = original.sorted_by(|a, b| b.id.cmp(&a.id));
    assert_ne!(sorted, original);
    for i in [0, PAGE - 1, PAGE, n - 1] {
        let mut edited = sorted.clone();
        let mut next = row(i);
        next.cells[0] = "new".into();
        let id = next.id.clone();
        assert!(edited.replace(next.clone()).unwrap());
        assert_ne!(edited, sorted);
        assert_eq!(original.get(&id), Some(&row(i)));
        assert_eq!(sorted.get(&id), Some(&row(i)));
        assert_eq!(edited.get(&id), Some(&next));

        let old = sorted.0.as_ref().unwrap();
        let new = edited.0.as_ref().unwrap();
        assert_eq!(new.position(&id), Some(n - 1 - i));
        assert_eq!(new.row(n - 1 - i), &next);
        assert!(Rc::ptr_eq(&old.storage.by_id, &new.storage.by_id));
        assert!(Rc::ptr_eq(
            old.order.as_ref().unwrap(),
            new.order.as_ref().unwrap()
        ));
        for (j, (before, after)) in old.storage.pages.iter().zip(&new.storage.pages).enumerate() {
            assert_eq!(Rc::ptr_eq(before, after), j != i / PAGE);
            for (k, (a, b)) in before.iter().zip(after.iter()).enumerate() {
                assert_eq!(Rc::ptr_eq(a, b), j * PAGE + k != i);
            }
        }
        let resorted = edited.sorted_by(|a, b| b.cells[0].cmp(&a.cells[0]));
        assert_eq!(resorted.0.as_ref().unwrap().row(0), &next);
        assert!(edited.replace(row(i)).unwrap());
        assert_eq!(resorted.get(&id), Some(&next));
    }
}

#[test]
fn rejected_or_identical_edit_preserves_identity() {
    let mut rows = Rows::new([row(0)]);
    let saved = rows.clone();
    assert_ne!(rows, Rows::new([row(0)]));
    assert_eq!(rows.get("unknown"), None);
    assert!(rows.replace(row(1)).is_err());
    assert!(rows.replace(Row::new("", [""])).is_err());
    assert!(rows.replace(Row::new("000000", ["one"])).is_err());
    assert!(!rows.replace(row(0)).unwrap());
    assert_eq!(rows, saved);
    let mut invalid = Rows::new([row(0), row(0)]);
    let before = invalid.clone();
    assert_eq!(invalid.get("000000"), None);
    assert_eq!(
        invalid.replace(row(0)).unwrap_err(),
        before.0.as_ref().unwrap_err().as_str()
    );
    assert_eq!(invalid, before);
    assert!(Rows::default().replace(row(0)).is_err());
}

#[test]
#[ignore = "release-only row snapshot mutation benchmark"]
fn row_edit_cost() {
    assert!(black_box(!cfg!(debug_assertions)), "use --release");
    for size in [10_000, 100_000] {
        let raw: Vec<Row> = (0..size).map(row).collect();
        let source = Rows::new(raw.clone());
        for rebuild in [true, false] {
            let mut samples = Vec::new();
            for sample in 0..=21 {
                let index = sample * 7919 % size;
                let mut updated = row(index);
                updated.cells[0] = "Edited".into();
                let id = updated.id.clone();
                let start = Instant::now();
                let result = if rebuild {
                    let mut fresh = raw.clone();
                    fresh[index] = updated;
                    Rows::new(fresh)
                } else {
                    let mut fresh = source.clone();
                    assert!(fresh.replace(updated).unwrap());
                    fresh
                };
                let ns = start.elapsed().as_nanos();
                assert_eq!(result.get(&id).unwrap().cells[0], "Edited");
                assert_ne!(source.get(&id).unwrap().cells[0], "Edited");
                black_box(result);
                if sample > 0 {
                    samples.push(ns);
                }
            }
            samples.sort_unstable();
            println!(
                "rows={size} rebuild={rebuild} P50={} ns P95={} ns",
                samples[10], samples[19]
            );
        }
    }
}
