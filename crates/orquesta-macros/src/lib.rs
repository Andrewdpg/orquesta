//! `#[derive(ErrorKind)]`: every error variant declares its class where it is defined, so the class
//! is born with the error instead of being written later in a hand-made `match` (revision 11, C5.3).
//!
//! ```ignore
//! #[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
//! #[kind(code = "store")]
//! pub enum Error {
//!     #[error(transparent)]
//!     #[kind(wrap)]                 // delegates `kind()` and `code()` to the only field
//!                                   // (`wrap = field` names it when there are more)
//!     Core(#[from] orquesta_core::Error),
//!     #[error("job `{id}` does not exist")]
//!     #[kind(NotFound)]             // a fixed class
//!     JobNotFound { id: String },
//!     #[error("…")]
//!     #[kind(by = Self::view_kind)] // decided on purpose by `fn(&Self) -> Kind`
//!     View { source: Box<Other> },
//! }
//! ```
//!
//! Messages: next to each `#[error("…")]` (English, what `Display` shows) goes `#[es("…")]` with the
//! same shape (the same fields, `.field` arguments and `{0}` that thiserror accepts), and
//! `message(Locale)` picks one by a `match` over `Locale`, so a new language does not compile until
//! every message exists. A `#[kind(wrap)]` variant delegates to its field's `message`;
//! `#[es(transparent)]` is for a foreign error that only has its own text.
//!
//! It generates `kind()`, `code()` (`"<code>.<variant_in_snake_case>"`, stable for the API and the
//! i18n catalog) and `CODES`, the leaf codes with their class (`None` for `by`). A variant without
//! `#[kind(…)]` does not compile.

use proc_macro::TokenStream;
use proc_macro2::{Literal, Span, TokenStream as TokenStream2, TokenTree};
use quote::quote;
use syn::{Data, DeriveInput, Fields, Ident, LitStr, Path, parse_macro_input};

enum Class {
    Fixed(Ident),
    /// Delegates to the only field, or to the named one.
    Wrap(Option<Ident>),
    By(Path),
}

#[proc_macro_derive(ErrorKind, attributes(kind, es))]
pub fn derive_error_kind(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    // The error is not lost: it becomes the `compile_error!` that the person sees.
    match expand(&input) {
        Ok(tokens) => tokens.into(),
        Err(e) => e.into_compile_error().into(),
    }
}

fn enum_code(input: &DeriveInput) -> syn::Result<String> {
    let mut code = None;
    for attr in input.attrs.iter().filter(|a| a.path().is_ident("kind")) {
        attr.parse_nested_meta(|m| {
            if m.path.is_ident("code") {
                code = Some(m.value()?.parse::<LitStr>()?.value());
                Ok(())
            } else {
                Err(m.error("expected `code = \"…\"`"))
            }
        })?;
    }
    code.ok_or_else(|| {
        syn::Error::new_spanned(&input.ident, "missing `#[kind(code = \"…\")]` on the enum")
    })
}

fn class_of(variant: &syn::Variant) -> syn::Result<Class> {
    let mut class = None;
    for attr in variant.attrs.iter().filter(|a| a.path().is_ident("kind")) {
        attr.parse_nested_meta(|m| {
            if class.is_some() {
                return Err(m.error("one `#[kind(…)]` per variant"));
            }
            if m.path.is_ident("wrap") {
                let field = if m.input.peek(syn::Token![=]) {
                    Some(m.value()?.parse::<Ident>()?)
                } else {
                    None
                };
                class = Some(Class::Wrap(field));
            } else if m.path.is_ident("by") {
                class = Some(Class::By(m.value()?.parse::<Path>()?));
            } else if let Some(id) = m.path.get_ident() {
                class = Some(Class::Fixed(id.clone()));
            } else {
                return Err(m.error("expected a `Kind` variant, `wrap` or `by = path`"));
            }
            Ok(())
        })?;
    }
    class.ok_or_else(|| {
        syn::Error::new_spanned(
            &variant.ident,
            "every variant declares its class: `#[kind(<Kind>)]`, `#[kind(wrap)]` or `#[kind(by = path)]`",
        )
    })
}

fn snake(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// `{0}` → `{_0}` (the tuple fields are bound as `_0`, `_1`…); `{{` is left alone.
fn positional(fmt: &str) -> String {
    let (mut out, mut it) = (String::new(), fmt.chars().peekable());
    while let Some(c) = it.next() {
        out.push(c);
        if c == '{' {
            match it.peek() {
                Some('{') => out.extend(it.next()),
                Some(d) if d.is_ascii_digit() => out.push('_'),
                _ => {}
            }
        }
    }
    out
}

/// The tokens of an `#[es(…)]` as the arguments of `format!`: the first string is the message
/// and `.field` (after the start, a `,` or a `=`) is the bound field, as in thiserror.
fn es_message(attr: &syn::Attribute) -> syn::Result<Option<(TokenStream2, Vec<String>)>> {
    let tokens = attr.meta.require_list()?.tokens.clone();
    if tokens.to_string() == "transparent" {
        return Ok(None);
    }
    let mut out = Vec::new();
    let (mut named, mut captured) = (Vec::new(), Vec::new());
    let mut prev: Option<TokenTree> = None;
    let mut it = tokens.into_iter().peekable();
    while let Some(tt) = it.next() {
        let at_arg = match &prev {
            None => true,
            Some(TokenTree::Punct(p)) => p.as_char() == ',' || p.as_char() == '=',
            _ => false,
        };
        let is_field = matches!(&tt, TokenTree::Punct(p) if p.as_char() == '.')
            && at_arg
            && matches!(it.peek(), Some(TokenTree::Ident(_)));
        if let (TokenTree::Ident(i), true) = (&tt, at_arg && !out.is_empty())
            && matches!(it.peek(), Some(TokenTree::Punct(p)) if p.as_char() == '=')
        {
            named.push(i.to_string());
        }
        prev = Some(tt.clone());
        if is_field {
            continue;
        }
        out.push(match tt {
            TokenTree::Literal(l) if out.is_empty() => {
                let lit: LitStr = syn::parse2(TokenTree::Literal(l.clone()).into())
                    .map_err(|_| syn::Error::new(l.span(), "`#[es(…)]` starts with a string"))?;
                let text = positional(&lit.value());
                captured = captures(&text);
                let mut new = Literal::string(&text);
                new.set_span(l.span());
                TokenTree::Literal(new)
            }
            other => other,
        });
    }
    captured.retain(|c| !named.contains(c));
    Ok(Some((out.into_iter().collect(), captured)))
}

/// The names a format string captures with no format spec (`{path}`), once each.
fn captures(fmt: &str) -> Vec<String> {
    let (mut found, mut it) = (Vec::new(), fmt.chars().peekable());
    while let Some(c) = it.next() {
        if c != '{' {
            continue;
        }
        if it.peek() == Some(&'{') {
            it.next();
            continue;
        }
        let name: String =
            std::iter::from_fn(|| it.next_if(|c| c.is_alphanumeric() || *c == '_')).collect();
        // Only a plain `{name}` goes through `Display`; `{name:o}`, `{name:?}` format the field itself.
        if !name.is_empty() && it.peek() == Some(&'}') && !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

/// The pattern that ignores the fields, and the one that binds the only field as `inner`.
fn patterns(v: &syn::Variant) -> syn::Result<(TokenStream2, Option<TokenStream2>)> {
    let id = &v.ident;
    let inner = Ident::new("inner", Span::call_site());
    Ok(match &v.fields {
        Fields::Unit => (quote!(Self::#id), None),
        Fields::Unnamed(f) => (
            quote!(Self::#id(..)),
            (f.unnamed.len() == 1).then(|| quote!(Self::#id(#inner))),
        ),
        Fields::Named(f) => (
            quote!(Self::#id { .. }),
            (f.named.len() == 1).then(|| {
                let name = f.named[0].ident.as_ref();
                quote!(Self::#id { #name: #inner })
            }),
        ),
    })
}

fn type_is_path(ty: &syn::Type) -> bool {
    matches!(ty, syn::Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == "PathBuf" || s.ident == "Path"))
}

/// The `match` arm that formats a variant's Spanish message (`None`: the foreign error's own text).
fn es_arm(
    v: &syn::Variant,
    cfg: &[&syn::Attribute],
    format: Option<(TokenStream2, Vec<String>)>,
) -> TokenStream2 {
    let id = &v.ident;
    // The bound names with their types: `_0`, `_1`… for a tuple, the field names otherwise.
    let bound: Vec<(Ident, &syn::Type)> = match &v.fields {
        Fields::Unit => Vec::new(),
        Fields::Unnamed(f) => (0..)
            .zip(&f.unnamed)
            .map(|(i, f)| (Ident::new(&format!("_{i}"), Span::call_site()), &f.ty))
            .collect(),
        Fields::Named(f) => f
            .named
            .iter()
            .filter_map(|f| Some((f.ident.clone()?, &f.ty)))
            .collect(),
    };
    let names: Vec<_> = bound.iter().map(|(n, _)| n).collect();
    let pattern = match &v.fields {
        Fields::Unit => quote!(Self::#id),
        Fields::Unnamed(_) => quote!(Self::#id(#(#names),*)),
        Fields::Named(_) => quote!(Self::#id { #(#names),* }),
    };
    let uses = matches!(v.fields, Fields::Named(_)).then(|| quote!(let _ = (#(&#names,)*);));
    let (body, shown) = match format {
        Some((args, captured)) => (quote!(::std::format!(#args)), captured),
        None => (quote!(::std::string::ToString::to_string(self)), Vec::new()),
    };
    let import = (!shown.is_empty()).then(|| {
        quote!(
            use ::orquesta_core::{ViaDisplay as _, ViaMessage as _};
        )
    });
    // A path has no `Display`; any other field goes by its type: our errors by `message`.
    let shown = bound
        .iter()
        .filter(|(n, _)| shown.contains(&n.to_string()))
        .map(|(n, ty)| {
            if type_is_path(ty) {
                quote!(let #n = #n.display();)
            } else {
                quote!(let #n = (&::orquesta_core::Tag(#n, locale)).localized();)
            }
        });
    quote!(#(#cfg)* #pattern => {
        #import
        #uses
        #(#shown)*
        #body
    },)
}

/// The arms of the generated `match`es, one per variant.
#[derive(Default)]
struct Arms {
    kinds: Vec<TokenStream2>,
    codes: Vec<TokenStream2>,
    table: Vec<TokenStream2>,
    messages: Vec<TokenStream2>,
}

fn is_transparent(v: &syn::Variant) -> bool {
    v.attrs.iter().any(|a| {
        a.path().is_ident("error")
            && matches!(&a.meta, syn::Meta::List(l) if l.tokens.to_string() == "transparent")
    })
}

impl Arms {
    fn add(&mut self, v: &syn::Variant, prefix: &str) -> syn::Result<()> {
        let kind = quote!(::orquesta_core::Kind);
        let cfg: Vec<_> = v
            .attrs
            .iter()
            .filter(|a| a.path().is_ident("cfg"))
            .collect();
        let (any, one) = patterns(v)?;
        let code = format!("{prefix}.{}", snake(&v.ident.to_string()));
        let class = class_of(v)?;
        let es = v.attrs.iter().find(|a| a.path().is_ident("es"));
        match (es, &class) {
            (Some(attr), _) => {
                let message = es_message(attr)?;
                if message.is_none() && matches!(class, Class::Wrap(_)) {
                    return Err(syn::Error::new_spanned(
                        attr,
                        "a `#[kind(wrap)]` variant delegates its message to the inner error (so it follows the locale): drop `#[es(transparent)]`",
                    ));
                }
                self.messages.push(es_arm(v, &cfg, message));
            }
            // `#[error(transparent)]` + `#[kind(wrap)]`: the message is the inner error's.
            (None, Class::Wrap(_)) if is_transparent(v) => {}
            (None, _) => {
                return Err(syn::Error::new_spanned(
                    &v.ident,
                    "every variant has its Spanish message: `#[es(\"…\")]` (a `#[error(transparent)]` wrap is the only exception)",
                ));
            }
        }
        let wrapped = match &class {
            Class::Wrap(Some(field)) => {
                let id = &v.ident;
                Some(quote!(Self::#id { #field: inner, .. }))
            }
            Class::Wrap(None) => Some(one.ok_or_else(|| {
                syn::Error::new_spanned(
                    &v.ident,
                    "`#[kind(wrap)]` needs exactly one field; name it with `wrap = field`",
                )
            })?),
            _ => None,
        };
        if let Some(one) = wrapped {
            self.kinds.push(quote!(#(#cfg)* #one => inner.kind(),));
            self.codes.push(quote!(#(#cfg)* #one => inner.code(),));
            if es.is_none() {
                self.messages
                    .push(quote!(#(#cfg)* #one => inner.message(locale),));
            }
            return Ok(());
        }
        self.codes.push(quote!(#(#cfg)* #any => #code,));
        match class {
            Class::Fixed(k) => {
                self.kinds.push(quote!(#(#cfg)* #any => #kind::#k,));
                self.table
                    .push(quote!(#(#cfg)* (#code, ::core::option::Option::Some(#kind::#k)),));
            }
            Class::By(f) => {
                self.kinds.push(quote!(#(#cfg)* #any => #f(self),));
                self.table
                    .push(quote!(#(#cfg)* (#code, ::core::option::Option::None),));
            }
            Class::Wrap(_) => {}
        }
        Ok(())
    }
}

fn expand(input: &DeriveInput) -> syn::Result<TokenStream2> {
    let Data::Enum(data) = &input.data else {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "ErrorKind is for enums",
        ));
    };
    let prefix = enum_code(input)?;
    let kind = quote!(::orquesta_core::Kind);
    let mut arms = Arms::default();
    for v in &data.variants {
        arms.add(v, &prefix)?;
    }
    let Arms {
        kinds,
        codes,
        table,
        messages,
    } = arms;
    let ty = &input.ident;
    let (imp, tyg, wher) = input.generics.split_for_impl();
    Ok(quote! {
        impl #imp ::orquesta_core::Message for #ty #tyg #wher {
            fn message(&self, locale: ::orquesta_core::Locale) -> ::std::string::String {
                Self::message(self, locale)
            }
        }

        impl #imp #ty #tyg #wher {
            /// The class of the error: the edges pick the HTTP status and the exit code from it,
            /// never from the text.
            pub fn kind(&self) -> #kind {
                match self { #(#kinds)* }
            }

            /// The stable code of the error, for the API and the i18n catalog.
            pub fn code(&self) -> &'static str {
                match self { #(#codes)* }
            }

            /// The message in the person's language: English is what `Display` shows.
            pub fn message(&self, locale: ::orquesta_core::Locale) -> ::std::string::String {
                match locale {
                    ::orquesta_core::Locale::En => ::std::string::ToString::to_string(self),
                    ::orquesta_core::Locale::Es => match self { #(#messages)* },
                }
            }

            /// The codes of this enum's own variants with their class (`None`: decided at runtime).
            pub const CODES: &'static [(&'static str, ::core::option::Option<#kind>)] = &[#(#table)*];
        }
    })
}
