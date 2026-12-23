// The application function is plain Rust, independent of GPUI and JS.
pub fn total(cents: u32, quantity: u32) -> String {
    let amount = u64::from(cents) * u64::from(quantity);
    format!("¥{}.{:02}", amount / 100, amount % 100)
}
