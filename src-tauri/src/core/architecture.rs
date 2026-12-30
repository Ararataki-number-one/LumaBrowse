//! Source-level boundaries. Production lints also run on expanded macros in Clippy.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use syn::{
    Attribute, UseTree,
    visit::{self, Visit},
};

type Graph = BTreeMap<String, BTreeSet<String>>;

fn test_only(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("cfg") && a.parse_args::<syn::Ident>().is_ok_and(|i| i == "test")
    })
}

#[derive(Default)]
struct Scan {
    paths: Vec<Vec<String>>,
    unchecked: Vec<String>,
    tests: Vec<String>,
    methods: BTreeSet<String>,
}
impl Scan {
    fn import(&mut self, mut path: Vec<String>, tree: &UseTree) {
        match tree {
            UseTree::Path(p) => {
                path.push(p.ident.to_string());
                self.import(path, &p.tree);
            }
            UseTree::Group(g) => {
                for t in &g.items {
                    self.import(path.clone(), t)
                }
            }
            _ => {
                match tree {
                    UseTree::Name(n) => path.push(n.ident.to_string()),
                    UseTree::Rename(n) => path.push(n.ident.to_string()),
                    _ => {}
                }
                self.paths.push(path);
            }
        }
    }
}
impl<'a> Visit<'a> for Scan {
    fn visit_visibility(&mut self, _: &'a syn::Visibility) {}
    fn visit_item_mod(&mut self, m: &'a syn::ItemMod) {
        if test_only(&m.attrs) {
            self.tests.push(m.ident.to_string());
        } else {
            visit::visit_item_mod(self, m)
        }
    }
    fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
        if !test_only(&f.attrs) {
            visit::visit_item_fn(self, f)
        }
    }
    fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
        if !test_only(&f.attrs) {
            visit::visit_impl_item_fn(self, f)
        }
    }
    fn visit_item_use(&mut self, u: &'a syn::ItemUse) {
        if !test_only(&u.attrs) {
            self.import(vec![], &u.tree);
        }
    }
    fn visit_path(&mut self, p: &'a syn::Path) {
        if let Some(s) = p.segments.first()
            && matches!(s.ident.to_string().as_str(), "super" | "crate" | "self")
        {
            self.paths
                .push(p.segments.iter().map(|s| s.ident.to_string()).collect());
        }
        visit::visit_path(self, p);
    }
    fn visit_expr_method_call(&mut self, c: &'a syn::ExprMethodCall) {
        if c.method == "unwrap" || c.method == "expect" {
            self.unchecked.push(c.method.to_string());
        }
        visit::visit_expr_method_call(self, c);
    }
    fn visit_pat(&mut self, pat: &'a syn::Pat) {
        let syn::Pat::Lit(l) = pat else {
            return visit::visit_pat(self, pat);
        };
        if let syn::Lit::Str(v) = &l.lit
            && v.value().contains('.')
        {
            self.methods.insert(v.value());
        }
    }
}
fn collect(dir: &Path, sources: &mut BTreeMap<String, Scan>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(&path, sources)
        } else if path.extension().is_some_and(|x| x == "rs") {
            let raw = fs::read_to_string(&path).unwrap();
            let file = syn::parse_file(&raw).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let mut scan = Scan::default();
            scan.visit_file(&file);
            let id = path
                .with_extension("")
                .to_string_lossy()
                .replace(['\\', '/'], "::");
            let name = id.strip_suffix("::mod").unwrap_or(&id);
            assert!(sources.insert(name.into(), scan).is_none());
        }
    }
}
fn production() -> BTreeMap<String, Scan> {
    let mut files = BTreeMap::new();
    collect(Path::new("src"), &mut files);
    collect(Path::new("examples"), &mut files);
    let mut build = Scan::default();
    build.visit_file(&syn::parse_file(&fs::read_to_string("build.rs").unwrap()).unwrap());
    files.insert("build".into(), build);
    let ignored: Vec<_> = files
        .iter()
        .flat_map(|(k, v)| v.tests.iter().map(move |n| format!("{k}::{n}")))
        .collect();
    files.retain(|k, _| {
        !ignored
            .iter()
            .any(|p| k == p || k.starts_with(&format!("{p}::")))
    });
    files
}
#[test]
fn production_core_has_no_unwrap() {
    for (name, scan) in production() {
        assert!(scan.unchecked.is_empty(), "{name}: {:?}", scan.unchecked);
    }
}
fn resolve(module: &str, parts: &[String], files: &BTreeMap<String, Scan>) -> Option<String> {
    let mut current = module.to_string();
    for p in parts {
        match p.as_str() {
            "crate" => current = "src".into(),
            "self" => {}
            "super" => current.truncate(current.rfind("::")?),
            _ => {
                let next = format!("{current}::{p}");
                if !files.contains_key(&next) {
                    break;
                }
                current = next;
            }
        }
    }
    (current != module && files.contains_key(&current)).then_some(current)
}
fn visit_module<'a>(
    name: &'a str,
    graph: &'a Graph,
    stack: &mut Vec<&'a str>,
    done: &mut BTreeSet<&'a str>,
) {
    if done.contains(name) {
        return;
    }
    assert!(
        !stack.contains(&name),
        "dependency cycle: {} -> {name}",
        stack.join(" -> ")
    );
    stack.push(name);
    for child in &graph[name] {
        visit_module(child, graph, stack, done)
    }
    stack.pop();
    done.insert(name);
}
#[test]
fn module_dependencies_are_acyclic() {
    let files = production();
    let mut graph = Graph::new();
    for (name, scan) in &files {
        let edges = graph.entry(name.clone()).or_default();
        for path in &scan.paths {
            if let Some(target) = resolve(name, path, &files) {
                edges.insert(target);
            }
        }
    }
    for name in [
        "core::limits",
        "core::clock",
        "core::validation",
        "network::target_policy",
        "network::geo_policy",
        "browser::dashboard_url",
    ] {
        let key = format!("src::{name}");
        for dep in &graph[&key] {
            assert!(
                matches!(dep.as_str(), "src::core" | "src::network::address"),
                "{key} depends on {dep}"
            );
        }
        for path in &files[&key].paths {
            assert!(
                !path
                    .iter()
                    .any(|p| matches!(p.as_str(), "AppState" | "tauri" | "rpc" | "commands"))
            );
        }
    }
    for (name, edges) in &graph {
        if name.contains("::ai_quota::") {
            assert!(!edges.iter().any(|e| e.contains("::rpc")));
        }
        if name.contains("::proxy_bridge::http_") || name.ends_with("::socks5") {
            assert!(
                !edges
                    .iter()
                    .any(|e| e.contains("dashboard") || e.contains("::model"))
            );
        }
    }
    let mut done = BTreeSet::new();
    for name in graph.keys() {
        visit_module(name, &graph, &mut vec![], &mut done)
    }
    eprintln!(
        "{} modules, {} dependency edges",
        done.len(),
        graph.values().map(BTreeSet::len).sum::<usize>()
    );
    assert!(graph.len() > 100);
    let expected = "pc.control companion.apollo_info ai.quota_status ai.switch_account rollcall.get_status rollcall.sync_config rollcall.trigger env.list env.pull env.push env.handoff_acquire vault.sync download.submit download.status file.offer workbench.sync inbox.send tabs.list";
    assert_eq!(
        files["src::sync::rpc::router"].methods,
        expected.split_whitespace().map(str::to_owned).collect()
    );
}
