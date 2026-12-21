#[derive(Debug, PartialEq)]
pub enum Color {
    Background(u32),
    Text(u32),
}

/// Shared by the static compiler and the runtime class expression path.
pub fn parse_color(token: &str) -> Option<Color> {
    let (kind, hex) = token.split_once("-[#")?;
    let hex = hex.strip_suffix(']')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    match kind {
        "bg" => Some(Color::Background(value)),
        "text" => Some(Color::Text(value)),
        _ => None,
    }
}
