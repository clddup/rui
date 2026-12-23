// A JS runtime is shared on one UI thread. Mask state is swapped into it
// only during one synchronous dispatch, never retained between mounts.
#[derive(Default)]
struct Trace {
    current: Cell<Option<usize>>,
    masks: RefCell<Vec<u64>>,
}
impl Trace {
    fn select(&self, slot: usize) {
        self.masks.borrow_mut()[slot] = 0;
        self.current.set(Some(slot));
    }
}
struct Signal<T> {
    bit: u64,
    value: Cell<T>,
    trace: Rc<Trace>,
}
impl<T: Copy + Default + PartialEq> Signal<T> {
    fn new(index: u32, trace: Rc<Trace>) -> Self {
        Self {
            bit: 1u64 << index,
            value: Cell::default(),
            trace,
        }
    }
    fn get(&self) -> T {
        if let Some(slot) = self.trace.current.get() {
            self.trace.masks.borrow_mut()[slot] |= self.bit;
        }
        self.value.get()
    }
    fn write(&self, next: T) -> u64 {
        if self.value.replace(next) != next {
            self.bit
        } else {
            0
        }
    }
}
mod monitor {
    include!("monitor.rs");
}
include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
fn checked_u32(value: f64) -> rquickjs::Result<u32> {
    if value == f64::from(value as u32) {
        Ok(value as u32)
    } else {
        Err(rquickjs::Error::new_from_js("number", "u32"))
    }
}
#[allow(dead_code)]
#[derive(Clone)]
pub struct Store(Rc<monitor::System>);
#[allow(dead_code)]
impl Store {
    pub fn apply(&self, snapshot: &Snapshot) -> u64 {
        self.0.apply(snapshot)
    }
    pub fn field(&self, key: &str) -> (u64, String) {
        let (bit, text) = self.0.display(key);
        (1 << bit, text)
    }
}
#[allow(dead_code)]
impl Script {
    pub fn store(&self) -> Store {
        Store(self.engine.system.clone())
    }
    // None: all affected values can be served natively; no VM crossing.
    pub fn refresh(&mut self, mask: u64) -> Result<Option<Vec<usize>>, String> {
        let indices: Vec<_> = self
            .dependencies
            .iter()
            .enumerate()
            .filter_map(|(i, deps)| (deps & mask != 0).then_some(i))
            .collect();
        if indices.is_empty() {
            return Ok(None);
        }
        self.patch(-2, None, Some(indices)).map(Some)
    }
    pub fn action(&mut self, id: usize) -> Result<Vec<usize>, String> {
        self.patch(i32::try_from(id).map_err(|e| e.to_string())?, None, None)
    }
}

#[cfg(test)]
mod store_tests {
    use super::*;
    #[test]
    fn subscriptions_follow_nested_methods_and_detach_on_branch_change() {
        let source = r#"import {system} from "rust:monitor";
          export default function App(reactive) {
            const s=reactive({enabled:true});
            return [[()=>s.enabled?system.loadLevel():"paused",()=>system.memoryMib],
                    [()=>s.enabled=!s.enabled]];
          }"#;
        let engine = Engine::new(source).unwrap();
        let mut a = Script::mount(engine.clone(), b"tt").unwrap();
        let mut b = Script::mount(engine, b"tt").unwrap();
        let store = a.store();
        let mut data = Snapshot {
            cpu: 93,
            memory_mib: 97,
            total_mib: 100,
            ..Default::default()
        };
        let mask = store.apply(&data);
        assert_eq!(a.refresh(mask).unwrap().unwrap(), vec![0, 1]);
        b.refresh(mask).unwrap();
        assert_eq!(a.text(0), "CPU 繁忙");
        assert_eq!(store.apply(&data), 0);
        data.total_mib = 101;
        assert!(a.refresh(store.apply(&data)).unwrap().is_none());
        a.action(0).unwrap();
        data.cpu = 5;
        let mask = store.apply(&data);
        assert!(a.refresh(mask).unwrap().is_none());
        b.refresh(mask).unwrap();
        assert_eq!(a.text(0), "paused");
        assert_eq!(b.text(0), "内存使用率较高");
        assert_eq!(a.action(0).unwrap(), vec![0]);
        assert_eq!(a.text(0), b.text(0));
        data.sequence = 901;
        let mask = store.apply(&data);
        assert_eq!(store.field("sequence"), (mask, "901".to_string()));
        assert!(a.refresh(mask).unwrap().is_none());
    }
    #[test]
    fn native_exports_and_read_only_fields_are_checked() {
        let mut vm=Script::load(r#"import {system} from "rust:monitor";
            import {total} from "rust:cart";
            export default function App(){return [[()=>total(100,system.cpu)],[()=>system.cpu=3,()=>total(-1,1)]]}"#,b"t").unwrap();
        assert!(vm.dispatch(0).is_err());
        assert!(vm.dispatch(1).is_err());
    }
}

#[cfg(feature = "desktop")]
#[allow(dead_code)]
pub fn monitor_script() -> Result<Script, String> {
    thread_local! {static ENGINE:RefCell<Weak<Engine>>=const{RefCell::new(Weak::new())};}
    Script::mount(
        Engine::cached(
            &ENGINE,
            include_str!(concat!(env!("OUT_DIR"), "/monitor.js")),
        )?,
        include_bytes!(concat!(env!("OUT_DIR"), "/monitor.slots")),
    )
}
