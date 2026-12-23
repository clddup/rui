pub struct ColorSet {
    pub title: &'static str,
    pub english: &'static str,
    pub colors: [u32; 5],
    pub names: [&'static str; 5],
}

pub const SETS: [ColorSet; 6] = [
    ColorSet {
        title: "海盐落日",
        english: "Saltwater Dusk",
        colors: [0x183952, 0x227C80, 0x93CDBE, 0xFFD58F, 0xF4775E],
        names: ["深湾", "潮汐", "海沫", "杏沙", "珊瑚"],
    },
    ColorSet {
        title: "山野来信",
        english: "Into the Woods",
        colors: [0x203C35, 0x527359, 0xA3B58A, 0xE4E4BA, 0xE0AD6F],
        names: ["松针", "蕨叶", "青苔", "新芽", "麦穗"],
    },
    ColorSet {
        title: "莓果苏打",
        english: "Berry Soda",
        colors: [0x622745, 0xC54569, 0xF690A3, 0xFFCEC1, 0xFFE9C6],
        names: ["桑葚", "覆盆子", "玫瑰", "蜜桃", "香草"],
    },
    ColorSet {
        title: "蓝调时刻",
        english: "Blue Hour",
        colors: [0x17224B, 0x3447AB, 0x6079E8, 0x9FBDFB, 0xCFE9FA],
        names: ["夜幕", "靛青", "鸢尾", "晴空", "冰川"],
    },
    ColorSet {
        title: "陶土集市",
        english: "Clay Market",
        colors: [0x533631, 0x9A4E36, 0xCE7743, 0xE9B87A, 0xF3DEC2],
        names: ["可可", "赤陶", "肉桂", "琥珀", "米杏"],
    },
    ColorSet {
        title: "紫雾花园",
        english: "Lilac Garden",
        colors: [0x372F50, 0x756293, 0xB7A0D9, 0xE5CDEF, 0xFCE2E0],
        names: ["暮色", "桔梗", "藤花", "丁香", "樱粉"],
    },
];

pub fn ink(color: u32) -> u32 {
    let linear = |x: u32| {
        let v = (x & 255) as f32 / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let l = 0.2126 * linear(color >> 16) + 0.7152 * linear(color >> 8) + 0.0722 * linear(color);
    if l < 0.18 { 0xffffff } else { 0x10131A }
}

pub fn value(c: u32, rgb: bool) -> String {
    if rgb {
        format!("rgb({}, {}, {})", c >> 16, (c >> 8) & 255, c & 255)
    } else {
        format!("#{c:06X}")
    }
}

impl ColorSet {
    pub fn css(&self, rgb: bool) -> String {
        use std::fmt::Write;
        let mut text = String::from(":root {\n");
        for (i, &c) in self.colors.iter().enumerate() {
            writeln!(text, "  --color-{}: {};", i + 1, value(c, rgb)).unwrap();
        }
        text + "}"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_exports_and_contrast() {
        assert_eq!(value(0x183952, false), "#183952");
        assert_eq!(value(0x001aff, false), "#001AFF");
        assert_eq!(value(0x183952, true), "rgb(24, 57, 82)");
        assert_eq!(
            SETS[0].css(false),
            ":root {\n  --color-1: #183952;\n  --color-2: #227C80;\n  --color-3: #93CDBE;\n  --color-4: #FFD58F;\n  --color-5: #F4775E;\n}"
        );
        assert_eq!(ink(0x183952), 0xffffff);
        assert_eq!(ink(0xFFD58F), 0x10131A);
        for set in &SETS {
            assert!(set.colors.iter().all(|&color| color <= 0xFFFFFF));
            assert!(set.names.iter().all(|name| !name.is_empty()));
        }
    }
}
