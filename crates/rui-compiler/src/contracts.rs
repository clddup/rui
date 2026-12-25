//! Build-time projection. Payload types need not resolve on the host.
#[macro_export]
macro_rules! control_specs {
    ($base:literal; $($module:ident [$($tag:ident),+] {
        $($name:ident : $kind:ident $(($ty:ty))?),* $(,)?
    })+) => {{
        let mut specs = ::std::vec::Vec::new();
        $(
            let spec = $crate::ElementSpec::new(concat!($base, "::", stringify!($module)));
            $(let spec = $crate::control_specs!(@field spec $name $kind $(($ty))?);)*
            specs.extend([$(stringify!($tag)),+].map(|tag| (tag, spec.clone())));
        )+
        specs
    }};
    (@field $s:ident style styles) => { $s.styled() };
    (@field $s:ident children children) => { $s.children() };
    (@field $s:ident $n:ident text) => { $s.text(stringify!($n), true) };
    (@field $s:ident $n:ident optional_text) => { $s.text(stringify!($n), false) };
    (@field $s:ident $n:ident required($ty:ty)) => { $s.required(stringify!($n)) };
    (@field $s:ident $n:ident borrowed($ty:ty)) => { $s.borrowed(stringify!($n)) };
    (@field $s:ident $n:ident optional($ty:ty)) => { $s.optional(stringify!($n)) };
    (@field $s:ident $n:ident event($ty:ty)) => { $s.event(stringify!($n), true) };
    (@field $s:ident $n:ident optional_event($ty:ty)) => { $s.event(stringify!($n), false) };
}
