//! Animation policies and samplers for native components. Use `Scope::motion_id`
//! with a separate site per channel and driver; never key by the target value.
use crate::native::Scope;
use gpui::{App, Div, Hsla, Rgba, SharedString, Styled, Window, point, px};
pub use gpui_base::motion::{
    Easing, EasingError, Interpolate, IterationCount, Keyframe, KeyframeError, Keyframes,
    MotionPhase, MotionStatus, MotionValue, PlaybackDirection, Presence, PresencePhase,
    PresenceSample, ReducedMotion, SignedDuration, Spring, StepPosition, Timing, Transition,
    animate_keyframes, spring, transition, transition_with_status,
};
use rui_style::{Animation, Curve, Motion, Step, Target};
use std::time::Duration;

mod presentation;
pub use presentation::Presentation;

pub fn default_presence() -> Transition {
    Transition::new(Duration::from_millis(180)).easing(Easing::EaseOut)
}

#[derive(Default)]
pub(crate) struct Plan {
    target: Option<Target>,
    animation: Option<Animation>,
    duration: Option<u32>,
    delay: u32,
    curve: Option<Curve>,
    spring: bool,
    x: f32,
    y: f32,
}

fn easing(curve: Curve) -> Easing {
    match curve {
        Curve::Linear => Easing::Linear,
        Curve::Ease => Easing::Ease,
        Curve::EaseIn => Easing::EaseIn,
        Curve::EaseOut => Easing::EaseOut,
        Curve::EaseInOut => Easing::EaseInOut,
        Curve::Bezier(x1, y1, x2, y2) => Easing::cubic_bezier(x1, y1, x2, y2).unwrap_or_default(),
        Curve::Steps(count, pos) => Easing::steps(
            count,
            match pos {
                Step::Start => StepPosition::JumpStart,
                Step::End => StepPosition::JumpEnd,
                Step::None => StepPosition::JumpNone,
                Step::Both => StepPosition::JumpBoth,
            },
        )
        .unwrap_or_default(),
    }
}

// GPUI's default HSL interpolation can travel the long way around the hue wheel.
#[derive(Clone, PartialEq)]
struct Color(Hsla);
impl Interpolate for Color {
    fn interpolate(&self, to: &Self, t: f32) -> Self {
        if self == to || t == 0. {
            return self.clone();
        }
        if t == 1. {
            return to.clone();
        }
        let (a, b) = (Rgba::from(self.0), Rgba::from(to.0));
        let alpha = a.a.interpolate(&b.a, t).clamp(0., 1.);
        let channel = |x: f32, y: f32| {
            if alpha == 0. {
                0.
            } else {
                ((x * a.a).interpolate(&(y * b.a), t) / alpha).clamp(0., 1.)
            }
        };
        Self(
            Rgba {
                r: channel(a.r, b.r),
                g: channel(a.g, b.g),
                b: channel(a.b, b.b),
                a: alpha,
            }
            .into(),
        )
    }
}

impl Plan {
    pub fn set(&mut self, rule: Motion) {
        match rule {
            Motion::Transition(t) => self.target = Some(t),
            Motion::Animate(a) => self.animation = Some(a),
            Motion::Duration(n) => self.duration = Some(n),
            Motion::Delay(n) => self.delay = n,
            Motion::Easing(e) => self.curve = Some(e),
            Motion::SpringSmooth => self.spring = true,
            Motion::TranslateX(x) => self.x = x,
            Motion::TranslateY(y) => self.y = y,
        }
    }

    pub fn colors(&self) -> bool {
        matches!(self.target, Some(Target::All | Target::Colors))
    }
    pub fn opacity(&self) -> bool {
        matches!(self.target, Some(Target::All | Target::Opacity))
    }
    fn duration(&self, default: u32) -> Duration {
        Duration::from_millis(self.duration.unwrap_or(default).into())
    }

    fn curve(&self, default: Curve) -> Easing {
        let curve = self.curve.unwrap_or(default);
        let easing = easing(curve);
        // GPUI samples at progress zero throughout a positive delay. A start
        // jump must wait until playback actually advances, not fire on retarget.
        if self.delay > 0 && matches!(curve, Curve::Steps(_, Step::Start | Step::Both)) {
            Easing::Custom(std::rc::Rc::new(move |p| {
                if p == 0. { 0. } else { easing.sample(p) }
            }))
        } else {
            easing
        }
    }

    pub fn sample(self, scope: &mut Scope<'_>, site: usize, mut node: Div) -> (Div, Presentation) {
        let mut offset = point(px(self.x), px(self.y));
        let animation = self.animation.unwrap_or(Animation::None);
        if matches!(self.target, None | Some(Target::None)) && animation == Animation::None {
            return (node, Presentation(offset));
        }
        let id = scope.motion_id(site);
        scope.with_context(|window, cx| {
            let delay = Duration::from_millis(self.delay.into());
            let policy = std::cell::LazyCell::new(|| {
                Transition::new(self.duration(150))
                    .delay(delay)
                    .easing(self.curve(Curve::EaseOut))
            });
            if self.colors() {
                let mut color = |channel: &'static str, target| {
                    transition(
                        (id.clone(), channel),
                        Color(target),
                        policy.clone(),
                        window,
                        cx,
                    )
                    .0
                };
                let style = node.style();
                if let Some(bg) = style
                    .background
                    .as_ref()
                    .and_then(|f| f.color())
                    .and_then(|c| c.as_solid())
                {
                    style.background = Some(color("background", bg).into());
                }
                style.border_color = style.border_color.map(|c| color("border", c));
                style.text.color = style.text.color.map(|c| color("text", c));
            }
            let mut scalar = |timed: &'static str, physical: &'static str, target: f32| {
                if self.spring {
                    spring(
                        (id.clone(), physical),
                        target,
                        Spring::new(self.duration(280)).with_damping(0.85),
                        window,
                        cx,
                    )
                } else {
                    transition((id.clone(), timed), target, policy.clone(), window, cx)
                }
            };
            let mut opacity = node.style().opacity.unwrap_or(1.);
            if self.opacity() {
                opacity = scalar("opacity", "spring-opacity", opacity);
            }
            if matches!(self.target, Some(Target::All | Target::Transform)) {
                offset.x = px(scalar("x", "spring-x", self.x));
                offset.y = px(scalar("y", "spring-y", self.y));
            }
            if animation != Animation::None {
                let progress = self.play(animation, id, delay, window, cx);
                match animation {
                    Animation::FadeIn => opacity *= progress,
                    Animation::SlideUp => {
                        opacity *= progress;
                        offset.y += px(12. * (1. - progress));
                    }
                    Animation::Pulse => opacity *= 1. - 0.55 * progress,
                    Animation::Bounce => offset.y -= px(8. * progress),
                    Animation::None => unreachable!(),
                }
            }
            if self.opacity()
                || matches!(
                    animation,
                    Animation::FadeIn | Animation::SlideUp | Animation::Pulse
                )
            {
                node.style().opacity = Some(opacity.clamp(0., 1.));
            }
            (node, Presentation(offset))
        })
    }

    fn play(
        &self,
        animation: Animation,
        id: SharedString,
        delay: Duration,
        window: &mut Window,
        cx: &mut App,
    ) -> f32 {
        let (channel, ms, repeat) = match animation {
            Animation::FadeIn => ("fade", 180, false),
            Animation::SlideUp => ("slide", 240, false),
            Animation::Pulse => ("pulse", 1600, true),
            Animation::Bounce => ("bounce", 800, true),
            Animation::None => unreachable!(),
        };
        let mut timing = Timing::new(self.duration(ms)).delay(delay.into());
        if repeat {
            timing = timing.iterations(IterationCount::Infinite);
        }
        // Only immutable offsets are shared. Playback stays keyed to the window
        // and site. Ease each leg separately, including asymmetric curves.
        thread_local! {
            static UNIT: Keyframes<f32> = Keyframes::try_new([
                Keyframe::new(0., 0.), Keyframe::new(1., 1.)
            ]).expect("fixed endpoints");
        }
        let sample =
            UNIT.with(|frames| animate_keyframes((id, channel), frames, timing, window, cx));
        if sample.status == MotionStatus::Delayed {
            return 0.;
        }
        let curve = easing(self.curve.unwrap_or(if repeat {
            Curve::EaseInOut
        } else {
            Curve::EaseOut
        }));
        let t = sample.value;
        if !repeat {
            curve.sample(t)
        } else if t < 0.5 {
            curve.sample(2. * t)
        } else {
            1. - curve.sample(2. * t - 1.)
        }
    }
}
