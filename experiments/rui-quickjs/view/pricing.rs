use crate::cart::State;

// Normal Rust, compiled unchanged for the control and instrumented at
// build time for the second path. No reactive types or manual tracking.
impl State {
    pub fn total(&self) -> u32 {
        if self.flat {
            self.fixed
        } else {
            self.quantity * self.price
        }
    }
}
