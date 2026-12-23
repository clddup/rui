// Compiled into the scroll fixture's bridge, not the framework.
use crate::Model;
use rquickjs::FromJs;
use std::ops::Range;
thread_local! { static CACHE: RefCell<Weak<Engine>> = const { RefCell::new(Weak::new()) }; }
fn scroll_engine() -> Result<Rc<Engine>, String> {
    Engine::cached(&CACHE, include_str!(concat!(env!("OUT_DIR"), "/scroll.js")))
}

struct JsRows {
    dispatch: Callback,
    engine: Rc<Engine>,
    count: Cell<usize>,
    ranges: Cell<usize>,
    positions: Cell<usize>,
}
pub fn js_store(n: usize) -> Rc<dyn Model> {
    let engine = scroll_engine().unwrap();
    engine.reset_deadline();
    let dispatch = engine.context.with(|cx| {
        let make = || -> rquickjs::Result<Callback> {
            let (module, ready) = Module::declare(
                cx.clone(),
                "Rows.js",
                include_str!(concat!(env!("OUT_DIR"), "/Rows.js")),
            )?
            .eval()?;
            ready.finish::<()>()?;
            let factory: Function = module.get("createRows")?;
            let f: Function = factory.call((n,))?;
            Ok(Persistent::save(&cx, f))
        };
        make().catch(&cx).unwrap()
    });
    Rc::new(JsRows {
        dispatch,
        engine,
        count: Cell::new(n),
        ranges: Cell::new(0),
        positions: Cell::new(0),
    })
}

impl JsRows {
    fn invoke<T: for<'js> FromJs<'js>>(&self, op: &str, r: Range<usize>, id: &str) -> T {
        self.engine.reset_deadline();
        // Debug builds of the embedded C interpreter can exceed 100 ms.
        #[cfg(debug_assertions)]
        self.engine
            .deadline
            .set(Instant::now() + Duration::from_secs(2));
        self.engine.context.with(|cx| {
            let f = self.dispatch.clone().restore(&cx).unwrap();
            f.call((op, r.start, r.end, id)).catch(&cx).unwrap()
        })
    }
}
impl Model for JsRows {
    fn count(&self) -> usize {
        self.count.get()
    }
    fn position(&self, key: &str) -> usize {
        self.positions.set(self.positions.get() + 1);
        let pos: i32 = self.invoke("position", 0..0, key);
        pos as usize
    }
    fn visit(&self, r: Range<usize>, f: &mut dyn FnMut(usize, &crate::Row)) {
        self.ranges.set(self.ranges.get() + 1);
        let batch: Vec<Vec<String>> = self.invoke("range", r.clone(), "");
        assert_eq!(batch.len(), r.len());
        for (i, mut cells) in r.zip(batch) {
            assert_eq!(cells.len(), 4);
            let id = cells.remove(0);
            f(i, &crate::Row { id, cells });
        }
    }
    fn change(&self, op: &str) -> usize {
        let count = self.invoke(op, 0..0, "");
        self.count.set(count);
        count
    }
    fn signature(&self) -> u32 {
        self.invoke("signature", 0..0, "")
    }
    fn positions(&self) -> usize {
        self.positions.get()
    }
    fn calls(&self) -> (usize, usize) {
        (self.ranges.get(), self.invoke("renders", 0..0, ""))
    }
}
