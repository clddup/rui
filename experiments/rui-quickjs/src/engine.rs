struct Engine {
    factory: Handle,
    context: Context,
}
thread_local! { static SHARED:RefCell<Weak<Engine>>=const {RefCell::new(Weak::new())}; }
impl Engine {
    fn open() -> rquickjs::Result<Rc<Self>> {
        SHARED.with(|cache| {
            if let Some(shared) = cache.borrow().upgrade() {
                return Ok(shared);
            }
            let rt = Runtime::new()?;
            rt.set_memory_limit(8 * 1024 * 1024);
            let context = Context::full(&rt)?;
            let factory = context.with(|cx| {
                let function: Function = cx.eval(FACTORY)?;
                Ok::<_, rquickjs::Error>(Persistent::save(&cx, function))
            })?;
            let engine = Rc::new(Self { factory, context });
            cache.replace(Rc::downgrade(&engine));
            Ok(engine)
        })
    }
}
