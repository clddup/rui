use rquickjs::{Array, CatchResultExt, Context, Ctx, Function, Module, Persistent, Runtime, Value};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

include!("store.rs");
enum Slot {
    Text(String),
    Flag(bool),
}

#[cfg(feature = "scroll-probe")]
thread_local! {
    pub(crate) static JS_CALLS: Cell<usize> = const { Cell::new(0) };
}

type Callback = Persistent<Function<'static>>;

// Rust drops fields in declaration order: release all JS handles before
// their context. The thread-local cache never pins the last window.
struct Engine {
    trace: Option<Rc<Trace>>,
    #[allow(dead_code)]
    system: Rc<monitor::System>,
    factory: Callback,
    context: Context,
    deadline: Rc<Cell<Instant>>,
}
thread_local! {
    static APP_ENGINE: RefCell<Weak<Engine>> = const { RefCell::new(Weak::new()) };
}

impl Engine {
    fn shared() -> Result<Rc<Self>, String> {
        Self::cached(
            &APP_ENGINE,
            include_str!(concat!(env!("OUT_DIR"), "/App.js")),
        )
    }

    fn cached(
        key: &'static std::thread::LocalKey<RefCell<Weak<Self>>>,
        source: &'static str,
    ) -> Result<Rc<Self>, String> {
        key.with(|cache| {
            if let Some(engine) = cache.borrow().upgrade() {
                return Ok(engine);
            }
            let engine = Self::new(source)?;
            cache.replace(Rc::downgrade(&engine));
            Ok(engine)
        })
    }

    fn new(source: &str) -> Result<Rc<Self>, String> {
        let runtime = Runtime::new().map_err(|e| e.to_string())?;
        runtime.set_memory_limit(8 * 1024 * 1024);
        let deadline = Rc::new(Cell::new(Instant::now() + Duration::from_secs(1)));
        let clock = deadline.clone();
        runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= clock.get())));
        let context = Context::full(&runtime).map_err(|e| e.to_string())?;
        let tracker = Rc::new(Trace::default());
        let system = Rc::new(monitor::System::new(tracker.clone()));
        let trace = source.contains("rust:monitor").then_some(tracker);
        let factory = context.with(|cx| {
            let init = || -> rquickjs::Result<Callback> {
                register(&cx, &system)?;
                Module::declare(cx.clone(), "rui", include_str!("reactive.js"))?;
                Module::declare(cx.clone(), "App.js", source)?;
                let (entry, ready) = Module::declare(
                    cx.clone(),
                    "entry.js",
                    r#"
                    import { mount } from "rui";
                    import App from "App.js";
                    export function create(trace) { return mount(App, trace); }
                "#,
                )?
                .eval()?;
                ready.finish::<()>()?;
                let factory: Function = entry.get("create")?;
                Ok(Persistent::save(&cx, factory))
            };
            init().catch(&cx).map_err(|e| e.to_string())
        })?;
        Ok(Rc::new(Self {
            system,
            trace,
            factory,
            context,
            deadline,
        }))
    }

    fn reset_deadline(&self) {
        self.deadline
            .set(Instant::now() + Duration::from_millis(100));
    }
}

pub struct Script {
    handler: Callback,
    engine: Rc<Engine>,
    dependencies: Vec<u64>,
    slots: Vec<Slot>,
    schema: &'static [u8],
}

impl Script {
    pub fn open() -> Result<Self, String> {
        Self::mount(
            Engine::shared()?,
            include_bytes!(concat!(env!("OUT_DIR"), "/slots.txt")),
        )
    }

    #[cfg(test)]
    fn load(source: &str, schema: &'static [u8]) -> Result<Self, String> {
        Self::mount(Engine::new(source)?, schema)
    }

    fn mount(engine: Rc<Engine>, schema: &'static [u8]) -> Result<Self, String> {
        engine.reset_deadline();
        let handler = engine.context.with(|cx| {
            let create = || -> rquickjs::Result<Callback> {
                let factory = engine.factory.clone().restore(&cx)?;
                let handler: Function = if let Some(trace) = engine.trace.clone() {
                    let select = Function::new(cx.clone(), move |i: usize| trace.select(i))?;
                    factory.call((select,))?
                } else {
                    factory.call(())?
                };
                Ok(Persistent::save(&cx, handler))
            };
            create().catch(&cx).map_err(|e| e.to_string())
        })?;
        let mut script = Self {
            dependencies: if engine.trace.is_some() {
                vec![0; schema.len()]
            } else {
                vec![]
            },
            handler,
            engine,
            slots: Vec::with_capacity(schema.len()),
            schema,
        };
        script.run(-1)?;
        if script.slots.len() != schema.len() {
            return Err("missing TSX binding".into());
        }
        Ok(script)
    }

    fn run(&mut self, id: i32) -> Result<(), String> {
        self.invoke(id, None)
    }

    fn invoke(&mut self, id: i32, payload: Option<&str>) -> Result<(), String> {
        self.patch(id, payload, None).map(drop)
    }

    fn patch(
        &mut self,
        id: i32,
        payload: Option<&str>,
        indices: Option<Vec<usize>>,
    ) -> Result<Vec<usize>, String> {
        #[cfg(feature = "scroll-probe")]
        JS_CALLS.with(|n| n.set(n.get() + 1));
        self.engine.reset_deadline();
        self.engine.context.with(|cx| {
            let patch = || -> rquickjs::Result<Vec<(usize, Slot)>> {
                let handler = self.handler.clone().restore(&cx)?;
                let changes: Array = if let Some(slots) = indices {
                    handler.call((id, slots))?
                } else {
                    match payload {
                        Some(text) => handler.call((id, text))?,
                        None => handler.call((id,))?,
                    }
                };
                changes
                    .iter::<Array>()
                    .map(|pair| {
                        let pair = pair?;
                        let index = pair.get::<u32>(0)? as usize;
                        let value: Value = pair.get(1)?;
                        let slot = match value.as_bool() {
                            Some(flag) => Slot::Flag(flag),
                            None => Slot::Text(value.get()?),
                        };
                        Ok((index, slot))
                    })
                    .collect()
            };
            if let Some(t) = &self.engine.trace {
                std::mem::swap(&mut *t.masks.borrow_mut(), &mut self.dependencies);
            }
            let changes = patch().catch(&cx).map_err(|e| e.to_string());
            if let Some(t) = &self.engine.trace {
                t.current.set(None);
                std::mem::swap(&mut *t.masks.borrow_mut(), &mut self.dependencies);
            }
            let mut changed = Vec::new();
            for (index, value) in changes? {
                changed.push(index);
                let kind = match value {
                    Slot::Text(_) => b't',
                    Slot::Flag(_) => b'f',
                };
                if self.schema.get(index) != Some(&kind) {
                    return Err(format!("unexpected TSX binding at {index}"));
                }
                if id == -1 && index == self.slots.len() {
                    self.slots.push(value);
                } else {
                    *self.slots.get_mut(index).ok_or("invalid TSX slot")? = value;
                }
            }
            Ok(changed)
        })
    }

    pub fn dispatch(&mut self, id: usize) -> Result<(), String> {
        self.run(i32::try_from(id).map_err(|e| e.to_string())?)
    }

    pub fn text(&self, i: usize) -> &str {
        match &self.slots[i] {
            Slot::Text(s) => s,
            Slot::Flag(true) => "true",
            Slot::Flag(false) => "false",
        }
    }

    pub fn flag(&self, i: usize) -> bool {
        matches!(self.slots[i], Slot::Flag(true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cart() {
        let mut a = Script::open().unwrap();
        let mut b = Script::open().unwrap();
        assert!(Rc::ptr_eq(&a.engine, &b.engine));
        assert_eq!(a.text(4), "合计   ¥25.00");
        assert!(a.flag(0));
        assert!(a.flag(5));
        a.dispatch(1).unwrap();
        assert_eq!(a.text(4), "合计   ¥50.00");
        assert_eq!(a.text(1), "2");
        assert!(!a.flag(0));
        assert!(!a.flag(5));
        assert_eq!(b.text(1), "1");
        b.dispatch(2).unwrap();
        assert_eq!(b.text(3), "已选择");
        assert_eq!(a.text(3), "未选择");
        a.dispatch(2).unwrap();
        assert_eq!(a.text(3), "已选择");
        a.dispatch(3).unwrap();
        assert_eq!(a.text(3), "未选择");
        assert!(a.flag(5));
        assert_eq!(a.text(1), "1");
    }

    #[test]
    fn dependencies_follow_branches_and_batch_writes() {
        let mut vm = Script::load(
            r#"
            export default function App(reactive) {
                const state = reactive({left:true, a:1, b:2});
                let count = 0;
                return [[() => (++count) + ":" + (state.left ? state.a : state.b)],
                    [() => {state.a = 1; state.b = 3},
                     () => {state.left = false; state.a = 2; state.b = 4},
                     () => state.a++]];
            }
        "#,
            b"t",
        )
        .unwrap();
        assert_eq!(vm.text(0), "1:1");
        vm.dispatch(0).unwrap();
        assert_eq!(vm.text(0), "1:1");
        vm.dispatch(1).unwrap();
        assert_eq!(vm.text(0), "2:4");
        vm.dispatch(2).unwrap();
        assert_eq!(vm.text(0), "2:4");
    }

    #[test]
    fn invalid_bindings_and_out_of_range_rust_arguments_are_rejected() {
        assert!(Script::load("export default function App(){return [[], []]}", b"t").is_err());
        assert!(
            Script::load(
                "export default function App(){return [[()=> true], []]}",
                b"t"
            )
            .is_err()
        );
        assert!(checked_u32(1.25).is_err());
        assert!(checked_u32(-1.0).is_err());
    }

    #[test]
    fn exceptions_and_timeouts_are_local() {
        let engine = Engine::new(
            r#"
            export default function App(reactive) {
                const s = reactive({ n:0 })
                return [[() => s.n],[
                  () => {s.n++; throw Error("fail")},
                  () => {while(true) {}},
                  () => s.n++]]
            }
        "#,
        )
        .unwrap();
        let mut good = Script::mount(engine.clone(), b"t").unwrap();
        for id in 0..2 {
            let mut bad = Script::mount(engine.clone(), b"t").unwrap();
            let err = bad.dispatch(id).unwrap_err();
            assert!(err.contains(["fail", "interrupt"][id]), "{err}");
            drop(bad);
            good.dispatch(2).unwrap();
            assert_eq!(good.text(0), (id + 1).to_string());
        }
    }

    #[test]
    fn mount_churn_and_final_release() {
        let mut keeper = Script::open().unwrap();
        let weak = Rc::downgrade(&keeper.engine);
        let usage = || {
            let rt = keeper.engine.context.runtime();
            rt.run_gc();
            rt.memory_usage().memory_used_size
        };
        let churn = || {
            for _ in 0..200 {
                let mut sibling = Script::open().unwrap();
                sibling.dispatch(1).unwrap();
                assert_eq!(sibling.text(1), "2");
            }
            usage()
        };
        let warm = churn();
        let after = churn();
        eprintln!("live JS bytes after 200 / 400 mounts: {warm} / {after}");
        assert!(after <= warm + 4096);
        keeper.dispatch(2).unwrap();
        assert_eq!(keeper.text(1), "1");
        drop(keeper);
        assert!(weak.upgrade().is_none());
        let fresh = Script::open().unwrap();
        assert_eq!(fresh.text(3), "未选择");
    }

    #[test]
    fn script_failure_is_reported() {
        let mut vm = Script::load(
            "export default function App(){ return [[],[()=>{throw Error('bad click')}]] }",
            b"",
        )
        .unwrap();
        assert!(vm.dispatch(0).unwrap_err().contains("bad click"));
        assert!(Script::load("throw Error('bad setup')", b"").is_err());
    }
}
