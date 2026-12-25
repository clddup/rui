// Test-only complete snapshots; these are not a proposed runtime cache.
mod starter {
    include!(concat!(env!("OUT_DIR"), "/starter.rs"));

    impl PartialEq for Item {
        fn eq(&self, rhs: &Self) -> bool {
            (self.id, &self.title, self.done) == (rhs.id, &rhs.title, rhs.done)
        }
    }

    fn step(s: &mut State, i: usize) -> &'static str {
        match i % 8 {
            0 => {
                s.edit(format!("row {i}"));
                "edit"
            }
            1 => {
                s.add();
                "add"
            }
            2 => {
                s.theme(i % 16 == 2);
                "theme"
            }
            3 => {
                s.check(s.next_id.saturating_sub(1), true);
                "check"
            }
            4 => {
                s.check_all(true);
                "check_all"
            }
            5 => {
                s.clear();
                "clear"
            }
            6 => {
                s.edit(" ".into());
                "edit"
            }
            _ => {
                s.add();
                "add"
            }
        }
    }

    #[test]
    fn actual_starter_methods_cover_all_changed_roots() {
        let mut s = State::default();
        let mut baseline = State::default();
        assert_eq!(candidate("check"), Some(bit("items")));
        let mut changed_events = 0;
        for i in 0..10_000 {
            let method = step(&mut s, i);
            let dirty = changed(&s, &baseline);
            let mask = candidate(method).expect("reviewed Starter actions must resolve");
            assert_eq!(dirty & !mask, 0, "step {i} {method}");
            changed_events += usize::from(dirty != 0);
            step(&mut baseline, i);
            assert_eq!(changed(&s, &baseline), 0);
            assert_eq!(s.completed(), baseline.completed());
        }
        assert!(changed_events > 5000);
    }
}

mod probe {
    macro_rules! mutate {
        ($s:ident) => {
            $s.other += 1
        };
    }
    include!(concat!(env!("OUT_DIR"), "/probe.rs"));

    mod external {
        use super::*;
        pub fn number(n: i32) -> i32 {
            n * 2
        }
        pub fn user(n: i32) -> User {
            User { name: text(n) }
        }
        pub fn items(n: i32) -> Vec<i32> {
            vec![n, n + 1]
        }
        pub fn text(n: i32) -> String {
            n.to_string()
        }
        pub fn append(items: &mut Vec<i32>) {
            items.push(42)
        }
        pub fn mutate(s: &mut State) {
            s.enabled = !s.enabled;
            s.user.name.clear();
        }
    }

    #[test]
    fn ordinary_values_borrows_and_escape() {
        assert_eq!(
            candidate("finish"),
            Some(bit("user") | bit("items") | bit("content") | bit("count"))
        );
        assert_eq!(candidate("nested"), Some(bit("user")));
        assert_eq!(candidate("append"), Some(bit("content")));
        assert_eq!(candidate("alias"), Some(bit("items")));
        assert_eq!(candidate("rhs"), Some(bit("other") | bit("count")));
        for opaque in ["opaque", "reset", "hidden", "unseen"] {
            assert_eq!(candidate(opaque), None);
        }
    }

    fn amount(s: &State) -> (i32, u64) {
        if s.enabled {
            (s.count, bit("count") | bit("enabled"))
        } else {
            (s.other, bit("other") | bit("enabled"))
        }
    }

    #[test]
    fn compare_dynamic_reads_to_full_evaluation() {
        let mut s = State::default();
        let mut last = tracked(&s);
        let mut evals = 1;
        let mut rand = 27u32;
        for i in 0..10_000 {
            let old = s.clone();
            rand = rand.wrapping_mul(1664525).wrapping_add(1013904223);
            macro_rules! run {
                ($method:ident $(,$arg:expr)*) => {{
                    let name = stringify!($method);
                    let refresh = dispatch(&mut s,last.1,candidate(name),|state|state.$method($($arg),*));
                    (name, refresh)
                }}
            }
            let (method, refresh) = match if i == 0 { 0 } else { rand >> 28 } {
                0 | 1 => run!(choose),
                2 => run!(finish, i),
                3 => run!(same),
                4 => run!(alias),
                5 => run!(nested, "用户".into()),
                6 => run!(opaque),
                7 => run!(hidden),
                8 => run!(reset),
                9 => run!(rhs),
                _ => run!(append, "文字"),
            };
            let delta = changed(&old, &s);
            let mask = candidate(method);
            assert_eq!(delta & !mask.unwrap_or(u64::MAX), 0, "step {i} {method}");
            assert_eq!(refresh, mask.is_none_or(|m| m & last.1 & delta != 0));
            if refresh {
                last = tracked(&s);
                evals += 1;
            }
            // Includes the read set after an equal-output branch change.
            assert_eq!(last, amount(&s));
        }
        assert!(evals < 8000);
        println!("dynamic {evals}/10001 evaluations");
    }
}
