use crate::cart::State;

// Intentionally outside the .rui compiler's input. This takes the real
// struct by reference, not a JS object or a generated snapshot.
pub fn quote(order: &State) -> String {
    #[cfg(test)]
    LAST.with(|p| p.set(std::ptr::from_ref(order)));
    let discount = if order.quantity >= 3 { 5 } else { 0 };
    format!(
        "¥{}",
        (order.quantity * order.price).saturating_sub(discount)
    )
}

#[cfg(test)]
thread_local! {
    pub static LAST: std::cell::Cell<*const State> = const { std::cell::Cell::new(std::ptr::null()) };
}
