use super::{Absolute::*, Declaration::*, InlineProperty, Length, parse};

#[test]
fn scales_unlisted_numbers_by_property_family() {
    for (token, expected) in [
        ("p-3.5", Padding(Rem(0.875))),
        ("pr-0.125", PaddingRight(Rem(0.03125))),
        ("gap-7", Gap(Rem(1.75))),
        ("gap-x-px", GapX(Px(1.))),
        ("mx-auto", MarginX(Length::Auto)),
        ("w-1/2", Width(Length::Relative(0.5))),
        ("min-h-[12.5%]", MinHeight(Length::Relative(0.125))),
        ("size-37", Size(Length::Absolute(Rem(9.25)))),
        ("max-w-[4.5rem]", MaxWidth(Length::Absolute(Rem(4.5)))),
        ("w-[123px]", Width(Length::Absolute(Px(123.)))),
        ("rounded-3.5", Radius(Px(3.5))),
        ("rounded-bl-md", RadiusBottomLeft(Rem(0.375))),
        ("text-17.5", FontSize(Px(17.5))),
        ("text-[1.125rem]", FontSize(Rem(1.125))),
        ("font-650", FontWeight(650)),
        ("flex-2.5", FlexFactor(2.5)),
    ] {
        assert_eq!(parse(token), Ok(expected), "{token}");
    }
}

#[test]
fn equivalent_rules_produce_the_same_declaration() {
    for (a, b) in [
        ("w-1/2", "w-[50%]"),
        ("size-full", "size-3/3"),
        ("gap-7", "gap-[1.75rem]"),
        ("p-3.5", "p-[0.875rem]"),
        ("rounded-lg", "rounded-[0.5rem]"),
        ("text-sm", "text-[0.875rem]"),
        ("font-medium", "font-500"),
    ] {
        assert_eq!(parse(a).unwrap(), parse(b).unwrap());
    }
    for (name, prefix) in [
        ("width", "w"),
        ("height", "h"),
        ("font_size", "text"),
        ("border_radius", "rounded"),
        ("padding_left", "pl"),
        ("margin_y", "my"),
        ("gap_x", "gap-x"),
    ] {
        assert_eq!(
            InlineProperty::parse(name)
                .unwrap()
                .declaration(17.5)
                .unwrap(),
            parse(&format!("{prefix}-[17.5px]")).unwrap()
        );
    }
}

#[test]
fn signed_offsets_do_not_relax_other_length_rules() {
    for (class, rule) in [
        ("inset-auto", Inset(Length::Auto)),
        ("-top-2", Top(Length::Absolute(Rem(-0.5)))),
        ("right-[-8px]", Right(Length::Absolute(Px(-8.)))),
        ("-bottom-1/2", Bottom(Length::Relative(-0.5))),
        ("left-[-25%]", Left(Length::Relative(-0.25))),
        ("-inset-[1.5rem]", Inset(Length::Absolute(Rem(-1.5)))),
    ] {
        assert_eq!(parse(class), Ok(rule), "{class}");
    }
    for name in ["inset", "top", "right", "bottom", "left"] {
        let property = InlineProperty::parse(name).unwrap();
        assert_eq!(
            property.declaration(-3.5),
            parse(&format!("{name}-[-3.5px]"))
        );
        assert!(property.declaration(f32::NEG_INFINITY).is_err());
        assert!(property.declaration(f32::NAN).is_err());
    }
    for bad in [
        "-left-auto",
        "top--1",
        "-top-[-1px]",
        "--right-2",
        "bottom-[-4]",
        "left-[-1/2]",
        "-top-1/0",
        "-w-4",
        "p-[-1px]",
        "-m-1",
        "top-[-NaN%]",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn grid_and_text_counts_are_bounded_positive_integers() {
    assert_eq!(parse("grid-rows-1024"), Ok(GridRows(1024)));
    assert_eq!(parse("col-end-1025"), Ok(ColEnd(1025)));
    assert_eq!(parse("line-clamp-65535"), Ok(LineClamp(u16::MAX)));
    for prefix in [
        "grid-cols",
        "grid-rows",
        "row-span",
        "col-span",
        "col-start",
        "col-end",
        "row-start",
        "row-end",
        "line-clamp",
    ] {
        for suffix in ["0", "-1", "+1", "2.5", "1e2", "65536", "", "３"] {
            let class = format!("{prefix}-{suffix}");
            assert!(parse(&class).is_err(), "{class}");
        }
    }
    for bad in [
        "grid-cols-1025",
        "row-span-1025",
        "row-start-1026",
        "col-span-auto",
        "shadow",
        "shadow-3xl",
        "overflow-scroll",
        "text-ellipsis-end",
        "hover:shadow-md",
        "active:truncate",
        "disabled:absolute",
        "focus-visible:grid",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn rejects_bad_numbers_units_and_tokens() {
    for token in [
        "",
        "fex",
        "p-",
        "p--1",
        "p-+2",
        "p-1e3",
        "p-1.2.3",
        "p-NaN",
        "gap-inf",
        "gap-x-full",
        "gap-1/2",
        "p-[10%]",
        "p-auto",
        "w-1/0",
        "w-0/0",
        "w-1/2/3",
        "w-1.5/2",
        "w-1/",
        "w-[px]",
        "w-[123]",
        "w-[123em]",
        "w-[123px]junk",
        "w-[NaNpx]",
        "w-[-10px]",
        "w-[inf%]",
        "rounded-auto",
        "rounded-[50%]",
        "text-full",
        "text-1/2",
        "text-[1.2.3rem]",
        "font-1001",
        "font-0",
        "p-6 gap-4",
        "flex ",
    ] {
        assert!(parse(token).is_err(), "{token}");
    }
    assert!(parse(&format!("w-[{}px]", "9".repeat(100))).is_err());
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.] {
        assert!(InlineProperty::Width.declaration(value).is_err());
    }
    assert!(InlineProperty::parse("unknown").is_err());
}

#[test]
fn borders_and_typed_colors_use_separate_units() {
    use super::InlineColor;
    assert_eq!(parse("border"), Ok(BorderWidth(Px(1.))));
    assert_eq!(parse("border-0"), Ok(BorderWidth(Px(0.))));
    assert_eq!(parse("border-2"), Ok(BorderWidth(Px(2.))));
    assert_eq!(
        parse("border-[1.5px]"),
        InlineProperty::BorderWidth.declaration(1.5)
    );
    assert_eq!(parse("border-[0.1rem]"), Ok(BorderWidth(Rem(0.1))));
    for bad in [
        "border-[#fff]",
        "border-[-1px]",
        "border-1/2",
        "border-[5%]",
    ] {
        assert!(parse(bad).is_err());
    }
    for (key, class) in [
        ("border_color", "border"),
        ("text_color", "text"),
        ("background_color", "bg"),
    ] {
        let prop = InlineColor::parse(key).unwrap();
        assert_eq!(
            prop.declaration(0x0123af),
            parse(&format!("{class}-[#0123af]"))
        );
        assert!(prop.declaration(0x1000000).is_err());
    }
}

#[test]
fn matches_only_complete_rgb_tokens() {
    assert_eq!(parse("bg-[#0012Af]"), Ok(Background(0x0012af)));
    assert_eq!(parse("text-[#FFee09]"), Ok(TextColor(0xffee09)));
    for bad in [
        "bg-[#fff]",
        "bg-[#+12345]",
        "text-[#ffffff00]",
        "bg-[#redred]",
        "x-[#abcdef]",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

#[cfg(feature = "codegen")]
#[test]
fn emits_typed_absolute_paths_without_runtime_parsing() {
    use quote::{ToTokens, quote};
    let expected = quote!(::rui::__private::style::Declaration::Width(
        ::rui::__private::style::Length::Absolute(::rui::__private::style::Absolute::Px(123f32))
    ));
    assert_eq!(
        parse("w-[123px]").unwrap().to_token_stream().to_string(),
        expected.to_string()
    );
    assert_eq!(
        parse("flex").unwrap().to_token_stream().to_string(),
        quote!(::rui::__private::style::Declaration::Flex).to_string()
    );
}

#[test]
fn button_variants_restrict_paint_and_range() {
    use super::Paint;
    assert_eq!(
        parse("hover:bg-[#112233]"),
        Ok(Hover(Paint::Background(0x112233)))
    );
    assert_eq!(
        parse("disabled:opacity-37.5"),
        Ok(Disabled(Paint::Opacity(0.375)))
    );
    for invalid in [
        "opacity--1",
        "opacity-101",
        "opacity-NaN",
        "active:cursor-default",
        "hover:p-2",
        "disabled:border-2",
        "hover:hover:opacity-50",
        "focused:text-[#123456]",
        "focus-visible:text-lg",
        "hover:opacity-100.1",
    ] {
        assert!(parse(invalid).is_err(), "{invalid}");
    }
}
