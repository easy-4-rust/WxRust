use proc_macro2::{Ident, Span};
use quote::quote;
use syn::visit_mut::{self, VisitMut};
use syn::{Expr, Item, Pat, Type, parse_quote};

/// 关联原生构造结果与原名。对应 Java: BasicHeader#getName。
pub(super) struct Constructors;

// 避免拦截其他库中同名类型的转换。
fn header_path(path: &syn::Path, suffix: usize) -> bool {
    let mut parts = path.segments.iter().rev().skip(suffix);
    if !parts.next().is_some_and(|s| s.ident == "HeaderName") {
        return false;
    }
    match (parts.next(), parts.next(), parts.next()) {
        (None, None, None) => true,
        (Some(module), None, None) => module.ident == "header" || module.ident == "http",
        (Some(module), Some(krate), None) => {
            module.ident == "header" && (krate.ident == "reqwest" || krate.ident == "http")
        }
        _ => false,
    }
}

fn header_type(ty: &Type) -> bool {
    matches!(ty, Type::Path(path) if path.qself.is_none() && header_path(&path.path, 0))
}

// 在同一个表达式内借用再移动，确保临时字符串存活到转换结束，输入只求值一次。
fn conversion(input: &Expr, parser: impl FnOnce(&Ident) -> Expr) -> Expr {
    let value = Ident::new("__wxrust_input", Span::mixed_site());
    let parse = parser(&value);
    parse_quote!({
        use ::wx_rust_miniapp::__UploadHeaderSource as _;
        match (#input,) {
            #value => ::wx_rust_miniapp::__UploadHeaderCapture::converted(
                (&#value).__wxrust_header_bytes(),
                #parse,
            )
        }
    })
}

impl VisitMut for Constructors {
    fn visit_item_mut(&mut self, _: &mut Item) {
        // 嵌套声明已在第一遍用独立作用域展开。
    }

    fn visit_local_mut(&mut self, local: &mut syn::Local) {
        visit_mut::visit_local_mut(self, local);
        let Pat::Type(binding) = &local.pat else {
            return;
        };
        if !header_type(&binding.ty) {
            return;
        }
        let Some(init) = &mut local.init else { return };
        // 只处理结果直接交给明确类型绑定的转换，不推断其他 parse 和 try_into 的目标。
        let expr = match init.expr.as_mut() {
            Expr::Try(t) => &mut *t.expr,
            Expr::MethodCall(m) if m.method == "unwrap" || m.method == "expect" => &mut *m.receiver,
            _ => return,
        };
        let Expr::MethodCall(call) = expr else { return };
        if !call.args.is_empty() || call.turbofish.is_some() {
            return;
        }
        let receiver = &call.receiver;
        let attrs = &call.attrs;
        if call.method == "parse" {
            // 局部变量只借用取样，保留 String 的可用性及同名自定义方法的接收方式。
            // 复杂的字段、解引用和索引可能带有副作用，不重复访问也不移出其内容。
            let temporary = matches!(
                receiver.as_ref(),
                Expr::Lit(_) | Expr::Call(_) | Expr::MethodCall(_)
            ) || matches!(receiver.as_ref(), Expr::Macro(m) if m.mac.path.is_ident("format"));
            match receiver.as_ref() {
                Expr::Path(p) if p.path.get_ident().is_some() => {
                    *expr = parse_quote!(#(#attrs)* {
                        use ::wx_rust_miniapp::__UploadHeaderSource as _;
                        ::wx_rust_miniapp::__UploadHeaderCapture::converted(
                            (&(&#receiver,)).__wxrust_header_bytes(), #receiver.parse(),
                        )
                    });
                }
                _ if temporary => {
                    let converted = conversion(receiver, |value| parse_quote!(#value.0.parse()));
                    *expr = parse_quote!(#(#attrs)* #converted);
                }
                _ => {}
            }
        } else if call.method == "try_into" {
            let converted = conversion(receiver, |value| parse_quote!(#value.0.try_into()));
            *expr = parse_quote!(#(#attrs)* #converted);
        }
    }

    fn visit_expr_macro_mut(&mut self, call: &mut syn::ExprMacro) {
        // syn 默认不遍历宏参数。只处理 vec! 的表达式列表，其他宏及重复形式保持不动。
        if call.mac.path.is_ident("vec")
            && let Ok(mut items) = call.mac.parse_body_with(
                syn::punctuated::Punctuated::<Expr, syn::Token![,]>::parse_terminated,
            )
        {
            for item in &mut items {
                self.visit_expr_mut(item);
            }
            call.mac.tokens = quote!(#items);
        }
    }

    fn visit_expr_mut(&mut self, expr: &mut Expr) {
        visit_mut::visit_expr_mut(self, expr);
        let capture = quote!(::wx_rust_miniapp::__UploadHeaderCapture);
        match expr {
            Expr::Call(call) if call.args.len() == 1 => {
                let Expr::Path(path) = &*call.func else {
                    return;
                };
                let mut parts = path.path.segments.iter().rev();
                let Some(method) = parts.next() else { return };
                // 旧版显式解析入口也支持从其他模块重导出的 HeaderName。
                let legacy = (method.ident == "from_bytes" || method.ident == "from_str")
                    && parts.next().is_some_and(|s| s.ident == "HeaderName");
                let native = match &path.qself {
                    Some(q) => header_type(&q.ty),
                    None => header_path(&path.path, 1),
                };
                if !legacy && !native {
                    return;
                }
                let attrs = &call.attrs;
                let input = &call.args[0];
                if method.ident == "try_from" {
                    // 显式指定 TryFrom<T> 时，先按原生参数类型强转，例如 &[u8; N] 到 &[u8]。
                    let coerced;
                    let input = if let Some(trait_path) = parts.next()
                        && trait_path.ident == "TryFrom"
                        && let syn::PathArguments::AngleBracketed(args) = &trait_path.arguments
                        && let Some(syn::GenericArgument::Type(ty)) = args.args.first()
                    {
                        coerced = parse_quote!(::core::convert::identity::<#ty>(#input));
                        &coerced
                    } else {
                        input
                    };
                    let converted = conversion(input, |value| parse_quote!(#path(#value.0)));
                    *expr = parse_quote!(#(#attrs)* #converted);
                    return;
                }
                let parser = if method.ident == "from_bytes" || method.ident == "from_lowercase" {
                    quote!(parse_bytes)
                } else if method.ident == "from_str" {
                    quote!(parse_text)
                } else {
                    return;
                };
                *expr = parse_quote!(#(#attrs)* #capture::#parser(#input, #path));
            }
            Expr::MethodCall(call) if call.method == "parse" && call.args.is_empty() => {
                let Some(args) = &call.turbofish else { return };
                let Some(syn::GenericArgument::Type(ty)) = args.args.first() else {
                    return;
                };
                if matches!(ty, Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == "HeaderName"))
                {
                    let attrs = &call.attrs;
                    let input = &call.receiver;
                    *expr = parse_quote!(#(#attrs)* #capture::parse_text(&(#input), |s| s.parse::<#ty>()));
                }
            }
            _ => {}
        }
    }
}
