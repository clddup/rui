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

impl Query {
    fn ordered(&self) -> Vec<Row> {
        let Self(matches, sort) = self;
        let data = matches.data.rows();
        let mut visible: Vec<_> = match &matches.ids {
            None => data.iter().collect(),
            Some(ids) => ids.iter().map(|id| (id, &data[id])).collect(),
        };
        visible.sort_unstable_by(|&(a, left), &(b, right)| {
            let order = match sort.column() {
                0 => left.name.cmp(&right.name),
                1 => a.cmp(b),
                2 => left.cpu.total_cmp(&right.cpu),
                _ => left.rss.cmp(&right.rss),
            };
            (if matches!(sort, Sort::Descending(_)) {
                order.reverse()
            } else {
                order
            })
            .then(a.cmp(b))
        });
        visible
            .into_iter()
            .map(|(&pid, row)| {
                Row::new(
                    row.key(pid),
                    [
                        row.name.clone(),
                        pid.to_string(),
                        format!("{:.1}", row.cpu),
                        format!("{:.1}", row.rss as f64 / 1024.),
                    ],
                )
            })
            .collect()
    }

    pub fn table(&self) -> Rows {
        #[cfg(test)]
        crate::interaction::TABLES.update(|n| n + 1);
        #[cfg(test)]
        crate::interaction::FORMATS.update(|n| n + 1);
        Rows::new(self.ordered())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feed::parse;
    #[test]
    fn numbers_sort_numerically_and_selection_follows_identity() {
        let sample =
            Sample::default().next(parse("9 2 2048 Worker\n18 11 8192 Worker B\n3 2 64 Helper"));
        let id = sample.data.rows()[&9].key(9);
        let mut filter = Filter(sample.data.clone(), String::new());
        let mut query = Query(filter.matches(), Sort::Descending(2));
        let failed = sample.next(parse(""));
        assert!(filter == Filter(failed.data, String::new()));
        assert_eq!(
            query
                .ordered()
                .iter()
                .map(|r| r.cells[1].as_str())
                .collect::<Vec<_>>(),
            ["18", "3", "9"]
        );
        query.1 = Sort::Ascending(3);
        filter.1 = "wOrK".into();
        query.0 = filter.matches();
        let rows = query.table();
        assert_eq!(query.0.len(), 2);
        assert_eq!(rows.get(&id).unwrap().cells[3], "2.0");
        filter.1 = "Helper".into();
        query.0 = filter.matches();
        assert!(query.table().get(&id).is_none());
        filter.1.clear();
        filter.0 = sample.next(parse("18 7 8192 Worker B")).data;
        query.0 = filter.matches();
        assert!(query.table().get(&id).is_none());
    }
}

#[cfg(test)]
#[test]
#[ignore = "Release measurement: data preparation, not rendering"]
fn table_cost() {
    use crate::feed::demo;
    use std::{hint::black_box, time::Instant};
    assert!(!black_box(cfg!(debug_assertions)), "use --release");
    let memo = rui::Memo::new(Query::table);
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
