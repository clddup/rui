//! Public build-time vocabulary. This crate has no GUI or compiler dependencies.
#[macro_export]
macro_rules! controls {
    ($($apply:ident)::+ $(, $prefix:literal)?) => {
        $($apply)::+! {
            $($prefix;)?
            stepper[stepper] {
                style: styles,
                children: children,
                step: required(i32),
                on_step: event(Step),
            }
        }
    };
}
