use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

fn src_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// Returns the non-test portion of a Rust source file with line/block comments stripped.
fn production_code_without_comments(source: &str) -> String {
    let prod = source.split("\n#[cfg(test)]").next().unwrap_or(source);
    let mut out = String::with_capacity(prod.len());
    let bytes = prod.as_bytes();
    let mut i = 0;
    let mut block_depth = 0usize;
    let mut in_string = false;
    while i < bytes.len() {
        if block_depth > 0 {
            if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                block_depth += 1;
                i += 2;
            } else if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                block_depth -= 1;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if in_string {
            if bytes[i] == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if bytes[i] == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            block_depth = 1;
            i += 2;
            continue;
        }
        if bytes[i] == b'"' {
            in_string = true;
            i += 1;
            continue;
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

fn is_test_file(rel: &str) -> bool {
    rel == "tests.rs"
        || rel.starts_with("tests/")
        || rel.ends_with("/tests.rs")
        || rel.contains("/tests/")
        || rel.ends_with("_tests.rs")
        || rel.contains("_tests/")
}

fn top_level_module(rel: &str) -> Option<&str> {
    if rel == "lib.rs" || rel == "main.rs" || is_test_file(rel) {
        return None;
    }
    if let Some((first, _)) = rel.split_once('/') {
        Some(first)
    } else {
        rel.strip_suffix(".rs")
    }
}

fn extract_crate_refs(code: &str) -> BTreeSet<String> {
    let mut refs = BTreeSet::new();
    let needle = "crate::";
    let mut rest = code;
    while let Some(idx) = rest.find(needle) {
        let after = &rest[idx + needle.len()..];
        let trimmed = after.trim_start();
        if let Some(brace_rest) = trimmed.strip_prefix('{') {
            if let Some(close) = brace_rest.find('}') {
                for item in brace_rest[..close].split(',') {
                    let ident = item
                        .trim()
                        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                        .next()
                        .unwrap_or("");
                    if !ident.is_empty() && ident != "self" {
                        refs.insert(ident.to_owned());
                    }
                }
            }
        } else {
            let ident: String = trimmed
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !ident.is_empty() {
                refs.insert(ident);
            }
        }
        rest = after;
    }
    refs
}

fn largest_scc(graph: &BTreeMap<String, BTreeSet<String>>) -> Vec<String> {
    struct Tarjan<'a> {
        graph: &'a BTreeMap<String, BTreeSet<String>>,
        index: usize,
        indices: BTreeMap<String, usize>,
        lowlink: BTreeMap<String, usize>,
        stack: Vec<String>,
        on_stack: BTreeSet<String>,
        sccs: Vec<Vec<String>>,
    }

    impl<'a> Tarjan<'a> {
        fn strongconnect(&mut self, v: &str) {
            let v_idx = self.index;
            self.index += 1;
            self.indices.insert(v.to_owned(), v_idx);
            self.lowlink.insert(v.to_owned(), v_idx);
            self.stack.push(v.to_owned());
            self.on_stack.insert(v.to_owned());

            if let Some(neighbors) = self.graph.get(v) {
                for w in neighbors {
                    if !self.indices.contains_key(w) {
                        self.strongconnect(w);
                        let low_w = self.lowlink[w];
                        let low_v = self.lowlink.get_mut(v).unwrap();
                        if low_w < *low_v {
                            *low_v = low_w;
                        }
                    } else if self.on_stack.contains(w) {
                        let idx_w = self.indices[w];
                        let low_v = self.lowlink.get_mut(v).unwrap();
                        if idx_w < *low_v {
                            *low_v = idx_w;
                        }
                    }
                }
            }

            if self.lowlink[v] == self.indices[v] {
                let mut component = Vec::new();
                while let Some(w) = self.stack.pop() {
                    self.on_stack.remove(&w);
                    let done = w == v;
                    component.push(w);
                    if done {
                        break;
                    }
                }
                component.sort();
                self.sccs.push(component);
            }
        }
    }

    let mut tarjan = Tarjan {
        graph,
        index: 0,
        indices: BTreeMap::new(),
        lowlink: BTreeMap::new(),
        stack: Vec::new(),
        on_stack: BTreeSet::new(),
        sccs: Vec::new(),
    };

    for node in graph.keys() {
        if !tarjan.indices.contains_key(node) {
            tarjan.strongconnect(node);
        }
    }

    tarjan
        .sccs
        .into_iter()
        .max_by_key(Vec::len)
        .unwrap_or_default()
}

#[test]
fn module_boundaries_and_scc_stay_within_architecture_limits() {
    let root = src_root();
    let mut files = Vec::new();
    collect_rs_files(&root, &mut files);
    files.sort();

    let mut modules = BTreeSet::new();
    let mut graph: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut server_violations = Vec::new();
    let mut vision_violations = Vec::new();
    let mut runtime_violations = Vec::new();
    let mut app_ops_violations = Vec::new();
    let mut glossary_violations = Vec::new();
    let mut foundation_violations = Vec::new();

    const FOUNDATION_ALLOWED_DEPS: &[(&str, &[&str])] = &[
        ("config", &["language_tags", "providers"]),
        ("models", &["config"]),
        ("db", &["config", "error", "models"]),
        ("providers", &[]),
        ("domain_events", &["models"]),
        ("work_priority", &[]),
        ("vrchat_process", &["procfs"]),
        ("platform_capabilities", &[]),
        ("language_tags", &[]),
    ];

    for path in &files {
        let rel = path
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if is_test_file(&rel) {
            continue;
        }
        let Some(module) = top_level_module(&rel) else {
            continue;
        };
        modules.insert(module.to_owned());
        let source = fs::read_to_string(path).unwrap();
        let code = production_code_without_comments(&source);
        let refs = extract_crate_refs(&code);

        if module != "server" && module != "startup" && refs.contains("server") {
            server_violations.push(rel.clone());
        }
        if (module == "audio" || module == "asr") && refs.contains("vision") {
            vision_violations.push(rel.clone());
        }
        if module == "runtime"
            && (refs.contains("mcp") || refs.contains("server") || refs.contains("app_ops"))
        {
            runtime_violations.push(rel.clone());
        }
        if module == "app_ops" && (refs.contains("server") || refs.contains("mcp")) {
            app_ops_violations.push(rel.clone());
        }
        if module == "glossary" && refs.contains("translation") {
            glossary_violations.push(rel.clone());
        }
        if let Some((_, allowed)) = FOUNDATION_ALLOWED_DEPS
            .iter()
            .find(|(name, _)| *name == module)
        {
            for target in &refs {
                if target != module && !allowed.contains(&target.as_str()) {
                    foundation_violations.push(format!("{rel} -> crate::{target}"));
                }
            }
        }

        let entry = graph.entry(module.to_owned()).or_default();
        for target in refs {
            if target != module {
                entry.insert(target);
            }
        }
    }

    // Keep only edges targeting known top-level modules.
    for targets in graph.values_mut() {
        targets.retain(|target| modules.contains(target));
    }

    // Keep only foundation violations that target known top-level modules.
    foundation_violations.retain(|entry| {
        entry
            .split_once(" -> crate::")
            .is_some_and(|(_, target)| modules.contains(target))
    });

    assert!(
        server_violations.is_empty(),
        "Non-server/non-startup files must not import crate::server: {server_violations:?}"
    );
    assert!(
        vision_violations.is_empty(),
        "audio/ and asr/ modules must not import crate::vision: {vision_violations:?}"
    );
    assert!(
        runtime_violations.is_empty(),
        "runtime/ must not import mcp, server, or app_ops: {runtime_violations:?}"
    );
    assert!(
        app_ops_violations.is_empty(),
        "app_ops/ must not import server or mcp: {app_ops_violations:?}"
    );
    assert!(
        glossary_violations.is_empty(),
        "glossary/ must not import crate::translation: {glossary_violations:?}"
    );
    assert!(
        foundation_violations.is_empty(),
        "Foundation modules must not import higher-level modules: {foundation_violations:?}"
    );

    let largest = largest_scc(&graph);
    assert!(
        !largest.iter().any(|module| module == "credentials"),
        "credentials must not be part of the largest SCC: {largest:?}"
    );
    assert!(
        largest.len() <= 12,
        "Largest top-level module SCC ({}) exceeds 12 modules: {largest:?}",
        largest.len()
    );
}
