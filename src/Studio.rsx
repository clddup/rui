use crate::brand::Brand;
use crate::theme::PALETTES;

#[derive(Debug, PartialEq)]
pub struct Studio {
    size: u8,
    index: usize,
}

impl Default for Studio {
    fn default() -> Self {
        Self { size: 48, index: 0 }
    }
}

impl Studio {
    fn smaller(&mut self) {
        self.size = (self.size - 4).max(16);
    }

    fn larger(&mut self) {
        self.size = (self.size + 4).min(72);
    }

    fn palette(&self) -> (u32, u32) {
        PALETTES[self.index]
    }

    fn next_palette(&mut self) {
        self.index = (self.index + 1) % PALETTES.len();
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

pub fn studio(state: &Studio) -> View {
    let (bg, ink) = state.palette();
    let colors = format!("bg-[#{bg:06x}] text-[#{ink:06x}]");

    <div class="size-full flex flex-col p-6 gap-4 bg-[#fafafd] text-[#202037]">
        <div class="flex items-center justify-between">
            <Brand />
            <button class="text-sm text-[#625d78]" onClick={Studio::reset}>重置</button>
        </div>

        <div class={["flex flex-1 items-center justify-center", colors]} style={{ border_radius: 18 }}>
            <text class="font-bold" style={{ font_size: state.size }}>Hello, Rust!</text>
        </div>

        <div class="flex items-center justify-between">
            <div class="flex items-center gap-3">
                <button class="bg-[#eaeaf3] rounded-lg size-10" onClick={Studio::smaller}>"−"</button>
                <div class="flex w-16 justify-center font-medium">{format!("{} px", state.size)}</div>
                <button class="bg-[#eaeaf3] rounded-lg size-10" onClick={Studio::larger}>+</button>
            </div>
            <button class="bg-[#28263f] text-[#ffffff] rounded-lg h-10 px-4" onClick={Studio::next_palette}>
                切换配色
            </button>
        </div>
    </div>
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_is_bounded_and_reset_restores_both_properties() {
        let mut s = Studio::default();
        for _ in 0..30 { s.larger(); }
        assert_eq!(s.size, 72);
        for _ in 0..30 { s.smaller(); }
        assert_eq!(s.size, 16);
        s.next_palette();
        assert_ne!(s.palette(), PALETTES[0]);
        s.reset();
        assert_eq!(s, Studio::default());
    }

    #[test]
    fn palettes_wrap() {
        let mut s = Studio::default();
        for palette in PALETTES {
            assert_eq!(s.palette(), palette);
            s.next_palette();
        }
        assert_eq!(s.palette(), PALETTES[0]);
    }
}
