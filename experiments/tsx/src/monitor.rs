// Public Signal fields and read-only methods in this opted-in module form
// the shared Rust store. The wire schema and JS accessors are generated.
use super::Signal;

pub struct System {
    pub cpu: Signal<u32>,
    pub memory_mib: Signal<u32>,
    pub total_mib: Signal<u32>,
    pub sequence: Signal<u32>,
    pub elapsed: Signal<u32>,
}

impl System {
    pub fn load_level(&self) -> String {
        if self.cpu.get() >= 80 {
            "CPU 繁忙".into()
        } else if self.memory_pressure() {
            "内存使用率较高".into()
        } else {
            "正常".into()
        }
    }

    fn memory_pressure(&self) -> bool {
        let total = self.total_mib.get();
        total > 0 && u64::from(self.memory_mib.get()) * 10 >= u64::from(total) * 9
    }
}
