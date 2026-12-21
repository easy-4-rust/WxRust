//! 原版 Reqwest 上传头名捕获。
mod upload_modules;

use proc_macro::TokenStream;
use proc_macro2::{Ident, Span};
use quote::{format_ident, quote};
use std::collections::HashMap;
use syn::visit_mut::{self, VisitMut};
use syn::{Block, Expr, ExprClosure, Item, Pat, Stmt, parse_macro_input, parse_quote};

/// 自动发现调用文件旁 uploads 目录的模块，返回保留原始头名的私有模块定义。
/// 可传包内相对目录字符串。仅选择可信源码目录，且不要重复声明其中的模块。
#[proc_macro]
pub fn auto_upload_modules(input: TokenStream) -> TokenStream {
    upload_modules::discover(input.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// 集中声明上传模块，返回保留自定义头名的模块定义。仅加载声明指向的包内 Rust 文件。
/// 从 crate 根文件传入一个或多个 mod 声明，其子模块无需逐个添加属性。
#[proc_macro]
pub fn upload_modules(input: TokenStream) -> TokenStream {
    upload_modules::expand(input.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// 解析编译器已启用的模块并返回其内容。由上传模块宏自动生成。
#[proc_macro_attribute]
#[doc(hidden)]
pub fn __load_upload_module(args: TokenStream, input: TokenStream) -> TokenStream {
    let module = parse_macro_input!(input as syn::ItemMod);
    upload_modules::load(args.into(), module)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// 标注构造头名及写入头表的函数、impl 或共同的内联模块。无需属性参数。
///
/// 支持直接操作 headers_mut() 或其局部借用的 insert、append、try_insert、
/// try_append 和 retain。支持跨函数传递、克隆通过 HeaderName::from_bytes、
/// HeaderName::from_str 或 parse::<HeaderName>() 创建的自定义键。
/// 构造点未标注、名称存储不可区分或记录已淘汰时，沿用原有回退。
#[proc_macro_attribute]
pub fn preserve_upload_headers(args: TokenStream, item: TokenStream) -> TokenStream {
    if !args.is_empty() {
        return syn::Error::new(Span::call_site(), "该属性不接受参数")
            .to_compile_error()
            .into();
    }
    let mut item = parse_macro_input!(item as Item);
    if !instrument_item(&mut item) {
        return syn::Error::new_spanned(item, "请标注函数、impl 或包含函数定义的内联模块")
            .to_compile_error()
            .into();
    }
    quote!(#item).into()
}

// 已显式标注的子项由自身属性展开，避免再次处理。
fn annotated(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path()
            .segments
            .last()
            .is_some_and(|s| s.ident == "preserve_upload_headers")
    })
}

fn instrument_item(item: &mut Item) -> bool {
    match item {
        Item::Fn(f) if !annotated(&f.attrs) => instrument(&mut f.sig, &mut f.block),
        Item::Impl(block) if !annotated(&block.attrs) => {
            for member in &mut block.items {
                if let syn::ImplItem::Fn(method) = member
                    && !annotated(&method.attrs)
                {
                    instrument(&mut method.sig, &mut method.block);
                }
            }
        }
        Item::Mod(module) if !annotated(&module.attrs) => {
            let Some((_, items)) = &mut module.content else {
                return false;
            };
            for child in items {
                instrument_item(child);
            }
        }
        _ => return false,
    }
    true
}

fn instrument(sig: &mut syn::Signature, block: &mut Block) {
    let mut capture = Capture::default();
    for input in &mut sig.inputs {
        if let syn::FnArg::Typed(arg) = input {
            capture.argument(&mut arg.pat, Some(&arg.ty));
        }
    }
    // 先保留原有局部字节关联，再处理可能流向其他函数的构造表达式。
    capture.visit_block_mut(block);
    Constructors.visit_block_mut(block);
}

/// 关联原生构造结果与原名。对应 Java: BasicHeader#getName。
struct Constructors;

impl VisitMut for Constructors {
    fn visit_item_mut(&mut self, _: &mut Item) {
        // 嵌套声明已在第一遍用独立作用域展开。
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
                if !parts.next().is_some_and(|s| s.ident == "HeaderName") {
                    return;
                }
                let parser = if method.ident == "from_bytes" {
                    quote!(parse_bytes)
                } else if method.ident == "from_str" {
                    quote!(parse_text)
                } else {
                    return;
                };
                let attrs = &call.attrs;
                let input = &call.args[0];
                *expr = parse_quote!(#(#attrs)* #capture::#parser(#input, #path));
            }
            Expr::MethodCall(call) if call.method == "parse" && call.args.is_empty() => {
                let Some(args) = &call.turbofish else { return };
                let Some(syn::GenericArgument::Type(syn::Type::Path(ty))) = args.args.first()
                else {
                    return;
                };
                if ty
                    .path
                    .segments
                    .last()
                    .is_some_and(|s| s.ident == "HeaderName")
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

/// 仅在标注函数内跟踪局部借用和原始字节。对应 Java: HttpRequest#setHeader / addHeader。
#[derive(Clone, Default)]
struct Capture {
    requests: Vec<Ident>,
    maps: Vec<Ident>,
    originals: HashMap<Ident, Ident>,
}

fn binding(pat: &Pat) -> Option<&syn::PatIdent> {
    match pat {
        Pat::Ident(name) => Some(name),
        Pat::Type(pat) => binding(&pat.pat),
        _ => None,
    }
}

fn variable(expr: &Expr) -> Option<&Ident> {
    match expr {
        Expr::Path(path) => path.path.get_ident(),
        Expr::Reference(reference) => variable(&reference.expr),
        Expr::Paren(paren) => variable(&paren.expr),
        _ => None,
    }
}

// 保持原生解析及其错误处理。仅在构造发生的位置取一次输入字节。
fn from_bytes(expr: &mut Expr) -> Option<&mut Expr> {
    let inner = match expr {
        Expr::Try(t) => &mut t.expr,
        Expr::MethodCall(m) if m.method == "unwrap" || m.method == "expect" => &mut m.receiver,
        _ => return None,
    };
    let Expr::Call(call) = inner.as_mut() else {
        return None;
    };
    let Expr::Path(path) = call.func.as_ref() else {
        return None;
    };
    let mut parts = path.path.segments.iter().rev();
    if parts.next()?.ident == "from_bytes" && parts.next()?.ident == "HeaderName" {
        call.args.first_mut()
    } else {
        None
    }
}

impl Capture {
    fn is_map(&self, expr: &Expr) -> bool {
        matches!(expr, Expr::MethodCall(call) if call.method == "headers_mut"
            && call.args.is_empty()
            && variable(&call.receiver).is_some_and(|name| self.requests.contains(name)))
            || variable(expr).is_some_and(|name| self.maps.contains(name))
    }

    // 只处理请求参数上的 headers_mut，避免误改同名的业务方法。
    fn argument(&mut self, pat: &mut Pat, ty: Option<&syn::Type>) {
        self.visit_pat_mut(pat);
        let Some(arg) = binding(pat).map(|arg| arg.ident.clone()) else {
            return;
        };
        let ty = match pat {
            Pat::Type(typed) => Some(typed.ty.as_ref()),
            _ => ty,
        };
        let mutable_ref = matches!(ty, Some(syn::Type::Reference(r)) if r.mutability.is_some());
        let ty = match ty {
            Some(syn::Type::Reference(r)) => Some(r.elem.as_ref()),
            _ => ty,
        };
        match ty {
            None | Some(syn::Type::Infer(_)) => self.requests.push(arg),
            Some(syn::Type::Path(path)) => {
                if let Some(last) = path.path.segments.last() {
                    if last.ident == "Request" {
                        self.requests.push(arg);
                    } else if mutable_ref && last.ident == "HeaderMap" {
                        self.maps.push(arg);
                    }
                }
            }
            _ => {}
        }
    }

    fn shadow(&mut self, name: &Ident) {
        self.requests.retain(|request| request != name);
        self.maps.retain(|map| map != name);
        self.originals.remove(name);
    }

    fn local(&mut self, local: &mut syn::Local, out: &mut Vec<Stmt>) {
        let is_map = local
            .init
            .as_ref()
            .is_some_and(|init| self.is_map(&init.expr));
        self.visit_pat_mut(&mut local.pat);
        let Some(binding) = binding(&local.pat) else {
            return;
        };
        let name = &binding.ident;
        if is_map {
            self.maps.push(name.clone());
        } else if binding.mutability.is_none()
            && local.attrs.is_empty()
            && let Some(init) = &mut local.init
            && let Some(bytes) = from_bytes(&mut init.expr)
        {
            let raw = format_ident!("__wxrust_raw_{}", name, span = Span::mixed_site());
            out.push(parse_quote!(let #raw;));
            *bytes = parse_quote!({ #raw = <[u8]>::to_vec(#bytes); &#raw });
            self.originals.insert(name.clone(), raw);
        }
    }

    fn rewrite(&self, call: &syn::ExprMethodCall) -> Option<Expr> {
        let map = &call.receiver;
        if !self.is_map(map) || call.turbofish.is_some() {
            return None;
        }
        let attrs = &call.attrs;
        let method = &call.method;
        let capture = quote!(::wx_rust_miniapp::__UploadHeaderCapture);
        if method == "retain" && call.args.len() == 1 {
            let keep = call.args.first()?;
            // retain 由下游自身的 http 版本解析，旧版仅使用 insert 时仍可编译。
            return Some(
                parse_quote!(#(#attrs)* #capture::retain(#map, #keep, |m, f| m.retain(f))),
            );
        }
        if call.args.len() != 2 {
            return None;
        }
        let append = match method.to_string().as_str() {
            "insert" | "try_insert" => false,
            "append" | "try_append" => true,
            _ => return None,
        };
        let mut key = call.args.first()?.clone();
        let value = call.args.get(1)?;
        let mut setup = quote!();
        let source = match &key {
            Expr::MethodCall(m) if m.method == "clone" && m.args.is_empty() => {
                variable(&m.receiver)
            }
            _ => variable(&key),
        }
        .and_then(|name| self.originals.get(name));
        let raw = if let Some(bytes) = from_bytes(&mut key) {
            let var = Ident::new("__wxrust_inline", Span::mixed_site());
            setup = quote!(let #var;);
            *bytes = parse_quote!({ #var = <[u8]>::to_vec(#bytes); &#var });
            quote!(::core::option::Option::Some(#var.as_slice()))
        } else if let Some(var) = source {
            quote!(::core::option::Option::Some(#var.as_slice()))
        } else {
            quote!(::core::option::Option::None)
        };
        let ok = if method == "try_insert" || method == "try_append" {
            quote!(result.is_ok())
        } else {
            quote!(true)
        };
        Some(parse_quote!(#(#attrs)* {
            #setup
            #capture::write(#map, (#key, #raw), #value, #append, |m, k, v| {
                let result = m.#method(k, v);
                (#ok, result)
            })
        }))
    }
}

impl VisitMut for Capture {
    fn visit_block_mut(&mut self, block: &mut Block) {
        let mut scope = self.clone();
        for mut stmt in std::mem::take(&mut block.stmts) {
            match &mut stmt {
                Stmt::Local(local) => {
                    // 初始化表达式仍可引用同名的外层变量。
                    if let Some(init) = &mut local.init {
                        scope.visit_local_init_mut(init);
                    }
                    scope.local(local, &mut block.stmts);
                }
                Stmt::Item(item) => {
                    // 局部工厂沿用外层属性，但使用独立的参数和局部变量表。
                    instrument_item(item);
                }
                _ => scope.visit_stmt_mut(&mut stmt),
            }
            block.stmts.push(stmt);
        }
    }

    fn visit_expr_closure_mut(&mut self, closure: &mut ExprClosure) {
        let mut scope = self.clone();
        for input in &mut closure.inputs {
            scope.argument(input, None);
        }
        scope.visit_expr_mut(&mut closure.body);
    }

    fn visit_pat_ident_mut(&mut self, pat: &mut syn::PatIdent) {
        self.shadow(&pat.ident);
        visit_mut::visit_pat_ident_mut(self, pat);
    }

    fn visit_arm_mut(&mut self, arm: &mut syn::Arm) {
        visit_mut::visit_arm_mut(&mut self.clone(), arm);
    }

    fn visit_expr_for_loop_mut(&mut self, expr: &mut syn::ExprForLoop) {
        self.visit_expr_mut(&mut expr.expr);
        let mut scope = self.clone();
        scope.visit_pat_mut(&mut expr.pat);
        scope.visit_block_mut(&mut expr.body);
    }

    fn visit_expr_let_mut(&mut self, expr: &mut syn::ExprLet) {
        self.visit_expr_mut(&mut expr.expr);
        self.visit_pat_mut(&mut expr.pat);
    }

    fn visit_expr_if_mut(&mut self, expr: &mut syn::ExprIf) {
        let mut scope = self.clone();
        scope.visit_expr_mut(&mut expr.cond);
        scope.visit_block_mut(&mut expr.then_branch);
        if let Some((_, branch)) = &mut expr.else_branch {
            self.visit_expr_mut(branch);
        }
    }

    fn visit_expr_while_mut(&mut self, expr: &mut syn::ExprWhile) {
        visit_mut::visit_expr_while_mut(&mut self.clone(), expr);
    }

    fn visit_expr_mut(&mut self, expr: &mut Expr) {
        visit_mut::visit_expr_mut(self, expr);
        if let Expr::MethodCall(call) = expr
            && let Some(replacement) = self.rewrite(call)
        {
            *expr = replacement;
        }
    }
}
