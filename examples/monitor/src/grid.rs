use crate::feed::Data;
#[cfg(test)]
use crate::feed::Sample;
use rui_kit::{Row, Rows, Table::Sort};
use std::rc::Rc;

#[derive(PartialEq)]
pub(crate) struct Filter(pub Data, pub String);

#[derive(Clone)]
pub(crate) struct Matches {
    data: Data,
    ids: Option<Rc<[u32]>>,
}

impl PartialEq for Matches {
    fn eq(&self, other: &Self) -> bool {
        self.data == other.data
            && match (&self.ids, &other.ids) {
                (None, None) => true,
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                _ => false,
            }
    }
}

impl Matches {
    pub fn filtered_count(&self) -> Option<usize> {
        self.ids.as_ref().map(|ids| ids.len())
    }

    pub fn len(&self) -> usize {
        self.filtered_count().unwrap_or(self.data.rows().len())
    }
}

impl Filter {
    pub fn matches(&self) -> Matches {
        let filter = self.1.trim().to_lowercase();
        let ids = (!filter.is_empty()).then(|| {
            self.0
                .rows()
                .iter()
                .filter_map(|(&pid, row)| {
                    (row.name.to_lowercase().contains(&filter) || pid.to_string().contains(&filter))
                        .then_some(pid)
                })
                .collect()
        });
        Matches {
            data: self.0.clone(),
            ids,
        }
    }
}

#[derive(PartialEq)]
pub(crate) struct Query(pub Matches, pub Sort);

impl Matches {
    // Both iterators enumerate the filtered source in ascending PID order.
    fn entries(&self) -> Box<dyn ExactSizeIterator<Item = (&u32, &crate::feed::Process)> + '_> {
        let data = self.data.rows();
        match &self.ids {
            None => Box::new(data.iter()),
            Some(ids) => Box::new(ids.iter().map(|id| (id, &data[id]))),
        }
    }

    fn rows(&self) -> Rows {
        #[cfg(test)]
        crate::interaction::FORMATS.update(|n| n + 1);
        Rows::new(self.entries().map(|(&pid, row)| {
            Row::new(
                row.key(pid),
                [
                    row.name.clone(),
                    pid.to_string(),
                    format!("{:.1}", row.cpu),
                    rss_mib(row.rss),
                ],
            )
        }))
    }
}

// One decimal, round to nearest (ties to even), without a lossy u64 -> f64
// conversion. Split before scaling so even u64::MAX fits.
fn rss_mib(kib: u64) -> String {
    let fraction = (kib % 1024) * 10;
    let mut tenths = (kib / 1024) * 10 + fraction / 1024;
    let remainder = fraction % 1024;
    if remainder > 512 || (remainder == 512 && tenths % 2 == 1) {
        tenths += 1;
    }
    format!("{}.{}", tenths / 10, tenths % 10)
}

// Per ProcessGrid, one formatted snapshot and one permutation. Even the
// default order goes through the second memo to evict the previous snapshot.
pub(crate) struct TableCache {
    source: rui::Memo<Matches, Rows>,
    view: rui::Memo<(Query, Rows), Rows>,
}

impl Default for TableCache {
    fn default() -> Self {
        Self {
            source: rui::Memo::new(Matches::rows),
            view: rui::Memo::new(Self::ordered),
        }
    }
}

impl TableCache {
    pub fn get(&self, query: Query) -> Rows {
        let rows = self.source.get(query.0.clone());
        self.view.get((query, rows))
    }

    fn ordered((Query(matches, sort), rows): &(Query, Rows)) -> Rows {
        #[cfg(test)]
        crate::interaction::TABLES.update(|n| n + 1);
        match sort {
            Sort::Ascending(1) => return rows.clone(),
            Sort::Descending(1) => return rows.sorted_by_source_index(|a, b| b.cmp(&a)),
            _ => {}
        }
        let visible: Vec<_> = matches.entries().collect();
        rows.sorted_by_source_index(|i, j| {
            let (a, left) = visible[i];
            let (b, right) = visible[j];
            let order = match sort.column() {
                0 => left.name.cmp(&right.name),
                2 => left.cpu.total_cmp(&right.cpu),
                _ => left.rss.cmp(&right.rss),
            };
            (if matches!(sort, Sort::Descending(_)) {
                order.reverse()
            } else {
                order
            })
            .then(a.cmp(b))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feed::parse;
    #[test]
    fn rss_formats_every_fraction_including_ties_and_carry() {
        for kib in 0..4096 {
            assert_eq!(rss_mib(kib), format!("{:.1}", kib as f64 / 1024.));
        }
        assert_eq!(rss_mib((1_u64 << 53) + 257), "8796093022208.3");
        assert_eq!(rss_mib(u64::MAX), "18014398509481984.0");
    }

    #[test]
    fn numbers_sort_numerically_and_selection_follows_identity() {
        let sample =
            Sample::default().next(parse("9 2 2048 Worker\n18 11 8192 Worker B\n3 2 64 Helper"));
        let id = sample.data.rows()[&9].key(9);
        let mut filter = Filter(sample.data.clone(), String::new());
        let cache = TableCache::default();
        let rows = cache.get(Query(filter.matches(), Sort::Descending(2)));
        let failed = sample.next(parse(""));
        assert!(filter == Filter(failed.data, String::new()));
        assert_eq!(
            [0, 1, 2].map(|i| rows.row_at(i).unwrap().cells[1].as_str()),
            ["18", "3", "9"]
        );
        filter.1 = "wOrK".into();
        let matches = filter.matches();
        assert_eq!(matches.len(), 2);
        let rows = cache.get(Query(matches, Sort::Ascending(3)));
        assert_eq!(rows.get(&id).unwrap().cells[3], "2.0");
        filter.1 = "Helper".into();
        assert!(
            cache
                .get(Query(filter.matches(), Sort::Ascending(3)))
                .get(&id)
                .is_none()
        );
        filter.1.clear();
        filter.0 = sample.next(parse("18 7 8192 Worker B")).data;
        assert!(
            cache
                .get(Query(filter.matches(), Sort::Ascending(1)))
                .get(&id)
                .is_none()
        );
    }

    #[test]
    fn default_order_releases_the_previous_filtered_source() {
        let sample = Sample::default().next(parse("9 2 2048 Worker\n18 11 8192 Worker B"));
        let matches = Filter(sample.data, "worker".into()).matches();
        let weak = Rc::downgrade(matches.ids.as_ref().unwrap());
        let cache = TableCache::default();
        cache.get(Query(matches, Sort::Descending(2)));
        assert!(weak.upgrade().is_some());
        cache.get(Query(
            Filter(Data::default(), String::new()).matches(),
            Sort::Ascending(1),
        ));
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn filtered_sort_shares_cells_and_orders_by_unrounded_values() {
        let sample = Sample::default().next(parse(
            "2 1 500 Other\n9 2.01 2049 Worker\n18 2.02 2048 Worker B\n21 2.01 2050 Worker C",
        ));
        let matches = Filter(sample.data, "worker".into()).matches();
        let cache = TableCache::default();
        let view = |sort| cache.get(Query(matches.clone(), sort));
        let source = view(Sort::Ascending(1));
        for (sort, expected) in [
            (Sort::Descending(0), ["21", "18", "9"]),
            (Sort::Descending(2), ["18", "9", "21"]),
            (Sort::Ascending(2), ["9", "21", "18"]),
            (Sort::Ascending(3), ["18", "9", "21"]),
            (Sort::Descending(3), ["21", "9", "18"]),
            (Sort::Descending(1), ["21", "18", "9"]),
            (Sort::Ascending(1), ["9", "18", "21"]),
        ] {
            let rows = view(sort);
            assert_eq!(rows, view(sort));
            for (i, pid) in expected.into_iter().enumerate() {
                let row = rows.row_at(i).unwrap();
                assert_eq!(row.cells[1], pid);
                assert_eq!(row.cells[2..], ["2.0", "2.0"]);
                assert!(std::ptr::eq(source.get(&row.id).unwrap(), row));
            }
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "Release measurement: data preparation, not rendering"]
fn table_cost() {
    use crate::feed::demo;
    use std::{hint::black_box, time::Instant};
    assert!(!black_box(cfg!(debug_assertions)), "use --release");
    let memo = TableCache::default();
    let search = rui::Memo::new(Filter::matches);
    let mut sample = Sample::default();
    let mut rebuild = Vec::new();
    let mut replay = Vec::new();
    for tick in 0..110 {
        sample = sample.next(Ok(demo(tick)));
        let run = |times: &mut Vec<u128>| {
            let filter = Filter(sample.data.clone(), String::new());
            let start = Instant::now();
            let matches = search.get(black_box(filter));
            let count = matches.len();
            let rows = black_box(memo.get(Query(matches, Sort::Descending(2))));
            let elapsed = start.elapsed();
            assert_eq!(count, 1000);
            if tick >= 10 {
                times.push(elapsed.as_nanos());
            }
            rows
        };
        let original = run(&mut rebuild);
        assert_eq!(original, run(&mut replay));
    }
    for (label, mut samples) in [("new rows", rebuild), ("same rows", replay)] {
        samples.sort_unstable();
        println!(
            "{label} n={} p50={} ns p95={} ns",
            samples.len(),
            samples[49],
            samples[94]
        );
    }
}
