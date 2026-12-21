//! 显式声明和可选的单目录发现共用同一个上传模块加载器。
mod discovery;
pub(super) use discovery::discover;
use proc_macro2::{Span, TokenStream};
use quote::quote;
use std::path::{Path, PathBuf};
use syn::ext::IdentExt;
use syn::parse::{ParseStream, Parser};
use syn::visit_mut::VisitMut;
use syn::{Attribute, Error, Item, ItemMod, LitStr, Result, Token, parse_quote};

fn manifest_dir() -> Result<PathBuf> {
    let manifest =
        std::env::var_os("CARGO_MANIFEST_DIR").ok_or_else(|| error("无法确定调用包目录"))?;
    Path::new(&manifest)
        .canonicalize()
        .map_err(|e| error(&e.to_string()))
}

fn call_site(root: &Path) -> Result<PathBuf> {
    let source = proc_macro::Span::call_site()
        .local_file()
        .ok_or_else(|| error("请从包内的 Rust 源文件调用上传模块宏"))?;
    let source = source.canonicalize().map_err(|e| error(&e.to_string()))?;
    Ok(relative(root, &source)?.to_owned())
}

pub(super) fn expand(input: TokenStream) -> Result<TokenStream> {
    let root = manifest_dir()?;
    let source = call_site(&root)?;
    let dir = source.parent().ok_or_else(|| error("无法确定模块目录"))?;
    let parse = |input: ParseStream<'_>| {
        let mut output = TokenStream::new();
        while !input.is_empty() {
            let module: ItemMod = input.parse()?;
            if module.content.is_some() {
                return Err(Error::new_spanned(
                    module,
                    "内联模块请使用 preserve_upload_headers 属性",
                ));
            }
            output.extend(defer(dir, dir, module)?);
        }
        Ok(output)
    };
    parse.parse2(input)
}

fn error(message: &str) -> Error {
    Error::new(Span::call_site(), message)
}

fn relative<'a>(root: &Path, file: &'a Path) -> Result<&'a Path> {
    file.strip_prefix(root)
        .map_err(|_| error("上传模块必须位于当前 Cargo 包内"))
}

fn utf8(path: &Path) -> Result<&str> {
    path.to_str().ok_or_else(|| error("模块路径必须是 UTF-8"))
}

fn defer(dir: &Path, parent: &Path, mut module: ItemMod) -> Result<TokenStream> {
    let dir = utf8(dir)?;
    let parent = utf8(parent)?;
    let (cfg, attrs): (Vec<_>, Vec<_>) = module
        .attrs
        .into_iter()
        .partition(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"));
    // 先生成空内联模块，rustc 求值条件后才会调用加载属性。
    module.attrs = attrs;
    module.semi = None;
    module.content = Some((syn::token::Brace::default(), Vec::new()));
    Ok(quote! {
        #(#cfg)*
        #[::wx_rust_miniapp::__load_upload_module(#dir, #parent)]
        #module
    })
}

fn path_attr(attrs: &mut Vec<Attribute>) -> Result<Option<PathBuf>> {
    let Some(index) = attrs.iter().position(|a| a.path().is_ident("path")) else {
        return Ok(None);
    };
    let attr = attrs.remove(index);
    if let syn::Meta::NameValue(meta) = &attr.meta
        && let syn::Expr::Lit(value) = &meta.value
        && let syn::Lit::Str(path) = &value.lit
    {
        return Ok(Some(PathBuf::from(path.value())));
    }
    Err(Error::new_spanned(attr, "模块路径必须是字符串字面量"))
}

fn resolve(
    root: &Path,
    dir: &Path,
    parent: &Path,
    module: &mut ItemMod,
) -> Result<(PathBuf, PathBuf)> {
    let name = module.ident.unraw().to_string();
    let child = dir.join(&name);
    let (file, next) = if let Some(path) = path_attr(&mut module.attrs)? {
        let file = parent.join(path);
        let next = file.parent().unwrap_or(parent).to_path_buf();
        (file, next)
    } else {
        let flat = dir.join(format!("{name}.rs"));
        let nested = child.join("mod.rs");
        match (root.join(&flat).is_file(), root.join(&nested).is_file()) {
            (true, false) => (flat, child),
            (false, true) => (nested, child),
            (true, true) => {
                return Err(Error::new(
                    module.ident.span(),
                    format!("模块 {name} 同时存在 {name}.rs 和 {name}/mod.rs"),
                ));
            }
            _ => {
                return Err(Error::new(
                    module.ident.span(),
                    format!("找不到上传模块 {name} 对应的 Rust 源文件"),
                ));
            }
        }
    };
    let absolute = root
        .join(&file)
        .canonicalize()
        .map_err(|e| Error::new(module.ident.span(), format!("无法定位模块 {name}，{e}")))?;
    let source = relative(root, &absolute)?;
    if !absolute.is_file() || source.extension().is_none_or(|ext| ext != "rs") {
        return Err(Error::new(
            module.ident.span(),
            "上传模块只允许包内的 .rs 文件",
        ));
    }
    Ok((source.to_path_buf(), next))
}

pub(super) fn load(args: TokenStream, mut module: ItemMod) -> Result<TokenStream> {
    let root = manifest_dir()?;
    let paths = |input: ParseStream<'_>| {
        let dir = input.parse::<LitStr>()?.value();
        input.parse::<Token![,]>()?;
        let parent = input.parse::<LitStr>()?.value();
        Ok((PathBuf::from(dir), PathBuf::from(parent)))
    };
    let (dir, parent) = paths.parse2(args)?;
    let (source, next) = resolve(&root, &dir, &parent, &mut module)?;
    let text = std::fs::read_to_string(root.join(&source)).map_err(|e| {
        Error::new(
            module.ident.span(),
            format!("读取模块 {} 失败，{e}", module.ident),
        )
    })?;
    let path = utf8(&source)?;
    let mut file = syn::parse_file(&text)
        .map_err(|e| Error::new(module.ident.span(), format!("解析模块 {path} 失败，{e}")))?;
    let parent = source.parent().unwrap_or(Path::new(""));
    // 重新解析后 span 指向宏调用点，直接的相对资源路径需以原模块为基准。
    RelativeIncludes(utf8(parent)?).visit_file_mut(&mut file);
    prepare_children(&mut file.items, &next, parent)?;
    for item in &mut file.items {
        crate::instrument_item(item);
    }
    // 将源文件交给 rustc 追踪，变更后 cargo build 自动重编译。无需生成文件。
    file.items.push(parse_quote! {
        const _: &str = ::core::include_str!(::core::concat!(::core::env!("CARGO_MANIFEST_DIR"), "/", #path));
    });
    module.attrs.extend(file.attrs);
    module.semi = None;
    module.content = Some((syn::token::Brace::default(), file.items));
    Ok(quote!(#module))
}

fn prepare_children(items: &mut [Item], dir: &Path, parent: &Path) -> Result<()> {
    for item in items {
        let Item::Mod(child) = item else { continue };
        if let Some((_, inner)) = &mut child.content {
            let name = path_attr(&mut child.attrs)?
                .unwrap_or_else(|| PathBuf::from(child.ident.unraw().to_string()));
            let subdir = dir.join(name);
            prepare_children(inner, &subdir, &subdir)?;
        } else {
            *item = syn::parse2(defer(dir, parent, child.clone())?)?;
        }
    }
    Ok(())
}

/// 将模块内直接使用的相对资源字面量定位到原文件目录。Rust 编译期专用。
struct RelativeIncludes<'a>(&'a str);

impl VisitMut for RelativeIncludes<'_> {
    fn visit_macro_mut(&mut self, mac: &mut syn::Macro) {
        let Some(last) = mac.path.segments.last() else {
            return;
        };
        if matches!(
            last.ident.to_string().as_str(),
            "include" | "include_str" | "include_bytes"
        ) && let Ok(path) = mac.parse_body::<LitStr>()
            && Path::new(&path.value()).is_relative()
        {
            let dir = self.0;
            mac.tokens =
                quote!(::core::concat!(::core::env!("CARGO_MANIFEST_DIR"), "/", #dir, "/", #path));
        }
    }
}
