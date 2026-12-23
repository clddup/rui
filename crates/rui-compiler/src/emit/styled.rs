//! Lower each contiguous run of static declarations to one borrowed Styled
//! transform. The method names and conversions come from the runtime's table.
use crate::ir::StyleOp;
use proc_macro2::TokenStream;
use quote::quote;
use rui_style::Declaration;

macro_rules! argument {
    () => { TokenStream::new() };
    ($value:ident) => { quote!(#$value) };
    ($convert:ident($value:ident)) => { quote!(::rui::__private::styled::$convert(#$value)) };
}

macro_rules! static_setters {
    ($($variant:ident $(($value:ident))? => $($method:ident($($arg:tt)*)).+,)*) => {
        fn append(chain: &mut TokenStream, declaration: Declaration) -> bool {
            use Declaration::*;
            match declaration {
                $($variant $(($value))? => {
                    $(
                        let arg = argument!($($arg)*);
                        // Fully qualify the trait: a consumer may define blanket
                        // extension methods with the same names. Flat statements
                        // also bound expression depth for long utility aliases.
                        chain.extend(quote! {
                            let __style = ::rui::__private::styled::Styled::$method(__style, #arg);
                        });
                    )+
                })*
                Motion(_) | Hover(_) | Active(_) | FocusVisible(_) | Disabled(_) => return false,
            }
            true
        }
    };
}
rui_style::gpui_setters!(static_setters);

pub(super) fn static_rules(plan: &[StyleOp]) -> TokenStream {
    let mut output = TokenStream::new();
    let mut chain = TokenStream::new();
    let flush = |output: &mut TokenStream, chain: &mut TokenStream| {
        if !chain.is_empty() {
            output.extend(quote! {
                ::rui::__private::Rule::Styled(|__style| { #chain }),
            });
            *chain = TokenStream::new();
        }
    };
    for op in plan {
        match op {
            StyleOp::Static(rules, _) => {
                for &rule in rules {
                    if !append(&mut chain, rule) {
                        flush(&mut output, &mut chain);
                        output.extend(quote!(::rui::__private::Rule::Builtin(#rule),));
                    }
                }
            }
            StyleOp::Native(path) => {
                flush(&mut output, &mut chain);
                output.extend(quote!(::rui::__private::Rule::Native(#path),));
            }
            _ => unreachable!("dynamic plans are emitted in expression order"),
        }
    }
    flush(&mut output, &mut chain);
    output
}
