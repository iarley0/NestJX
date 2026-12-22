use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::{format_ident, quote};
use syn::{
    Attribute, Expr, Fields, FnArg, GenericArgument, Ident, ImplItem, ItemImpl, ItemStruct, LitInt,
    LitStr, Meta, Path, PathArguments, Token, Type,
    parse::{Parse, ParseStream},
    parse_macro_input,
    punctuated::Punctuated,
};

/// Marks a struct as an injectable singleton provider.
///
/// Fields of type `Arc<T>` are resolved automatically from `AppContainer`.
/// Non-`Arc` fields and fields annotated with `#[inject(default)]` use `Default::default()`.
#[proc_macro_attribute]
pub fn injectable(attr: TokenStream, item: TokenStream) -> TokenStream {
    let args = parse_macro_input!(attr as CratePathArg);
    let mut input = parse_macro_input!(item as ItemStruct);
    match expand_injectable(&args, &mut input) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

/// Declares a NestJX module registering `imports`, `providers`, and `controllers`.
#[proc_macro_attribute]
pub fn module(attr: TokenStream, item: TokenStream) -> TokenStream {
    let args = parse_macro_input!(attr as ModuleArgs);
    let input = parse_macro_input!(item as ItemStruct);
    expand_module(&args, &input).into()
}

/// Marks an `impl` block as a NestJX HTTP controller with an optional route prefix.
#[proc_macro_attribute]
pub fn controller(attr: TokenStream, item: TokenStream) -> TokenStream {
    let args = parse_macro_input!(attr as ControllerArgs);
    let mut input = parse_macro_input!(item as ItemImpl);
    match expand_controller(&args, &mut input) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

/// Derives `OpenApiSchema` for structs with named fields.
#[proc_macro_derive(OpenApiSchema)]
pub fn derive_openapi_schema(item: TokenStream) -> TokenStream {
    let input = parse_macro_input!(item as ItemStruct);
    match expand_openapi_schema(&input) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

/// Pass-through route attribute recognized by `#[controller]`.
#[proc_macro_attribute]
pub fn get(_attr: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Pass-through route attribute recognized by `#[controller]`.
#[proc_macro_attribute]
pub fn post(_attr: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Pass-through route attribute recognized by `#[controller]`.
#[proc_macro_attribute]
pub fn put(_attr: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Pass-through route attribute recognized by `#[controller]`.
#[proc_macro_attribute]
pub fn delete(_attr: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Pass-through route attribute recognized by `#[controller]`.
#[proc_macro_attribute]
pub fn patch(_attr: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Pass-through route attribute recognized by `#[controller]`.
#[proc_macro_attribute]
pub fn head(_attr: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Pass-through status code attribute recognized by `#[controller]`.
#[proc_macro_attribute]
pub fn http_code(_attr: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Pass-through response header attribute recognized by `#[controller]`.
#[proc_macro_attribute]
pub fn header(_attr: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Pass-through edge policy attribute recognized by `#[controller]`.
#[proc_macro_attribute]
pub fn edge(_attr: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Pass-through OpenAPI metadata attribute recognized by `#[controller]`.
#[proc_macro_attribute]
pub fn openapi(_attr: TokenStream, item: TokenStream) -> TokenStream {
    item
}

struct CratePathArg {
    di_crate: Option<Path>,
}

impl Parse for CratePathArg {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        if input.is_empty() {
            return Ok(Self { di_crate: None });
        }
        let key: Ident = input.parse()?;
        if key != "crate" {
            return Err(syn::Error::new(key.span(), "expected `crate = <path>`"));
        }
        let _eq: Token![=] = input.parse()?;
        let path: Path = input.parse()?;
        Ok(Self {
            di_crate: Some(path),
        })
    }
}

fn default_di_path() -> Path {
    syn::parse_quote!(::nestjx_native::di)
}

fn default_native_path() -> Path {
    syn::parse_quote!(::nestjx_native)
}

fn expand_injectable(args: &CratePathArg, input: &mut ItemStruct) -> syn::Result<TokenStream2> {
    let di_path = args.di_crate.clone().unwrap_or_else(default_di_path);
    let struct_ident = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    let mut dep_entries: Vec<TokenStream2> = Vec::new();
    let mut field_inits: Vec<TokenStream2> = Vec::new();

    match &mut input.fields {
        Fields::Named(named) => {
            for field in &mut named.named {
                let Some(field_ident) = field.ident.clone() else {
                    continue;
                };
                let use_default = strip_inject_default_attr(&mut field.attrs)?;
                if !use_default && let Some(inner_ty) = extract_arc_inner(&field.ty) {
                    dep_entries.push(quote! {
                        #di_path::Dependency::of::<#inner_ty>()
                    });
                    field_inits.push(quote! {
                        #field_ident: container.resolve::<#inner_ty>()?
                    });
                } else {
                    field_inits.push(quote! {
                        #field_ident: ::core::default::Default::default()
                    });
                }
            }
        }
        Fields::Unit => {}
        Fields::Unnamed(unnamed) => {
            return Err(syn::Error::new_spanned(
                unnamed,
                "#[injectable] supports structs with named fields or unit structs",
            ));
        }
    }

    let container_ident = if dep_entries.is_empty() {
        format_ident!("_container")
    } else {
        format_ident!("container")
    };

    let build_body = match &input.fields {
        Fields::Named(_) => quote! {
            ::core::result::Result::Ok(Self {
                #(#field_inits,)*
            })
        },
        Fields::Unit => quote! {
            ::core::result::Result::Ok(Self)
        },
        Fields::Unnamed(_) => quote! {},
    };

    Ok(quote! {
        #input

        impl #impl_generics #di_path::Injectable for #struct_ident #ty_generics #where_clause {
            fn dependencies() -> ::std::vec::Vec<#di_path::Dependency> {
                ::std::vec![#(#dep_entries),*]
            }

            fn build(
                #container_ident: &#di_path::AppContainer,
            ) -> ::core::result::Result<Self, #di_path::DiError> {
                #build_body
            }
        }
    })
}

fn strip_inject_default_attr(attrs: &mut Vec<Attribute>) -> syn::Result<bool> {
    let mut found_default = false;
    let mut retained = Vec::with_capacity(attrs.len());
    for attr in attrs.drain(..) {
        if attr.path().is_ident("inject") {
            let ident: Ident = attr.parse_args()?;
            if ident == "default" {
                found_default = true;
            } else {
                return Err(syn::Error::new(
                    ident.span(),
                    "unsupported #[inject(...)] argument; expected `default`",
                ));
            }
        } else {
            retained.push(attr);
        }
    }
    *attrs = retained;
    Ok(found_default)
}

fn extract_arc_inner(ty: &Type) -> Option<&Type> {
    let Type::Path(type_path) = ty else {
        return None;
    };
    if type_path.qself.is_some() {
        return None;
    }
    let last = type_path.path.segments.last()?;
    if last.ident != "Arc" {
        return None;
    }
    let PathArguments::AngleBracketed(args) = &last.arguments else {
        return None;
    };
    if args.args.len() != 1 {
        return None;
    }
    match args.args.first()? {
        GenericArgument::Type(inner) => Some(inner),
        _ => None,
    }
}

struct ModuleArgs {
    imports: Vec<Type>,
    providers: Vec<Type>,
    controllers: Vec<Type>,
    di_crate: Option<Path>,
    native_crate: Option<Path>,
}

impl Parse for ModuleArgs {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let mut imports = Vec::new();
        let mut providers = Vec::new();
        let mut controllers = Vec::new();
        let mut di_crate = None;
        let mut native_crate = None;

        while !input.is_empty() {
            let key: Ident = input.parse()?;
            let _eq: Token![=] = input.parse()?;
            match key.to_string().as_str() {
                "imports" => {
                    imports.extend(parse_type_list(input)?);
                }
                "providers" => {
                    providers.extend(parse_type_list(input)?);
                }
                "controllers" => {
                    controllers.extend(parse_type_list(input)?);
                }
                "crate" => {
                    di_crate = Some(input.parse()?);
                }
                "native" => {
                    native_crate = Some(input.parse()?);
                }
                _ => {
                    return Err(syn::Error::new(
                        key.span(),
                        "expected `imports`, `providers`, `controllers`, `crate`, or `native`",
                    ));
                }
            }
            if input.peek(Token![,]) {
                let _comma: Token![,] = input.parse()?;
            }
        }

        Ok(Self {
            imports,
            providers,
            controllers,
            di_crate,
            native_crate,
        })
    }
}

fn parse_type_list(input: ParseStream<'_>) -> syn::Result<Vec<Type>> {
    let content;
    let _bracket = syn::bracketed!(content in input);
    let types: Punctuated<Type, Token![,]> = Punctuated::parse_terminated(&content)?;
    Ok(types.into_iter().collect())
}

fn expand_module(args: &ModuleArgs, input: &ItemStruct) -> TokenStream2 {
    let di_path = args.di_crate.clone().unwrap_or_else(default_di_path);
    let native_path = args
        .native_crate
        .clone()
        .unwrap_or_else(default_native_path);
    let ident = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    let import_stmts = args.imports.iter().map(|ty| {
        quote! { builder.register_module::<#ty>(); }
    });
    let provider_stmts = args.providers.iter().map(|ty| {
        quote! { builder.register_provider::<#ty>(); }
    });
    let controller_stmts = args.controllers.iter().map(|ty| {
        quote! { #native_path::register_controller::<#ty>(builder); }
    });

    let has_any =
        !args.imports.is_empty() || !args.providers.is_empty() || !args.controllers.is_empty();
    let builder_ident = if has_any {
        format_ident!("builder")
    } else {
        format_ident!("_builder")
    };

    quote! {
        #input

        impl #impl_generics #di_path::Module for #ident #ty_generics #where_clause {
            fn register(#builder_ident: &mut #di_path::ContainerBuilder) {
                #(#import_stmts)*
                #(#provider_stmts)*
                #(#controller_stmts)*
            }
        }
    }
}

struct ControllerArgs {
    prefix: String,
    native_crate: Option<Path>,
}

impl Parse for ControllerArgs {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let mut prefix = String::new();
        let mut native_crate = None;

        if input.is_empty() {
            return Ok(Self {
                prefix,
                native_crate,
            });
        }

        if input.peek(LitStr) {
            let lit: LitStr = input.parse()?;
            prefix = lit.value();
            if input.peek(Token![,]) {
                let _comma: Token![,] = input.parse()?;
            }
        }

        while !input.is_empty() {
            let key: Ident = input.parse()?;
            let _eq: Token![=] = input.parse()?;
            if key == "crate" {
                native_crate = Some(input.parse()?);
            } else if key == "prefix" {
                let lit: LitStr = input.parse()?;
                prefix = lit.value();
            } else {
                return Err(syn::Error::new(
                    key.span(),
                    "expected prefix string literal or `crate = <path>`",
                ));
            }
            if input.peek(Token![,]) {
                let _comma: Token![,] = input.parse()?;
            }
        }

        Ok(Self {
            prefix,
            native_crate,
        })
    }
}

#[derive(Default)]
struct ParsedEdge {
    auth: Option<bool>,
    cache_ttl_ms: Option<u64>,
    rate_limit_disabled: bool,
    rate_limit: Option<(u32, u32)>,
    compression: Option<bool>,
}

#[derive(Default)]
struct ParsedOpenApi {
    summary: Option<String>,
    request_ty: Option<Type>,
    response_ty: Option<Type>,
}

struct ParsedRoute {
    method_ident: Ident,
    is_async: bool,
    http_method: &'static str,
    path: String,
    http_code: Option<u16>,
    headers: Vec<(String, String)>,
    edge: ParsedEdge,
    openapi: ParsedOpenApi,
    param_types: Vec<Type>,
}

fn expand_controller(args: &ControllerArgs, input: &mut ItemImpl) -> syn::Result<TokenStream2> {
    if input.trait_.is_some() {
        return Err(syn::Error::new_spanned(
            &input.self_ty,
            "#[controller] must be applied to an inherent `impl` block",
        ));
    }

    let native_path = args
        .native_crate
        .clone()
        .unwrap_or_else(default_native_path);
    let self_ty = &input.self_ty;
    let (impl_generics, _, where_clause) = input.generics.split_for_impl();
    let prefix = &args.prefix;

    let mut routes: Vec<ParsedRoute> = Vec::new();

    for item in &mut input.items {
        if let ImplItem::Fn(method) = item
            && let Some(route) = extract_route_from_method(method)?
        {
            routes.push(route);
        }
    }

    let route_builders: Vec<TokenStream2> = routes
        .iter()
        .map(|route| emit_route_spec(&native_path, route))
        .collect();

    let controller_self = if routes.is_empty() {
        format_ident!("_self_arc")
    } else {
        format_ident!("self_arc")
    };

    Ok(quote! {
        #input

        impl #impl_generics #native_path::Controller for #self_ty #where_clause {
            fn prefix() -> &'static str {
                #prefix
            }

            fn routes(self: ::std::sync::Arc<Self>) -> ::std::vec::Vec<#native_path::RouteSpec> {
                let #controller_self = self;
                ::std::vec![
                    #(#route_builders),*
                ]
            }
        }
    })
}

fn extract_route_from_method(method: &mut syn::ImplItemFn) -> syn::Result<Option<ParsedRoute>> {
    let mut http_method: Option<&'static str> = None;
    let mut route_path = String::new();
    let mut http_code: Option<u16> = None;
    let mut headers: Vec<(String, String)> = Vec::new();
    let mut edge = ParsedEdge::default();
    let mut openapi = ParsedOpenApi::default();
    let mut doc_summary: Option<String> = None;
    let mut retained_attrs: Vec<Attribute> = Vec::with_capacity(method.attrs.len());

    for attr in method.attrs.drain(..) {
        let Some(last_ident) = attr.path().segments.last().map(|s| s.ident.to_string()) else {
            retained_attrs.push(attr);
            continue;
        };
        match last_ident.as_str() {
            "get" | "post" | "put" | "delete" | "patch" | "head" => {
                if http_method.is_some() {
                    return Err(syn::Error::new_spanned(
                        attr,
                        "only one HTTP method attribute may be applied to a handler",
                    ));
                }
                http_method = Some(match last_ident.as_str() {
                    "get" => "GET",
                    "post" => "POST",
                    "put" => "PUT",
                    "delete" => "DELETE",
                    "patch" => "PATCH",
                    _ => "HEAD",
                });
                route_path = parse_optional_route_path(&attr)?;
            }
            "http_code" => {
                let lit: LitInt = attr.parse_args()?;
                let code: u16 = lit.base10_parse()?;
                if !(100..=599).contains(&code) {
                    return Err(syn::Error::new(
                        lit.span(),
                        "#[http_code] must be a valid HTTP status code between 100 and 599",
                    ));
                }
                http_code = Some(code);
            }
            "header" => {
                let parsed: HeaderAttr = attr.parse_args()?;
                headers.push((parsed.name, parsed.value));
            }
            "edge" => {
                parse_edge_attr(&attr, &mut edge)?;
            }
            "openapi" => {
                parse_openapi_attr(&attr, &mut openapi)?;
            }
            "doc" => {
                if doc_summary.is_none()
                    && let Meta::NameValue(nv) = &attr.meta
                    && let Expr::Lit(expr_lit) = &nv.value
                    && let syn::Lit::Str(lit_str) = &expr_lit.lit
                {
                    let trimmed = lit_str.value().trim().to_owned();
                    if !trimmed.is_empty() {
                        doc_summary = Some(trimmed);
                    }
                }
                retained_attrs.push(attr);
            }
            _ => retained_attrs.push(attr),
        }
    }

    method.attrs = retained_attrs;

    let Some(http_method) = http_method else {
        return Ok(None);
    };

    if openapi.summary.is_none() {
        openapi.summary = doc_summary;
    }

    let mut has_self = false;
    let mut param_types = Vec::new();
    for input in &method.sig.inputs {
        match input {
            FnArg::Receiver(recv) => {
                if recv.reference.is_none() || recv.mutability.is_some() {
                    return Err(syn::Error::new_spanned(
                        recv,
                        "controller route handlers must take `&self`",
                    ));
                }
                has_self = true;
            }
            FnArg::Typed(pat_ty) => {
                param_types.push((*pat_ty.ty).clone());
            }
        }
    }

    if !has_self {
        return Err(syn::Error::new_spanned(
            &method.sig,
            "controller route handlers must take `&self`",
        ));
    }

    Ok(Some(ParsedRoute {
        method_ident: method.sig.ident.clone(),
        is_async: method.sig.asyncness.is_some(),
        http_method,
        path: route_path,
        http_code,
        headers,
        edge,
        openapi,
        param_types,
    }))
}

fn parse_optional_route_path(attr: &Attribute) -> syn::Result<String> {
    match &attr.meta {
        Meta::Path(_) => Ok(String::new()),
        Meta::List(list) => {
            if list.tokens.is_empty() {
                return Ok(String::new());
            }
            let lit: LitStr = attr.parse_args()?;
            Ok(lit.value())
        }
        Meta::NameValue(nv) => Err(syn::Error::new_spanned(
            nv,
            "expected #[get] or #[get(\"/path\")]",
        )),
    }
}

struct HeaderAttr {
    name: String,
    value: String,
}

impl Parse for HeaderAttr {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let name_lit: LitStr = input.parse()?;
        let _comma: Token![,] = input.parse()?;
        let value_lit: LitStr = input.parse()?;
        let lower = name_lit.value().to_ascii_lowercase();
        if lower.is_empty()
            || !lower
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        {
            return Err(syn::Error::new(
                name_lit.span(),
                "invalid static HTTP header name",
            ));
        }
        let value = value_lit.value();
        if !value
            .bytes()
            .all(|b| b == b'\t' || (0x20..=0x7E).contains(&b))
        {
            return Err(syn::Error::new(
                value_lit.span(),
                "invalid static HTTP header value",
            ));
        }
        Ok(Self { name: lower, value })
    }
}

fn parse_edge_attr(attr: &Attribute, edge: &mut ParsedEdge) -> syn::Result<()> {
    attr.parse_nested_meta(|meta| {
        if meta.path.is_ident("auth") {
            let val: syn::LitBool = meta.value()?.parse()?;
            edge.auth = Some(val.value);
            return Ok(());
        }
        if meta.path.is_ident("cache_ttl_ms") {
            let val: LitInt = meta.value()?.parse()?;
            edge.cache_ttl_ms = Some(val.base10_parse()?);
            return Ok(());
        }
        if meta.path.is_ident("compression") {
            let val: syn::LitBool = meta.value()?.parse()?;
            edge.compression = Some(val.value);
            return Ok(());
        }
        if meta.path.is_ident("rate_limit") {
            if meta.input.peek(Token![=]) {
                let val: syn::LitBool = meta.value()?.parse()?;
                if val.value {
                    return Err(meta.error(
                        "use `rate_limit(capacity, refill_per_second)` to configure a route rate limit",
                    ));
                }
                edge.rate_limit_disabled = true;
                edge.rate_limit = None;
                return Ok(());
            }
            let content;
            syn::parenthesized!(content in meta.input);
            let cap: LitInt = content.parse()?;
            let _comma: Token![,] = content.parse()?;
            let refill: LitInt = content.parse()?;
            edge.rate_limit = Some((cap.base10_parse()?, refill.base10_parse()?));
            edge.rate_limit_disabled = false;
            return Ok(());
        }
        Err(meta.error(
            "unsupported #[edge(...)] key; expected `auth`, `cache_ttl_ms`, `rate_limit`, or `compression`",
        ))
    })
}

fn parse_openapi_attr(attr: &Attribute, openapi: &mut ParsedOpenApi) -> syn::Result<()> {
    attr.parse_nested_meta(|meta| {
        if meta.path.is_ident("summary") {
            let val: LitStr = meta.value()?.parse()?;
            openapi.summary = Some(val.value());
            return Ok(());
        }
        if meta.path.is_ident("request") {
            let ty: Type = meta.value()?.parse()?;
            openapi.request_ty = Some(ty);
            return Ok(());
        }
        if meta.path.is_ident("response") {
            let ty: Type = meta.value()?.parse()?;
            openapi.response_ty = Some(ty);
            return Ok(());
        }
        Err(meta
            .error("unsupported #[openapi(...)] key; expected `summary`, `request`, or `response`"))
    })
}

fn emit_route_spec(native_path: &Path, route: &ParsedRoute) -> TokenStream2 {
    let method_ident = &route.method_ident;
    let route_path = &route.path;
    let http_method_expr = match route.http_method {
        "GET" => quote! { #native_path::http::Method::GET },
        "POST" => quote! { #native_path::http::Method::POST },
        "PUT" => quote! { #native_path::http::Method::PUT },
        "DELETE" => quote! { #native_path::http::Method::DELETE },
        "PATCH" => quote! { #native_path::http::Method::PATCH },
        _ => quote! { #native_path::http::Method::HEAD },
    };

    let req_ident = if route.param_types.is_empty() {
        format_ident!("_req")
    } else {
        format_ident!("req")
    };

    let arg_idents: Vec<Ident> = (0..route.param_types.len())
        .map(|idx| format_ident!("__arg_{idx}"))
        .collect();

    let extractions = route
        .param_types
        .iter()
        .zip(&arg_idents)
        .map(|(ty, arg_ident)| {
            quote! {
                let #arg_ident = match <#ty as #native_path::FromRequest>::from_request(&#req_ident) {
                    ::core::result::Result::Ok(value) => value,
                    ::core::result::Result::Err(err) => {
                        return #native_path::IntoResponse::into_response(err);
                    }
                };
            }
        });

    let call_expr = if route.is_async {
        quote! { controller.#method_ident(#(#arg_idents),*).await }
    } else {
        quote! { controller.#method_ident(#(#arg_idents),*) }
    };

    let apply_status = route.http_code.map(|code| {
        quote! {
            if let ::core::result::Result::Ok(status) = #native_path::http::StatusCode::from_u16(#code) {
                *response.status_mut() = status;
            }
        }
    });

    let apply_headers: Vec<TokenStream2> = route
        .headers
        .iter()
        .map(|(name, value)| {
            quote! {
                response.headers_mut().insert(
                    #native_path::http::header::HeaderName::from_static(#name),
                    #native_path::http::header::HeaderValue::from_static(#value),
                );
            }
        })
        .collect();

    let response_expr = if apply_status.is_some() || !apply_headers.is_empty() {
        quote! {
            let mut response = #native_path::IntoResponse::into_response(result);
            if response.status().is_success() {
                #apply_status
                #(#apply_headers)*
            }
            response
        }
    } else {
        quote! {
            #native_path::IntoResponse::into_response(result)
        }
    };

    let auth_expr = match route.edge.auth {
        Some(true) => quote! { ::core::option::Option::Some(true) },
        Some(false) => quote! { ::core::option::Option::Some(false) },
        None => quote! { ::core::option::Option::None },
    };
    let cache_expr = match route.edge.cache_ttl_ms {
        Some(ttl) => quote! { ::core::option::Option::Some(#ttl) },
        None => quote! { ::core::option::Option::None },
    };
    let compression_expr = match route.edge.compression {
        Some(true) => quote! { ::core::option::Option::Some(true) },
        Some(false) => quote! { ::core::option::Option::Some(false) },
        None => quote! { ::core::option::Option::None },
    };
    let rate_limit_expr = if route.edge.rate_limit_disabled {
        quote! { #native_path::RouteRateLimit::Disabled }
    } else if let Some((capacity, refill_per_second)) = route.edge.rate_limit {
        quote! {
            #native_path::RouteRateLimit::Custom(#native_path::RateLimitConfig {
                capacity: #capacity,
                refill_per_second: #refill_per_second,
            })
        }
    } else {
        quote! { #native_path::RouteRateLimit::Inherit }
    };

    let op_id = method_ident.to_string();
    let summary_expr = match &route.openapi.summary {
        Some(text) => quote! { ::core::option::Option::Some(#text.to_owned()) },
        None => quote! { ::core::option::Option::None },
    };
    let status_code = route.http_code.unwrap_or(200);

    let openapi_param_calls = route.param_types.iter().map(|ty| {
        quote! {
            <#ty as #native_path::FromRequest>::describe_openapi(&mut operation);
        }
    });

    let openapi_headers = route.headers.iter().map(|(name, value)| {
        quote! {
            operation.response_headers.push((#name.to_owned(), #value.to_owned()));
        }
    });

    let openapi_request = route.openapi.request_ty.as_ref().map(|ty| {
        quote! {
            operation.request_schema_name = ::core::option::Option::Some(
                <#ty as #native_path::OpenApiSchema>::schema_name().to_owned()
            );
            operation.component_schemas.push((
                <#ty as #native_path::OpenApiSchema>::schema_name().to_owned(),
                <#ty as #native_path::OpenApiSchema>::openapi_schema(),
            ));
        }
    });

    let openapi_response = route.openapi.response_ty.as_ref().map(|ty| {
        quote! {
            operation.response_schema_name = ::core::option::Option::Some(
                <#ty as #native_path::OpenApiSchema>::schema_name().to_owned()
            );
            operation.component_schemas.push((
                <#ty as #native_path::OpenApiSchema>::schema_name().to_owned(),
                <#ty as #native_path::OpenApiSchema>::openapi_schema(),
            ));
        }
    });

    let mut_op_token = if !route.param_types.is_empty()
        || !route.headers.is_empty()
        || route.openapi.request_ty.is_some()
        || route.openapi.response_ty.is_some()
    {
        quote! { mut }
    } else {
        quote! {}
    };

    quote! {
        {
            let #mut_op_token operation = #native_path::OperationMeta {
                operation_id: #op_id.to_owned(),
                summary: #summary_expr,
                status_code: #status_code,
                ..::core::default::Default::default()
            };
            #(#openapi_param_calls)*
            #(#openapi_headers)*
            #openapi_request
            #openapi_response

            let controller = ::std::sync::Arc::clone(&self_arc);
            #native_path::RouteSpec {
                method: #http_method_expr,
                path: #route_path.to_owned(),
                edge: #native_path::RouteEdgePolicy {
                    auth: #auth_expr,
                    rate_limit: #rate_limit_expr,
                    cache_ttl_ms: #cache_expr,
                    compression: #compression_expr,
                },
                openapi: operation,
                handler: #native_path::RouteHandler::new(move |#req_ident: #native_path::HttpRequest| {
                    let controller = ::std::sync::Arc::clone(&controller);
                    ::std::boxed::Box::pin(async move {
                        #(#extractions)*
                        let result = #call_expr;
                        #response_expr
                    })
                }),
            }
        }
    }
}

fn expand_openapi_schema(input: &ItemStruct) -> syn::Result<TokenStream2> {
    let ident = &input.ident;
    let schema_name = ident.to_string();
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    let Fields::Named(named) = &input.fields else {
        return Err(syn::Error::new(
            Span::call_site(),
            "#[derive(OpenApiSchema)] only supports structs with named fields",
        ));
    };

    let mut prop_entries = Vec::new();
    let mut required_entries = Vec::new();

    for field in &named.named {
        let Some(field_ident) = &field.ident else {
            continue;
        };
        let field_name = field_ident.to_string();
        let (is_optional, inner_ty) = unwrap_option_type(&field.ty);
        let schema_expr = type_to_openapi_schema(inner_ty);
        prop_entries.push(quote! {
            properties.insert(#field_name.to_owned(), #schema_expr);
        });
        if !is_optional {
            required_entries.push(quote! {
                required.push(::nestjx_native::serde_json::Value::String(#field_name.to_owned()));
            });
        }
    }

    let mut_props = if prop_entries.is_empty() {
        quote! {}
    } else {
        quote! { mut }
    };
    let mut_req = if required_entries.is_empty() {
        quote! {}
    } else {
        quote! { mut }
    };

    Ok(quote! {
        impl #impl_generics ::nestjx_native::OpenApiSchema for #ident #ty_generics #where_clause {
            fn schema_name() -> &'static str {
                #schema_name
            }

            fn openapi_schema() -> ::nestjx_native::serde_json::Value {
                let #mut_props properties = ::nestjx_native::serde_json::Map::new();
                #(#prop_entries)*
                let #mut_req required = ::std::vec::Vec::new();
                #(#required_entries)*
                let mut obj = ::nestjx_native::serde_json::Map::new();
                obj.insert(
                    "type".to_owned(),
                    ::nestjx_native::serde_json::Value::String("object".to_owned()),
                );
                obj.insert(
                    "properties".to_owned(),
                    ::nestjx_native::serde_json::Value::Object(properties),
                );
                if !required.is_empty() {
                    obj.insert(
                        "required".to_owned(),
                        ::nestjx_native::serde_json::Value::Array(required),
                    );
                }
                ::nestjx_native::serde_json::Value::Object(obj)
            }
        }
    })
}

fn unwrap_option_type(ty: &Type) -> (bool, &Type) {
    if let Type::Path(tp) = ty
        && tp.qself.is_none()
        && let Some(last) = tp.path.segments.last()
        && last.ident == "Option"
        && let PathArguments::AngleBracketed(args) = &last.arguments
        && args.args.len() == 1
        && let Some(GenericArgument::Type(inner)) = args.args.first()
    {
        return (true, inner);
    }
    (false, ty)
}

fn type_to_openapi_schema(ty: &Type) -> TokenStream2 {
    if let Type::Path(tp) = ty
        && tp.qself.is_none()
        && let Some(last) = tp.path.segments.last()
    {
        let name = last.ident.to_string();
        match name.as_str() {
            "String" | "str" => {
                return quote! { ::nestjx_native::serde_json::json!({ "type": "string" }) };
            }
            "u8" | "u16" | "u32" | "u64" | "u128" | "usize" | "i8" | "i16" | "i32" | "i64"
            | "i128" | "isize" => {
                return quote! { ::nestjx_native::serde_json::json!({ "type": "integer" }) };
            }
            "f32" | "f64" => {
                return quote! { ::nestjx_native::serde_json::json!({ "type": "number" }) };
            }
            "bool" => {
                return quote! { ::nestjx_native::serde_json::json!({ "type": "boolean" }) };
            }
            "Vec" => {
                if let PathArguments::AngleBracketed(args) = &last.arguments
                    && let Some(GenericArgument::Type(inner)) = args.args.first()
                {
                    let inner_schema = type_to_openapi_schema(inner);
                    return quote! {
                        ::nestjx_native::serde_json::json!({
                            "type": "array",
                            "items": #inner_schema
                        })
                    };
                }
            }
            _ => {}
        }
    }
    quote! { ::nestjx_native::serde_json::json!({ "type": "object" }) }
}
