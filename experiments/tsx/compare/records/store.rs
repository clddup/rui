// The three Rust-owned datasets use exactly the same store and transformations.
use std::{collections::HashMap, ops::Range, rc::Rc};
type RustRows = Rc<RefCell<Store>>;
type ModelRef = Rc<dyn Model>;
trait Model {
    fn count(&self) -> usize;
    fn position(&self, key: &str) -> usize;
    #[allow(dead_code)] // GPUI control directly borrows the same store.
    fn visit(&self, range: Range<usize>, render: &mut dyn FnMut(usize, &Row));
    fn change(&self, command: &str) -> usize;
    fn signature(&self) -> u32;
    fn positions(&self) -> usize {
        0
    }
    fn calls(&self) -> (usize, usize) {
        (0, 0)
    }
}

#[derive(Default)]
struct Store {
    data: Vec<Row>,
    by_id: HashMap<String, usize>,
    order: Vec<usize>,
    inverse: Vec<usize>,
}
fn store(n: usize) -> RustRows {
    let mut s = Store::default();
    for r in records(n) {
        assert!(!r.id.is_empty() && s.by_id.insert(r.id.clone(), s.data.len()).is_none());
        s.data.push(r);
    }
    Rc::new(RefCell::new(s))
}
impl Store {
    fn len(&self) -> usize {
        if self.order.is_empty() {
            self.data.len()
        } else {
            self.order.len()
        }
    }
    fn row(&self, i: usize) -> &Row {
        &self.data[if self.order.is_empty() {
            i
        } else {
            self.order[i]
        }]
    }
    fn index(&self, id: &str) -> usize {
        let i = self.by_id[id];
        if self.order.is_empty() {
            i
        } else {
            self.inverse[i]
        }
    }
}
impl Model for RefCell<Store> {
    fn count(&self) -> usize {
        self.borrow().len()
    }
    fn position(&self, key: &str) -> usize {
        self.borrow().index(key)
    }
    fn visit(&self, range: Range<usize>, render: &mut dyn FnMut(usize, &Row)) {
        let s = self.borrow();
        for i in range {
            render(i, s.row(i))
        }
    }
    fn change(&self, command: &str) -> usize {
        let mut s = self.borrow_mut();
        let n = s.data.len();
        match command {
            "edit" | "undo" => {
                let i = s.by_id["R-00001"];
                s.data[i].cells[2] = if command == "edit" {
                    "批次 999"
                } else {
                    "批次 001"
                }
                .into();
            }
            "reset" => {
                s.order = vec![];
                s.inverse = vec![];
            }
            "sort" | "filter" => {
                assert!(s.order.is_empty());
                let order = if command == "filter" {
                    (0..n)
                        .filter(|&i| s.data[i].cells[1] == "工程")
                        .collect::<Vec<_>>()
                } else {
                    let mut order: Vec<_> = (0..n).collect();
                    order.sort_by(|&a, &b| s.data[a].cells[1].cmp(&s.data[b].cells[1]));
                    order
                };
                let mut inverse = vec![usize::MAX; n];
                for (i, &j) in order.iter().enumerate() {
                    inverse[j] = i;
                }
                s.order = order;
                s.inverse = inverse;
            }
            _ => panic!("bad command"),
        }
        s.len()
    }
    // Outside timed sections. Include all IDs in order and the edited field.
    fn signature(&self) -> u32 {
        let s = self.borrow();
        let mut h = 0u32;
        for i in 0..s.len() {
            let row = s.row(i);
            assert_eq!(s.index(&row.id), i);
            h = h
                .wrapping_mul(31)
                .wrapping_add(row.id[2..].parse::<u32>().unwrap());
        }
        h ^ s.row(0).cells[2][7..].parse::<u32>().unwrap()
    }
}
