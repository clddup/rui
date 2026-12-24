use crate::feed::Sample;
use rui_kit::{Row, Rows, Table::Sort};
use std::sync::Arc;

pub(crate) struct Query(pub Arc<Sample>, pub Sort, pub String);

impl PartialEq for Query {
    fn eq(&self, other: &Self) -> bool {
        // A new sample timestamp or error changes the status, not the rows.
        Arc::ptr_eq(&self.0.data, &other.0.data) && self.1 == other.1 && self.2 == other.2
    }
}

impl Query {
    fn ordered(&self) -> Vec<Row> {
        let Self(sample, sort, filter) = self;
        let filter = filter.trim().to_lowercase();
        let mut visible: Vec<_> = sample
            .data
            .iter()
            .filter(|(pid, row)| {
                filter.is_empty()
                    || row.name.to_lowercase().contains(&filter)
                    || pid.to_string().contains(&filter)
            })
            .collect();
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

    pub fn table(&self) -> (Rows, usize) {
        let rows = self.ordered();
        let count = rows.len();
        (Rows::new(rows), count)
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
        let id = sample.data[&9].key(9);
        let mut query = Query(Arc::new(sample), Sort::Descending(2), String::new());
        let failed = Arc::new(query.0.next(parse("")));
        assert!(query == Query(failed, query.1, String::new()));
        assert_eq!(
            query
                .ordered()
                .iter()
                .map(|r| r.cells[1].as_str())
                .collect::<Vec<_>>(),
            ["18", "3", "9"]
        );
        query.1 = Sort::Ascending(3);
        query.2 = "wOrK".into();
        let (rows, n) = query.table();
        assert_eq!(n, 2);
        assert_eq!(rows.get(&id).unwrap().cells[3], "2.0");
        query.2 = "Helper".into();
        assert!(query.table().0.get(&id).is_none());
        query.2.clear();
        query.0 = Arc::new(query.0.next(parse("18 7 8192 Worker B")));
        assert!(query.table().0.get(&id).is_none());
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
    let mut sample = Sample::default();
    let mut rebuild = Vec::new();
    let mut replay = Vec::new();
    for tick in 0..110 {
        sample = sample.next(Ok(demo(tick)));
        let run = |times: &mut Vec<u128>, revision| {
            // Change only the status on the second read.
            let status = Arc::new(Sample {
                tick: tick * 2 + revision,
                data: sample.data.clone(),
                error: None,
            });
            let query = Query(status, Sort::Descending(2), String::new());
            let start = Instant::now();
            let (rows, count) = black_box(memo.get(black_box(query)));
            let elapsed = start.elapsed();
            assert_eq!(count, 1000);
            if tick >= 10 {
                times.push(elapsed.as_nanos());
            }
            rows
        };
        let original = run(&mut rebuild, 1);
        assert_eq!(original, run(&mut replay, 2));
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
