//! The Rui compiler consumes syntax, binds it to a vocabulary and emits Rust.
//! Neither Cargo nor the windowing backend is needed to inspect a template.
mod bind;
mod contracts;
mod emit;
mod hooks;
pub mod ir;
pub mod live;
mod props;
mod schema;
mod styles;
mod validate;
pub use emit::Optimization;
pub use props::{PropDefault, PropField, describe_prop, event_name};
pub use validate::validate_component;
#[cfg(test)]
mod tests;

pub use rui_syntax as syntax;
pub use schema::{Compiler, ElementSpec, field_name as attribute_field};

impl Compiler {
    /// Parse and resolve without generating Rust. Useful for source diagnostics.
    pub fn analyze(&self, source: &str) -> syn::Result<ir::Component> {
        bind::resolve(self, syntax::parse(source)?)
    }

    /// Generate a Rust module against the Rui component ABI.
    pub fn compile(&self, source: &str) -> syn::Result<syn::File> {
        let component = self.analyze(source)?;
        self.generate(&component)
    }

    /// Emit an already analyzed component, preserving its source spans for tooling.
    pub fn generate(&self, component: &ir::Component) -> syn::Result<syn::File> {
        let table = component.dynamic_styles.then(|| emit::utilities(self));
        syn::parse2(emit::module(component, table, self)?.0)
    }

    /// Emit a component nested `depth` modules below a shared utility table.
    /// Use the same compiler configuration for analysis and all generated files.
    pub fn generate_shared(
        &self,
        component: &ir::Component,
        depth: usize,
    ) -> syn::Result<syn::File> {
        self.generate_shared_explained(component, depth)
            .map(|(file, _)| file)
    }

    /// Generate Rust and return the actual optimization decision in a single pass.
    pub fn generate_shared_explained(
        &self,
        component: &ir::Component,
        depth: usize,
    ) -> syn::Result<(syn::File, Optimization)> {
        let table = component.dynamic_styles.then(|| {
            let parents = std::iter::repeat_n(quote::quote!(super::), depth);
            quote::quote! { use #(#parents)* __RUI_UTILITIES; }
        });
        let (tokens, decision) = emit::module(component, table, self)?;
        Ok((syn::parse2(tokens)?, decision))
    }

    /// Emit once per batch, only if at least one component uses dynamic styles.
    pub fn utility_table(&self) -> syn::Result<syn::File> {
        syn::parse2(emit::utilities(self))
    }
}
