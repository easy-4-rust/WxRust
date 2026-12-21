//! 仅检查指定目录的直接模块根。子模块由现有加载器根据源码声明解析。
use super::{call_site, defer, error, manifest_dir, relative, utf8};
use proc_macro2::TokenStream;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use syn::{Ident, LitStr, Result, parse_quote};

fn inspect(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            // Windows 目录联接和符号链接都可能将发现范围重定向到包外。
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
                if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                    return Err(error("上传模块发现不支持链接或目录联接"));
                }
            }
            if meta.is_symlink() {
                return Err(error("上传模块发现不支持链接"));
            }
            Ok(Some(meta))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(error(&format!("无法检查上传模块路径，{e}"))),
    }
}

fn directory(root: &Path, source: &Path, input: TokenStream) -> Result<PathBuf> {
    let selected = if input.is_empty() {
        "uploads".to_owned()
    } else {
        syn::parse2::<LitStr>(input)?.value()
    };
    if selected.is_empty() {
        return Err(error("请选择非空的上传模块目录"));
    }
    // 拆开后再 push 时，内部盘符也会被 Windows 重新解释为路径前缀。
    if selected.contains(':') {
        return Err(error("上传模块目录只允许包内相对路径，不能包含盘符"));
    }
    let mut dir = source
        .parent()
        .ok_or_else(|| error("无法确定模块目录"))?
        .to_owned();
    for part in Path::new(&selected).components() {
        match part {
            Component::CurDir => continue,
            Component::Normal(name) => dir.push(name),
            _ => return Err(error("上传模块目录只允许包内相对路径，不能包含 ..")),
        }
        if !inspect(&root.join(&dir))?.is_some_and(|m| m.is_dir()) {
            return Err(error(&format!(
                "找不到普通上传模块目录 {}，不支持链接",
                utf8(&dir)?
            )));
        }
    }
    let resolved = root
        .join(&dir)
        .canonicalize()
        .map_err(|e| error(&e.to_string()))?;
    Ok(relative(root, &resolved)?.to_owned())
}

fn module_name(path: &Path) -> Result<Option<String>> {
    let Some(file) = path.file_name().and_then(|s| s.to_str()) else {
        return Ok(None);
    };
    if file.starts_with('.') || matches!(file, "lib.rs" | "main.rs" | "mod.rs" | "build.rs") {
        return Ok(None);
    }
    let Some(meta) = inspect(path)? else {
        return Ok(None);
    };
    if meta.is_file() {
        return Ok(file.strip_suffix(".rs").map(str::to_owned));
    }
    if meta.is_dir() && inspect(&path.join("mod.rs"))?.is_some_and(|m| m.is_file()) {
        return Ok(Some(file.to_owned()));
    }
    Ok(None)
}

/// 从可选目录参数发现模块，返回按名称排序的延迟加载声明。仅用于 Rust 编译期。
pub(crate) fn discover(input: TokenStream) -> Result<TokenStream> {
    let root = manifest_dir()?;
    let source = call_site(&root)?;
    let dir = directory(&root, &source, input)?;
    let entries =
        fs::read_dir(root.join(&dir)).map_err(|e| error(&format!("读取上传模块目录失败，{e}")))?;
    let caller = root.join(source);
    let mut names = BTreeSet::new();
    for entry in entries {
        let path = entry.map_err(|e| error(&e.to_string()))?.path();
        if path != caller
            && let Some(name) = module_name(&path)?
        {
            names.insert(name);
        }
    }
    if names.is_empty() {
        return Err(error(
            "目录内没有可加载的上传模块，请提供 name.rs 或 name/mod.rs",
        ));
    }
    let mut output = TokenStream::new();
    for name in names {
        // 允许 type.rs 等关键字文件名，但拒绝多余的词法内容。
        let ident = syn::parse_str::<Ident>(&format!("r#{name}"))
            .ok()
            .filter(|id| id.to_string().strip_prefix("r#") == Some(&name))
            .ok_or_else(|| error(&format!("无效的上传模块名 {name}")))?;
        output.extend(defer(&dir, &dir, parse_quote!(mod #ident;))?);
    }
    Ok(output)
}
