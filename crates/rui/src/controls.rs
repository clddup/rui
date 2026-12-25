//! Runtime projection of a control contract. No compiler dependency.
#[macro_export]
macro_rules! define_controls {
    ($($module:ident [$($tag:ident),+] {
        $($name:ident : $kind:ident $(($ty:ty))?),* $(,)?
    })+) => {$(
        pub mod $module {
            #[allow(unused_imports)]
            use super::*;
            pub struct Props {
                $(pub $name: $crate::define_controls!(@type $name $kind $(($ty))?),)*
            }
            pub fn render(scope: &mut $crate::native::Scope<'_>, props: Props) -> $crate::native::View {
                super::$module(scope, props)
            }
        }
    )+};
    (@type style styles) => { $crate::Styles };
    (@type children children) => { $crate::Children };
    (@type $_:ident text) => { ::std::string::String };
    (@type $_:ident optional_text) => { ::core::option::Option<::std::string::String> };
    (@type $_:ident required($ty:ty)) => { $ty };
    (@type $_:ident borrowed($ty:ty)) => { $ty };
    (@type $_:ident optional($ty:ty)) => { ::core::option::Option<$ty> };
    (@type $_:ident event($ty:ty)) => { $crate::Callback<$ty> };
    (@type $_:ident optional_event($ty:ty)) => { ::core::option::Option<$crate::Callback<$ty>> };
}
