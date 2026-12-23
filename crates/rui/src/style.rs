use gpui::{AbsoluteLength, Div, Styled, px, relative, rems, rgb};
use rui_style::{Absolute, Declaration, Length};

fn absolute(value: Absolute) -> AbsoluteLength {
    match value {
        Absolute::Px(n) => px(n).into(),
        Absolute::Rem(n) => rems(n).into(),
    }
}

fn length(value: Length) -> gpui::Length {
    match value {
        Length::Absolute(n) => absolute(n).into(),
        Length::Relative(n) => relative(n).into(),
        Length::Auto => gpui::Length::Auto,
    }
}

// GPUI setters take self by value. Pass a reference through them, not the whole Div.
struct BorrowedStyle<'a>(&'a mut gpui::StyleRefinement);

impl Styled for BorrowedStyle<'_> {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        self.0
    }
}

/// Apply in source order. Each setter touches only the fields it owns.
pub(crate) fn apply(node: &mut Div, declaration: Declaration) {
    use Declaration::*;
    let node = BorrowedStyle(node.style());
    match declaration {
        CursorPointer => node.cursor_pointer(),
        CursorDefault => node.cursor_default(),
        CursorText => node.cursor_text(),
        CursorNotAllowed => node.cursor_not_allowed(),
        Motion(_) => unreachable!("motion is sampled after resolving all rules"),
        Opacity(value) => node.opacity(value),
        Hover(_) | Active(_) | FocusVisible(_) | Disabled(_) => {
            unreachable!("state rules belong to the button plan")
        }
        Block => node.block(),
        Hidden => node.hidden(),
        Grid => node.grid(),
        GridCols(n) => node.grid_cols(n),
        GridRows(n) => node.grid_rows(n),
        ColSpan(n) => node.col_span(n),
        ColSpanFull => node.col_span_full(),
        RowSpan(n) => node.row_span(n),
        RowSpanFull => node.row_span_full(),
        ColStart(n) => node.col_start(n),
        ColEnd(n) => node.col_end(n),
        RowStart(n) => node.row_start(n),
        RowEnd(n) => node.row_end(n),
        ColStartAuto => node.col_start_auto(),
        ColEndAuto => node.col_end_auto(),
        RowStartAuto => node.row_start_auto(),
        RowEndAuto => node.row_end_auto(),
        PositionRelative => node.relative(),
        PositionAbsolute => node.absolute(),
        Inset(n) => node.inset(length(n)),
        Top(n) => node.top(length(n)),
        Right(n) => node.right(length(n)),
        Bottom(n) => node.bottom(length(n)),
        Left(n) => node.left(length(n)),
        OverflowHidden => node.overflow_hidden(),
        OverflowXHidden => node.overflow_x_hidden(),
        OverflowYHidden => node.overflow_y_hidden(),
        Truncate => node.truncate(),
        TextEllipsis => node.text_ellipsis(),
        TextEllipsisStart => node.text_ellipsis_start(),
        TextEllipsisMiddle => node.text_ellipsis_middle(),
        LineClamp(n) => node.line_clamp(usize::from(n)),
        WhitespaceNormal => node.whitespace_normal(),
        WhitespaceNowrap => node.whitespace_nowrap(),
        TextLeft => node.text_left(),
        TextCenter => node.text_center(),
        TextRight => node.text_right(),
        ShadowNone => node.shadow_none(),
        Shadow2Xs => node.shadow_2xs(),
        ShadowXs => node.shadow_xs(),
        ShadowSm => node.shadow_sm(),
        ShadowMd => node.shadow_md(),
        ShadowLg => node.shadow_lg(),
        ShadowXl => node.shadow_xl(),
        Shadow2Xl => node.shadow_2xl(),
        Flex => node.flex(),
        FlexRow => node.flex_row(),
        FlexRowReverse => node.flex_row_reverse(),
        FlexCol => node.flex_col(),
        FlexColReverse => node.flex_col_reverse(),
        FlexWrap => node.flex_wrap(),
        FlexWrapReverse => node.flex_wrap_reverse(),
        FlexNowrap => node.flex_nowrap(),
        FlexAuto => node.flex_auto(),
        FlexInitial => node.flex_initial(),
        FlexNone => node.flex_none(),
        FlexFactor(n) => node.flex_1().flex_grow(n),
        Grow(n) => node.flex_grow(n),
        Shrink(n) => node.flex_shrink(n),
        ItemsStart => node.items_start(),
        ItemsEnd => node.items_end(),
        ItemsCenter => node.items_center(),
        ItemsStretch => node.items_stretch(),
        ItemsBaseline => node.items_baseline(),
        JustifyStart => node.justify_start(),
        JustifyEnd => node.justify_end(),
        JustifyCenter => node.justify_center(),
        JustifyBetween => node.justify_between(),
        JustifyAround => node.justify_around(),
        JustifyEvenly => node.justify_evenly(),
        Padding(n) => node.p(absolute(n)),
        PaddingX(n) => node.px(absolute(n)),
        PaddingY(n) => node.py(absolute(n)),
        PaddingTop(n) => node.pt(absolute(n)),
        PaddingRight(n) => node.pr(absolute(n)),
        PaddingBottom(n) => node.pb(absolute(n)),
        PaddingLeft(n) => node.pl(absolute(n)),
        Margin(n) => node.m(length(n)),
        MarginX(n) => node.mx(length(n)),
        MarginY(n) => node.my(length(n)),
        MarginTop(n) => node.mt(length(n)),
        MarginRight(n) => node.mr(length(n)),
        MarginBottom(n) => node.mb(length(n)),
        MarginLeft(n) => node.ml(length(n)),
        Gap(n) => node.gap(absolute(n)),
        GapX(n) => node.gap_x(absolute(n)),
        GapY(n) => node.gap_y(absolute(n)),
        Size(n) => node.size(length(n)),
        Width(n) => node.w(length(n)),
        Height(n) => node.h(length(n)),
        MinSize(n) => node.min_size(length(n)),
        MinWidth(n) => node.min_w(length(n)),
        MinHeight(n) => node.min_h(length(n)),
        MaxSize(n) => node.max_size(length(n)),
        MaxWidth(n) => node.max_w(length(n)),
        MaxHeight(n) => node.max_h(length(n)),
        Radius(n) => node.rounded(absolute(n)),
        RadiusTop(n) => node.rounded_t(absolute(n)),
        RadiusRight(n) => node.rounded_r(absolute(n)),
        RadiusBottom(n) => node.rounded_b(absolute(n)),
        RadiusLeft(n) => node.rounded_l(absolute(n)),
        RadiusTopLeft(n) => node.rounded_tl(absolute(n)),
        RadiusTopRight(n) => node.rounded_tr(absolute(n)),
        RadiusBottomLeft(n) => node.rounded_bl(absolute(n)),
        RadiusBottomRight(n) => node.rounded_br(absolute(n)),
        FontSize(n) => node.text_size(absolute(n)),
        FontWeight(n) => node.font_weight(gpui::FontWeight(f32::from(n))),
        BorderWidth(n) => node.border(absolute(n)),
        BorderColor(color) => node.border_color(rgb(color)),
        Background(color) => node.bg(rgb(color)),
        TextColor(color) => node.text_color(rgb(color)),
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{FontWeight, div};
    use rui_style::{InlineProperty, parse};

    fn styled(classes: &str) -> Div {
        let mut node = div();
        for token in classes.split_whitespace() {
            apply(&mut node, parse(token).unwrap());
        }
        node
    }

    #[test]
    fn studio_classes_match_the_original_gpui_setters() {
        let mut root = styled("size-full flex flex-col p-6 gap-4 bg-[#fafafd] text-[#202037]");
        let mut expected = div()
            .size_full()
            .flex()
            .flex_col()
            .p_6()
            .gap_4()
            .bg(rgb(0xfafafd))
            .text_color(rgb(0x202037));
        assert_eq!(root.style(), expected.style());

        let mut controls = styled(
            "flex flex-1 items-center justify-center gap-3 rounded-lg size-10 px-4 font-bold text-xl",
        );
        let mut expected = div()
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap_3()
            .rounded_lg()
            .size_10()
            .px_4()
            .font_weight(FontWeight::BOLD)
            .text_xl();
        assert_eq!(controls.style(), expected.style());

        let mut label = styled("justify-between h-full h-10 w-16 font-medium text-sm");
        let mut expected = div()
            .justify_between()
            .h_10()
            .w_16()
            .font_weight(FontWeight::MEDIUM)
            .text_sm();
        assert_eq!(label.style(), expected.style());
    }

    #[test]
    fn layout_and_text_utilities_preserve_gpui_setter_order() {
        let check = |classes: &str, mut expected: Div| {
            let mut dynamic = crate::Styles::default().dynamic(classes, &[]).apply(div());
            assert_eq!(styled(classes).style(), expected.style(), "{classes}");
            assert_eq!(dynamic.style(), expected.style(), "{classes}");
        };
        check(
            "grid grid-cols-3 grid-rows-2",
            div().grid().grid_cols(3).grid_rows(2),
        );
        check(
            "col-span-2 col-start-3 row-span-full row-end-4",
            div().col_span(2).col_start(3).row_span_full().row_end(4),
        );
        check(
            "col-start-3 col-span-full row-end-4 row-span-2",
            div().col_span_full().row_span(2),
        );
        check(
            "col-end-4 col-start-1 row-start-1 row-end-4 col-start-auto col-end-auto row-start-auto row-end-auto",
            div()
                .col_start_auto()
                .col_end_auto()
                .row_start_auto()
                .row_end_auto(),
        );
        check(
            "relative absolute inset-2 top-[-2px] -right-1/2 bottom-auto",
            div()
                .absolute()
                .inset(rems(0.5))
                .top(px(-2.))
                .right(relative(-0.5))
                .bottom(gpui::Length::Auto),
        );
        check("left-1/2 inset-0 relative", div().inset_0().relative());
        check("overflow-x-hidden", div().overflow_x_hidden());
        check("overflow-y-hidden", div().overflow_y_hidden());
        check(
            "truncate text-ellipsis-middle text-right",
            div().truncate().text_ellipsis_middle().text_right(),
        );
        check(
            "whitespace-nowrap text-ellipsis-start truncate whitespace-normal text-center",
            div()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_normal()
                .text_center(),
        );
        check(
            "line-clamp-3 text-ellipsis text-left",
            div().line_clamp(3).text_ellipsis().text_left(),
        );
        check("shadow-lg shadow-none", div().shadow_none());
        check("shadow-none shadow-sm", div().shadow_sm());
        let mut node = crate::Styles::default()
            .dynamic(
                "grid-cols-2 grid-cols-0 grid-cols-1025 col-start-0 shadow-md",
                &[],
            )
            .apply(div());
        assert_eq!(node.style(), div().grid_cols(2).shadow_md().style());
    }

    #[test]
    fn later_declarations_override_only_their_sides() {
        let mut node = styled(
            "p-3.5 px-2 pl-[3px] m-4 my-auto gap-7 gap-y-px size-full w-1/2 rounded-lg rounded-tr-3",
        );
        let mut expected = div()
            .pt(rems(0.875))
            .pb(rems(0.875))
            .pr(rems(0.5))
            .pl(px(3.))
            .mx(rems(1.))
            .my(gpui::Length::Auto)
            .gap_x(rems(1.75))
            .gap_y(px(1.))
            .h_full()
            .w(relative(0.5))
            .rounded_lg()
            .rounded_tr(px(3.));
        assert_eq!(node.style(), expected.style());

        let mut reverse = styled("pl-3 px-2 p-4 w-1/2 size-12 gap-x-px gap-7");
        let mut expected = div().p_4().size_12().gap_7();
        assert_eq!(reverse.style(), expected.style());
    }

    #[test]
    fn inline_after_class_matches_explicit_pixels() {
        let mut node = styled("size-full text-sm rounded-lg p-4");
        for (name, value) in [
            ("width", 123.),
            ("font_size", 18.5),
            ("border_radius", 6.),
            ("padding_left", 10.),
        ] {
            apply(
                &mut node,
                InlineProperty::parse(name)
                    .unwrap()
                    .declaration(value)
                    .unwrap(),
            );
        }
        let mut expected = styled("h-full w-[123px] text-[18.5px] rounded-[6px] p-4 pl-[10px]");
        assert_eq!(node.style(), expected.style());
    }
}
