// Only the visible range crosses the bridge, never a Rust mirror of the JS store.
struct Adapter(ModelRef);
impl std::fmt::Debug for Adapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RangeProbe")
    }
}
impl range_probe::Source for Adapter {
    fn count(&self) -> usize {
        self.0.count()
    }
    fn position(&self, id: &str) -> Option<usize> {
        let i = self.0.position(id);
        (i < self.0.count()).then_some(i)
    }
    fn visit(&self, range: Range<usize>, f: &mut dyn FnMut(usize, &Row)) {
        self.0.visit(range, f);
    }
}
fn dataset(n: usize, kind: &str, extended: bool) -> (Rows, Option<ModelRef>) {
    if !extended {
        assert_ne!(kind, "full");
        return (Rows::new(records(n)), None);
    }
    let owner: ModelRef = if kind == "full" {
        bridge::js_store(n)
    } else {
        store(n)
    };
    (Rows::probe(Adapter(owner.clone())), Some(owner))
}
