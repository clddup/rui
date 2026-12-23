#[path = "../src/cart.rs"]
mod cart;

fn render(scope: &mut rui::native::Scope<'_>, props: app::Props) -> rui::native::View {
    static FIRST: std::sync::Once = std::sync::Once::new();
    let tree = app::render(scope, props);
    FIRST.call_once(|| println!("tree"));
    tree
}

fn main() -> std::io::Result<()> {
    rui::Window::new("Rui · Cart")
        .size(380., 216.)
        .min_size(320., 216.)
        .try_run(render)
}

#[cfg(test)]
#[path = "../src/tests.rs"]
mod tests;
