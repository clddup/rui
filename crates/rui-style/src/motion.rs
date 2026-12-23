use super::digits;

style_enum! { Target { None, Colors, Opacity, Transform, All } }
style_enum! { Animation { None, FadeIn, SlideUp, Pulse, Bounce } }
style_enum! { Step { Start, End, Both, None } }
style_enum! { Curve {
    Linear, Ease, EaseIn, EaseOut, EaseInOut,
    Bezier(x1: f32, y1: f32, x2: f32, y2: f32), Steps(count: u32, position: Step),
} }
style_enum! { Motion {
    Transition(target: Target), Duration(ms: u32), Delay(ms: u32), Easing(curve: Curve),
    SpringSmooth, Animate(animation: Animation), TranslateX(px: f32), TranslateY(px: f32),
} }

pub(super) fn recognized(token: &str) -> bool {
    matches!(
        token.split('-').next(),
        Some("transition" | "duration" | "delay" | "ease" | "spring" | "animate" | "translate")
    )
}

pub(super) fn parse(token: &str) -> Result<Motion, String> {
    use Motion::*;
    let invalid = || format!("invalid motion class: {token}");
    let (name, value) = token.split_once('-').unwrap_or((token, ""));
    let millis =
        || integer(value).ok_or_else(|| format!("expected unsigned milliseconds: {token}"));
    Ok(match token {
        "transition-none" => Transition(Target::None),
        "transition" | "transition-all" => Transition(Target::All),
        "transition-colors" => Transition(Target::Colors),
        "transition-transform" => Transition(Target::Transform),
        "transition-opacity" => Transition(Target::Opacity),
        "spring-smooth" => SpringSmooth,
        "animate-none" => Animate(Animation::None),
        "animate-fade-in" => Animate(Animation::FadeIn),
        "animate-slide-up" => Animate(Animation::SlideUp),
        "animate-pulse" => Animate(Animation::Pulse),
        "animate-bounce" => Animate(Animation::Bounce),
        "ease" => Easing(Curve::Ease),
        "ease-linear" => Easing(Curve::Linear),
        "ease-in" => Easing(Curve::EaseIn),
        "ease-out" => Easing(Curve::EaseOut),
        "ease-in-out" => Easing(Curve::EaseInOut),
        _ => match name {
            "duration" => Duration(millis()?),
            "delay" => Delay(millis()?),
            "ease" => Easing(function(value).ok_or_else(|| format!("invalid easing: {token}; cubic-bezier needs four numbers (x in 0..=1), steps needs a positive count and a valid position"))?),
            "translate" => {
                let (axis, length) = value.split_once('-').ok_or_else(invalid)?;
                let px = length.strip_prefix('[').and_then(|s| s.strip_suffix("px]")).and_then(number).ok_or_else(invalid)?;
                match axis {
                    "x" => TranslateX(px),
                    "y" => TranslateY(px),
                    _ => return Err(invalid()),
                }
            }
            _ => return Err(invalid()),
        },
    })
}

fn integer(s: &str) -> Option<u32> {
    digits(s).then(|| s.parse().ok()).flatten()
}

fn number(s: &str) -> Option<f32> {
    let unsigned = s.strip_prefix('-').unwrap_or(s);
    let valid = match unsigned.split_once('.') {
        Some((a, b)) => (a.is_empty() || digits(a)) && digits(b),
        None => digits(unsigned),
    };
    valid
        .then(|| s.parse::<f32>().ok())
        .flatten()
        .filter(|v| v.is_finite())
}

fn function(value: &str) -> Option<Curve> {
    let (name, args) = value
        .strip_prefix('[')?
        .strip_suffix(")]")?
        .split_once('(')?;
    let mut args = args.split(',');
    let curve = match name {
        "cubic-bezier" => {
            let [x1, y1, x2, y2] = [
                number(args.next()?)?,
                number(args.next()?)?,
                number(args.next()?)?,
                number(args.next()?)?,
            ];
            if !(0.0..=1.0).contains(&x1) || !(0.0..=1.0).contains(&x2) {
                return None;
            }
            Curve::Bezier(x1, y1, x2, y2)
        }
        "steps" => {
            let count = integer(args.next()?).filter(|n| *n > 0)?;
            let step = match args.next().unwrap_or("end") {
                "start" | "jump-start" => Step::Start,
                "end" | "jump-end" => Step::End,
                "jump-both" => Step::Both,
                "jump-none" if count > 1 => Step::None,
                _ => return None,
            };
            Curve::Steps(count, step)
        }
        _ => return None,
    };
    args.next().is_none().then_some(curve)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Declaration, InlineProperty, parse};

    #[test]
    fn accepts_signed_offsets_and_overshoot_but_not_invalid_curves() {
        assert_eq!(
            parse("translate-x-[-12.5px]"),
            InlineProperty::TranslateX.declaration(-12.5)
        );
        assert_eq!(
            parse("opacity-25"),
            InlineProperty::Opacity.declaration(0.25)
        );
        assert_eq!(
            parse("ease-[cubic-bezier(.2,-1,1,1.5)]"),
            Ok(Declaration::Motion(Motion::Easing(Curve::Bezier(
                0.2, -1., 1., 1.5
            ))))
        );
        for token in [
            "ease-[steps(1)]",
            "ease-[steps(2,jump-none)]",
            "duration-0",
            "delay-50",
        ] {
            parse(token).unwrap();
        }
        for token in [
            "ease-[steps(0)]",
            "ease-[steps(1,jump-none)]",
            "ease-[steps(2,foo)]",
            "ease-[steps(3,end,)]",
            "ease-[cubic-bezier(1.1,0,0,1)]",
            "ease-[cubic-bezier(0,NaN,0,1)]",
            "ease-[cubic-bezier(0,0,1,1,1)]",
            "duration--1",
            "duration-4294967296",
            "delay-1s",
            "hover:transition",
            "translate-y-[1em]",
            "animate-spin",
        ] {
            assert!(parse(token).is_err(), "{token}");
        }
        for n in [-0.01, 1.1, f32::NAN] {
            assert!(InlineProperty::Opacity.declaration(n).is_err());
        }
        assert!(
            InlineProperty::TranslateY
                .declaration(f32::INFINITY)
                .is_err()
        );
    }
}
