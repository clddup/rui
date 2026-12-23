//! Both controls align to min, not zero. The final interval can be shorter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Range {
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

impl Range {
    pub fn new(min: f64, max: f64, step: f64) -> Option<Self> {
        let span = max - min;
        (span.is_finite()
            && span > 0.
            && step.is_finite()
            && step > 0.
            && min + step > min
            && max - step < max
            && (span / step).is_finite())
        .then_some(Self { min, max, step })
    }

    pub fn snap(self, value: f64) -> f64 {
        if value.is_nan() || value <= self.min {
            return self.min;
        }
        if value >= self.max {
            return self.max;
        }
        let index = ((value - self.min) / self.step).round();
        let snapped = index.mul_add(self.step, self.min).clamp(self.min, self.max);
        // Remove binary tails such as 0.30000000000000004 without imposing a
        // fixed number of decimals on small steps or rounding either endpoint.
        if snapped == self.min || snapped == self.max {
            return snapped;
        }
        let decimals = |n: f64| n.to_string().split_once('.').map_or(0, |(_, d)| d.len());
        let places = decimals(self.min).max(decimals(self.step));
        format!("{snapped:.places$}")
            .parse::<f64>()
            .unwrap_or(snapped)
            .clamp(self.min, self.max)
    }

    pub fn advance(self, value: f64, forward: bool) -> f64 {
        let current = self.snap(value);
        if forward {
            self.snap(current + self.step)
        } else if current == self.max {
            // Don't skip the last whole step when max isn't on the grid.
            let last = ((self.max - self.min) / self.step).floor();
            let before = self.snap(last.mul_add(self.step, self.min));
            if before < current {
                before
            } else {
                self.snap(current - self.step)
            }
        } else {
            self.snap(current - self.step)
        }
    }
}

#[test]
fn finite_range_keeps_both_endpoints_and_decimal_steps() {
    let r = Range::new(-0.1, 0.34, 0.1).unwrap();
    assert_eq!(r.advance(0.2, true), 0.3);
    assert_eq!(r.advance(0.3, true), 0.34);
    assert_eq!(r.advance(0.34, false), 0.3);
    assert_eq!(r.snap(f64::NAN), -0.1);
    for (min, max, step) in [
        (0., 0., 1.),
        (0., 1., 0.),
        (1., 2., f64::NAN),
        (-f64::MAX, f64::MAX, 1.),
        (0., 1., 1e-50),
    ] {
        assert!(Range::new(min, max, step).is_none());
    }
}
