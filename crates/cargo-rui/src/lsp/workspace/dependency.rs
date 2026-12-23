//! Resolve a single explicit, direct path dependency. Never ask Cargo to run
//! metadata, follow transitive dependencies, or infer exports by filename.
use super::{MANIFEST_LIMIT, SOURCE_LIMIT, Workspace, module_name, read, regular_or_missing};
use crate::project::matches_workspace_patterns;
use std::path::{Component, Path, PathBuf};
use syn::{Item, UseTree, Visibility};

fn manifest(dir: &Path) -> Option<toml::Table> {
    let path = dir.join("Cargo.toml");
    regular_or_missing(&path)?.then_some(())?;
    toml::from_str(&read(&path, MANIFEST_LIMIT)?).ok()
}

// Only follow an explicit member to its nearest workspace, without looking
// above the editor root, traversing another package or expanding globs on disk.
fn inherited<'a>(
    root: &Path,
    package: &'a Path,
    config: &toml::Table,
    key: &str,
) -> Option<(&'a Path, toml::Table)> {
    if config.get("package")?.get("workspace").is_some() {
        return None;
    }
    let mut base = package;
    let parent;
    let workspace = if let Some(workspace) = config.get("workspace") {
        workspace
    } else {
        loop {
            if base == root {
                return None;
            }
            base = base.parent()?;
            if regular_or_missing(&base.join("Cargo.toml"))? {
                break;
            }
        }
        parent = manifest(base)?;
        let workspace = parent.get("workspace")?;
        let relative = package.strip_prefix(base).ok()?;
        if !matches_workspace_patterns(workspace.get("members")?, relative).ok()?
            || workspace
                .get("exclude")
                .is_some_and(|v| matches_workspace_patterns(v, relative).unwrap_or(true))
        {
            return None;
        }
        workspace
    };
    Some((
        base,
        workspace.get("dependencies")?.get(key)?.as_table()?.clone(),
    ))
}

impl Workspace {
    pub(super) fn dependency(
        &self,
        source: &Path,
        binding: &str,
        modules: &[String],
    ) -> Option<(PathBuf, Vec<String>)> {
        if !module_name(binding) {
            return None;
        }
        let root = self
            .roots
            .iter()
            .filter(|r| source.starts_with(r))
            .max_by_key(|r| r.as_os_str().len())?;
        let package = source.parent()?;
        let config = manifest(package)?;
        let mut candidates = config
            .get("dependencies")?
            .as_table()?
            .iter()
            .filter(|(name, _)| name.replace('-', "_") == binding);
        let (key, dep) = candidates.next()?;
        if candidates.next().is_some() {
            return None;
        }
        let dep = dep.as_table()?;
        let resolved;
        let (base, dep) = if dep.contains_key("workspace") {
            if !dep.get("workspace")?.as_bool()?
                || dep
                    .get("optional")
                    .is_some_and(|v| v.as_bool() != Some(false))
                || dep.keys().any(|k| {
                    !matches!(
                        k.as_str(),
                        "workspace" | "optional" | "features" | "default-features"
                    )
                })
            {
                return None;
            }
            resolved = inherited(root, package, &config, key)?;
            (resolved.0, &resolved.1)
        } else {
            (package, dep)
        };
        if ["workspace", "git", "registry"]
            .iter()
            .any(|field| dep.contains_key(*field))
            || dep
                .get("optional")
                .is_some_and(|v| v.as_bool() != Some(false))
        {
            return None;
        }
        let expected = match dep.get("package") {
            Some(name) => name.as_str()?,
            None => key,
        };
        let relative = dep.get("path")?.as_str()?;
        if relative.contains(['\\', ':', '\0']) {
            return None;
        }
        // `../kit` is common. Never lexically cancel a named directory with
        // `..`: the skipped component might be a symlink or package boundary.
        let mut dir = base.to_path_buf();
        let mut descending = false;
        for part in Path::new(relative).components() {
            match part {
                Component::CurDir => {}
                Component::ParentDir if !descending && dir != *root => {
                    dir.pop().then_some(())?;
                }
                Component::Normal(name) => {
                    if descending && regular_or_missing(&dir.join("Cargo.toml"))? {
                        return None;
                    }
                    descending = true;
                    dir.push(name);
                    if dir.components().count() > 62 || !super::metadata(&dir).ok()?.is_dir() {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        if dir == package || !dir.starts_with(root) {
            return None;
        }
        let target = manifest(&dir)?;
        let package = target.get("package")?.as_table()?;
        if package.get("name")?.as_str()? != expected
            || package
                .get("autolib")
                .is_some_and(|v| v.as_bool() != Some(true))
        {
            return None;
        }
        if let Some(lib) = target.get("lib") {
            let lib = lib.as_table()?;
            if lib.contains_key("path")
                || lib.contains_key("name")
                || lib.contains_key("proc-macro")
            {
                return None;
            }
        }
        let src = dir.join("src");
        if !super::metadata(&src).ok()?.is_dir() || regular_or_missing(&src.join("Cargo.toml"))? {
            return None;
        }
        let lib = src.join("lib.rs");
        regular_or_missing(&lib)?.then_some(())?;
        let file = syn::parse_file(&read(&lib, SOURCE_LIMIT)?).ok()?;
        Some((src, exported(&file, modules)?))
    }
}

fn components(item: &Item) -> bool {
    let Item::Macro(m) = item else { return false };
    let path = &m.mac.path;
    m.ident.is_none()
        && m.attrs.is_empty()
        && m.mac.tokens.is_empty()
        && path.leading_colon.is_none()
        && path.segments.len() == 2
        && path.segments[0].ident == "rui"
        && path.segments[1].ident == "components"
}

// The two supported library layouts are a root components! invocation or
// an inline module and explicit public exports (including grouped aliases).
fn exported(file: &syn::File, modules: &[String]) -> Option<Vec<String>> {
    let name = modules.first()?;
    if file
        .attrs
        .iter()
        .any(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
    {
        return None;
    }
    let mut direct = 0;
    let mut wrappers = Vec::new();
    let mut exports = Vec::new();
    for item in &file.items {
        if components(item) {
            direct += 1;
        }
        match item {
            Item::Mod(m) => {
                if m.ident == name {
                    return None;
                }
                if m.attrs.is_empty()
                    && let Some((_, items)) = &m.content
                    && items.len() == 1
                    && components(&items[0])
                {
                    wrappers.push(m.ident.to_string());
                }
            }
            Item::Use(u) if matches!(u.vis, Visibility::Public(_)) => {
                let old = exports.len();
                collect(&u.tree, name, &mut Vec::new(), &mut exports)?;
                if old != exports.len() && (u.leading_colon.is_some() || !u.attrs.is_empty()) {
                    return None;
                }
            }
            _ => {}
        }
    }
    if direct == 1 && wrappers.is_empty() && exports.is_empty() {
        return Some(modules.to_vec());
    }
    let [path] = exports.as_slice() else {
        return None;
    };
    let [wrapper] = wrappers.as_slice() else {
        return None;
    };
    if direct != 0 || path.first()? != wrapper {
        return None;
    }
    Some([&path[1..], &modules[1..]].concat())
}

fn collect(
    tree: &UseTree,
    name: &str,
    path: &mut Vec<String>,
    exports: &mut Vec<Vec<String>>,
) -> Option<()> {
    match tree {
        UseTree::Path(p) => {
            path.push(p.ident.to_string());
            collect(&p.tree, name, path, exports)?;
            path.pop();
        }
        UseTree::Group(g) => {
            for item in &g.items {
                collect(item, name, path, exports)?;
            }
        }
        UseTree::Glob(_) => return None,
        UseTree::Rename(r) if r.rename == name => {
            let mut target = path.clone();
            target.push(r.ident.to_string());
            exports.push(target);
        }
        UseTree::Name(n) if n.ident == name => {
            let mut target = path.clone();
            target.push(n.ident.to_string());
            exports.push(target);
        }
        _ => {}
    }
    Some(())
}
