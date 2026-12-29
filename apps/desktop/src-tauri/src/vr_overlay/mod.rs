mod backend;
mod bridge;
mod caption_status;
#[cfg(any(windows, linux_vr))]
mod control_dispatch;
mod control_protocol;
mod control_types;
#[cfg(any(windows, linux_vr))]
mod cursor;
#[cfg(windows)]
mod d3d11_texture;
mod dashboard;
#[cfg(any(windows, linux_vr, test))]
#[cfg_attr(all(test, not(any(windows, linux_vr))), allow(dead_code))]
pub(crate) mod gpu_ui;
#[cfg(any(windows, linux_vr, test))]
#[cfg_attr(all(test, not(any(windows, linux_vr))), allow(dead_code))]
mod interaction;
#[cfg(any(windows, linux_vr, test))]
#[cfg_attr(all(test, not(any(windows, linux_vr))), allow(dead_code))]
mod layout_edit;
#[cfg(windows)]
pub(crate) mod ocr_capture;
#[cfg(windows)]
mod ocr_geometry;
#[cfg(windows)]
mod ocr_gesture;
#[cfg(any(windows, linux_vr))]
mod ocr_input;
#[cfg(windows)]
mod ocr_input_state;
#[cfg(windows)]
mod ocr_plane;
mod ocr_progress;
#[cfg(windows)]
mod ocr_runtime;
#[cfg(windows)]
mod ocr_selection;
mod ocr_status;
#[cfg(windows)]
mod ocr_stereo;
#[cfg(any(windows, linux_vr))]
mod ocr_wrist;
mod placement;
#[cfg(any(windows, linux_vr))]
mod player_audio_runtime;
mod player_audio_ui;
mod player_display;
#[cfg(any(windows, linux_vr))]
mod pose;
mod presentation;
#[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
pub(crate) mod preview;
mod process;
#[cfg(any(windows, linux_vr))]
pub(crate) mod renderer;
mod request_tracker;
mod runtime;
#[cfg(any(windows, linux_vr))]
pub(crate) mod surface;
#[cfg(any(windows, linux_vr))]
mod surface_frame;
#[cfg(any(windows, linux_vr, test))]
#[cfg_attr(all(test, not(any(windows, linux_vr))), allow(dead_code))]
pub(crate) mod surface_protocol;
#[cfg(any(windows, linux_vr, test))]
#[cfg_attr(all(test, not(any(windows, linux_vr))), allow(dead_code))]
mod transform;
#[cfg(any(windows, linux_vr, test))]
#[cfg_attr(all(test, not(any(windows, linux_vr))), allow(dead_code))]
pub(crate) mod ui_driver;
#[cfg(any(windows, linux_vr))]
mod ui_runtime;
#[cfg(any(windows, linux_vr, test))]
#[cfg_attr(all(test, not(any(windows, linux_vr))), allow(dead_code))]
mod visibility;
#[cfg(windows)]
mod vision_runtime;
#[cfg(any(windows, linux_vr, test))]
#[cfg_attr(all(test, not(any(windows, linux_vr))), allow(dead_code))]
mod wrist_menu;
#[cfg(all(linux_vr, target_arch = "x86_64"))]
pub(crate) mod xr;

use std::sync::{Mutex, MutexGuard, PoisonError};

use tauri::State;

use control_protocol::{ControlRequest, ControlSnapshot};
use dashboard::DashboardViewModel;
pub use runtime::Manager;
use runtime::{SampleKind, VrOverlayStatus};

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn require_control_owner(window: &tauri::WebviewWindow) -> Result<(), String> {
    if window.label() == "main" {
        Ok(())
    } else {
        Err("Control owner must be the main window".into())
    }
}

#[tauri::command]
pub fn vr_overlay_control_ready(
    window: tauri::WebviewWindow,
    view: ControlSnapshot,
    manager: State<'_, Manager>,
) -> Result<ControlSnapshot, String> {
    require_control_owner(&window)?;
    manager
        .bridge
        .lock()
        .map_err(|e| e.to_string())?
        .ready(view)
}

#[tauri::command]
pub fn vr_overlay_control_update(
    window: tauri::WebviewWindow,
    view: ControlSnapshot,
    manager: State<'_, Manager>,
) -> Result<ControlSnapshot, String> {
    require_control_owner(&window)?;
    manager
        .bridge
        .lock()
        .map_err(|e| e.to_string())?
        .update_controls(view.owner_epoch, view)
}

#[tauri::command]
pub fn vr_overlay_player_audio_update(
    window: tauri::WebviewWindow,
    epoch: u32,
    revision: u32,
    view: player_audio_ui::View,
    manager: State<'_, Manager>,
) -> Result<bool, String> {
    require_control_owner(&window)?;
    Ok(manager
        .bridge
        .lock()
        .map_err(|e| e.to_string())?
        .update_player_audio(epoch, revision, view))
}

#[tauri::command]
pub fn vr_overlay_player_display_update(
    window: tauri::WebviewWindow,
    epoch: u32,
    revision: u32,
    view: player_display::View,
    manager: State<'_, Manager>,
) -> Result<bool, String> {
    require_control_owner(&window)?;
    Ok(manager
        .bridge
        .lock()
        .map_err(|e| e.to_string())?
        .update_player_display(epoch, revision, view))
}

#[tauri::command]
pub fn vr_overlay_player_display_result(
    window: tauri::WebviewWindow,
    request: player_display::Request,
    error: Option<String>,
    manager: State<'_, Manager>,
) -> Result<bool, String> {
    require_control_owner(&window)?;
    Ok(manager
        .bridge
        .lock()
        .map_err(|e| e.to_string())?
        .finish_player_display(&request, error))
}

#[tauri::command]
pub fn vr_overlay_control_result(
    window: tauri::WebviewWindow,
    request: ControlRequest,
    error: Option<String>,
    manager: State<'_, Manager>,
) -> Result<bool, String> {
    require_control_owner(&window)?;
    Ok(manager
        .bridge
        .lock()
        .map_err(|e| e.to_string())?
        .finish_control(&request, error))
}

#[tauri::command]
pub fn vr_overlay_control_release(
    window: tauri::WebviewWindow,
    epoch: u32,
    manager: State<'_, Manager>,
) -> Result<(), String> {
    require_control_owner(&window)?;
    let _ = manager
        .bridge
        .lock()
        .map_err(|e| e.to_string())?
        .release(epoch);
    Ok(())
}

#[tauri::command]
pub fn vr_overlay_placement_result(
    window: tauri::WebviewWindow,
    epoch: u32,
    id: u64,
    error: Option<String>,
    manager: State<'_, Manager>,
) -> Result<bool, String> {
    require_control_owner(&window)?;
    Ok(manager
        .bridge
        .lock()
        .map_err(|e| e.to_string())?
        .resolve_placement(epoch, id, error))
}

#[tauri::command]
pub fn vr_overlay_layout_edit_result(
    window: tauri::WebviewWindow,
    epoch: u32,
    id: u64,
    error: Option<String>,
    manager: State<'_, Manager>,
) -> Result<bool, String> {
    require_control_owner(&window)?;
    Ok(manager
        .bridge
        .lock()
        .map_err(|e| e.to_string())?
        .resolve_layout_edit(epoch, id, error))
}

#[tauri::command]
pub fn vr_overlay_place_dialogue(
    mode: placement::Mode,
    manager: State<'_, Manager>,
    runtime: State<'_, crate::CoreRuntime>,
) -> Result<(), String> {
    runtime.require_feature(vrcs_core::FeatureKey::VrOverlay)?;
    manager.place_dialogue(mode)
}

#[tauri::command]
pub fn vr_overlay_status(manager: State<'_, Manager>) -> Result<VrOverlayStatus, String> {
    manager.status()
}

#[tauri::command]
pub fn vr_overlay_retry(
    manager: State<'_, Manager>,
    runtime: State<'_, crate::CoreRuntime>,
) -> Result<(), String> {
    runtime.require_feature(vrcs_core::FeatureKey::VrOverlay)?;
    manager.retry()
}

#[tauri::command]
pub fn vr_dashboard_update_view(
    view: DashboardViewModel,
    manager: State<'_, Manager>,
) -> Result<(), String> {
    manager.update_dashboard(view)
}

#[tauri::command]
pub fn vr_ocr_open_bindings(
    manager: State<'_, Manager>,
    runtime: State<'_, crate::CoreRuntime>,
) -> Result<(), String> {
    runtime.require_feature(vrcs_core::FeatureKey::VrOverlay)?;
    if runtime.require_feature(vrcs_core::FeatureKey::Ocr).is_err() {
        runtime.require_feature(vrcs_core::FeatureKey::VisualQuestionAnswering)?;
    }
    manager.open_ocr_bindings()
}

#[tauri::command]
pub fn vr_overlay_show_sample(
    kind: String,
    manager: State<'_, Manager>,
    runtime: State<'_, crate::CoreRuntime>,
) -> Result<(), String> {
    runtime.require_feature(vrcs_core::FeatureKey::VrOverlay)?;
    manager.set_sample(SampleKind::parse(&kind)?, true)
}

#[tauri::command]
pub fn vr_overlay_hide_sample(kind: String, manager: State<'_, Manager>) -> Result<(), String> {
    manager.set_sample(SampleKind::parse(&kind)?, false)
}

#[cfg(test)]
mod dependency_graph_tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::path::{Path, PathBuf};

    fn vr_overlay_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join("vr_overlay")
    }

    fn is_ident_char(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_'
    }

    fn strip_comments_and_strings(src: &str) -> String {
        let bytes = src.as_bytes();
        let len = bytes.len();
        let mut out = Vec::with_capacity(len);
        let mut i = 0;
        while i < len {
            if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
                i += 2;
                while i < len && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                i += 2;
                let mut depth = 1usize;
                while i < len && depth > 0 {
                    if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                        depth += 1;
                        i += 2;
                    } else if i + 1 < len && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                        depth -= 1;
                        i += 2;
                    } else {
                        if bytes[i] == b'\n' {
                            out.push(b'\n');
                        }
                        i += 1;
                    }
                }
                continue;
            }
            // Raw string literals: r"...", r#"..."#, br#"..."#
            if bytes[i] == b'r' && (i == 0 || !is_ident_char(bytes[i - 1]) || bytes[i - 1] == b'b')
            {
                let mut j = i + 1;
                while j < len && bytes[j] == b'#' {
                    j += 1;
                }
                if j < len && bytes[j] == b'"' {
                    let hashes = j - (i + 1);
                    j += 1;
                    while j < len {
                        if bytes[j] == b'"'
                            && j + 1 + hashes <= len
                            && bytes[j + 1..j + 1 + hashes].iter().all(|&c| c == b'#')
                        {
                            j += 1 + hashes;
                            break;
                        }
                        if bytes[j] == b'\n' {
                            out.push(b'\n');
                        }
                        j += 1;
                    }
                    out.push(b' ');
                    i = j;
                    continue;
                }
            }
            // Normal string literals: "..."
            if bytes[i] == b'"' {
                i += 1;
                while i < len {
                    if bytes[i] == b'\\' && i + 1 < len {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == b'"' {
                        i += 1;
                        break;
                    }
                    if bytes[i] == b'\n' {
                        out.push(b'\n');
                    }
                    i += 1;
                }
                out.push(b' ');
                continue;
            }
            out.push(bytes[i]);
            i += 1;
        }
        String::from_utf8(out).expect("valid UTF-8 after stripping comments/strings")
    }

    fn is_cfg_test_attr(line: &str) -> bool {
        let trimmed = line.trim();
        if trimmed == "#[cfg(test)]" {
            return true;
        }
        let Some(inner) = trimmed
            .strip_prefix("#[cfg(all(")
            .and_then(|s| s.strip_suffix("))]"))
        else {
            return false;
        };
        inner.split(',').any(|part| part.trim() == "test")
    }

    fn strip_cfg_test_items(src: &str) -> String {
        let lines: Vec<&str> = src.split_inclusive('\n').collect();
        let mut out = String::with_capacity(src.len());
        let mut i = 0;
        while i < lines.len() {
            if is_cfg_test_attr(lines[i]) {
                let mut j = i + 1;
                while j < lines.len()
                    && (lines[j].trim().starts_with("#[") || lines[j].trim().is_empty())
                {
                    j += 1;
                }
                if j < lines.len() {
                    if lines[j].contains('{') {
                        let mut depth = lines[j].matches('{').count() as isize
                            - lines[j].matches('}').count() as isize;
                        j += 1;
                        while j < lines.len() && depth > 0 {
                            depth += lines[j].matches('{').count() as isize
                                - lines[j].matches('}').count() as isize;
                            j += 1;
                        }
                        i = j;
                        continue;
                    }
                    while j < lines.len() && !lines[j].contains(';') && !lines[j].contains('{') {
                        j += 1;
                    }
                    if j < lines.len() && lines[j].contains('{') {
                        let mut depth = lines[j].matches('{').count() as isize
                            - lines[j].matches('}').count() as isize;
                        j += 1;
                        while j < lines.len() && depth > 0 {
                            depth += lines[j].matches('{').count() as isize
                                - lines[j].matches('}').count() as isize;
                            j += 1;
                        }
                        i = j;
                        continue;
                    }
                    i = (j + 1).min(lines.len());
                    continue;
                }
            }
            out.push_str(lines[i]);
            i += 1;
        }
        out
    }

    fn parse_declared_submodules(mod_rs: &str) -> BTreeSet<String> {
        let cleaned = strip_cfg_test_items(&strip_comments_and_strings(mod_rs));
        let mut modules = BTreeSet::new();
        for line in cleaned.lines() {
            let trimmed = line.trim();
            let rest = trimmed
                .strip_prefix("pub(crate) mod ")
                .or_else(|| trimmed.strip_prefix("pub(super) mod "))
                .or_else(|| trimmed.strip_prefix("pub mod "))
                .or_else(|| trimmed.strip_prefix("mod "));
            if let Some(rest) = rest
                && let Some(name) = rest.strip_suffix(';')
            {
                let name = name.trim();
                if !name.is_empty() && name != "preview" && name.bytes().all(is_ident_char) {
                    modules.insert(name.to_string());
                }
            }
        }
        modules
    }

    fn collect_brace_group_idents(src: &str, start: usize, out: &mut BTreeSet<String>) {
        // Parse top-level entries inside `{ a::x, b::{y, z}, c as d }`.
        let bytes = src.as_bytes();
        let mut i = start;
        let mut depth = 1usize;
        let mut entry_start = start;
        while i < bytes.len() && depth > 0 {
            match bytes[i] {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        record_first_ident(&src[entry_start..i], out);
                    }
                }
                b',' if depth == 1 => {
                    record_first_ident(&src[entry_start..i], out);
                    entry_start = i + 1;
                }
                _ => {}
            }
            i += 1;
        }
    }

    fn record_first_ident(segment: &str, out: &mut BTreeSet<String>) {
        let trimmed = segment.trim();
        let ident_len = trimmed.bytes().take_while(|&b| is_ident_char(b)).count();
        if ident_len > 0 {
            out.insert(trimmed[..ident_len].to_string());
        }
    }

    fn scan_prefix_refs(src: &str, prefix: &str, check_boundary: bool, out: &mut BTreeSet<String>) {
        let bytes = src.as_bytes();
        let mut offset = 0;
        while let Some(pos) = src[offset..].find(prefix) {
            let abs = offset + pos;
            let after = abs + prefix.len();
            let valid_start = !check_boundary
                || abs == 0
                || (!is_ident_char(bytes[abs - 1])
                    && !(abs >= 2 && bytes[abs - 2] == b':' && bytes[abs - 1] == b':'));
            if valid_start && after < bytes.len() {
                if bytes[after] == b'{' {
                    collect_brace_group_idents(src, after + 1, out);
                } else {
                    record_first_ident(&src[after..], out);
                }
            }
            offset = after;
        }
    }

    fn extract_submodule_deps(
        src: &str,
        submod: &str,
        depth: usize,
        all_submodules: &BTreeSet<String>,
    ) -> BTreeSet<String> {
        let cleaned = strip_cfg_test_items(&strip_comments_and_strings(src));
        let mut raw = BTreeSet::new();
        scan_prefix_refs(&cleaned, "crate::vr_overlay::", true, &mut raw);
        let super_prefix = "super::".repeat(depth);
        scan_prefix_refs(&cleaned, &super_prefix, true, &mut raw);
        raw.remove(submod);
        raw.into_iter()
            .filter(|name| all_submodules.contains(name))
            .collect()
    }

    fn walk_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let entries = fs::read_dir(dir).expect("read vr_overlay subdirectory");
        for entry in entries {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                walk_rs_files(&path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs")
                && path.file_name().and_then(|n| n.to_str()) != Some("tests.rs")
            {
                out.push(path);
            }
        }
    }

    fn build_dependency_graph() -> (BTreeSet<String>, BTreeMap<String, BTreeSet<String>>) {
        let root = vr_overlay_dir();
        let mod_rs = fs::read_to_string(root.join("mod.rs")).expect("read vr_overlay/mod.rs");
        let submodules = parse_declared_submodules(&mod_rs);
        let mut graph: BTreeMap<String, BTreeSet<String>> = submodules
            .iter()
            .map(|m| (m.clone(), BTreeSet::new()))
            .collect();

        for sub in &submodules {
            let file_path = root.join(format!("{sub}.rs"));
            if file_path.is_file() {
                let src = fs::read_to_string(&file_path).expect("read submodule file");
                let deps = extract_submodule_deps(&src, sub, 1, &submodules);
                graph.get_mut(sub).unwrap().extend(deps);
            }
            let dir_path = root.join(sub);
            if dir_path.is_dir() {
                let mut files = Vec::new();
                walk_rs_files(&dir_path, &mut files);
                for file in files {
                    let rel = file.strip_prefix(&dir_path).unwrap();
                    let comps = rel.components().count();
                    let is_mod_rs = file.file_name().and_then(|n| n.to_str()) == Some("mod.rs");
                    let depth = if is_mod_rs { comps } else { comps + 1 };
                    let src = fs::read_to_string(&file).expect("read nested submodule file");
                    let deps = extract_submodule_deps(&src, sub, depth, &submodules);
                    graph.get_mut(sub).unwrap().extend(deps);
                }
            }
        }
        (submodules, graph)
    }

    fn tarjan_sccs(graph: &BTreeMap<String, BTreeSet<String>>) -> Vec<Vec<String>> {
        struct State<'a> {
            graph: &'a BTreeMap<String, BTreeSet<String>>,
            next_index: usize,
            index: BTreeMap<String, usize>,
            lowlink: BTreeMap<String, usize>,
            stack: Vec<String>,
            on_stack: BTreeSet<String>,
            sccs: Vec<Vec<String>>,
        }

        fn strongconnect(v: &str, st: &mut State<'_>) {
            let v_idx = st.next_index;
            st.next_index += 1;
            st.index.insert(v.to_string(), v_idx);
            st.lowlink.insert(v.to_string(), v_idx);
            st.stack.push(v.to_string());
            st.on_stack.insert(v.to_string());

            if let Some(neighbors) = st.graph.get(v) {
                for w in neighbors {
                    if !st.index.contains_key(w) {
                        strongconnect(w, st);
                        let w_low = st.lowlink[w];
                        let v_low = st.lowlink.get_mut(v).unwrap();
                        if w_low < *v_low {
                            *v_low = w_low;
                        }
                    } else if st.on_stack.contains(w) {
                        let w_idx = st.index[w];
                        let v_low = st.lowlink.get_mut(v).unwrap();
                        if w_idx < *v_low {
                            *v_low = w_idx;
                        }
                    }
                }
            }

            if st.lowlink[v] == st.index[v] {
                let mut scc = Vec::new();
                while let Some(w) = st.stack.pop() {
                    st.on_stack.remove(&w);
                    let done = w == v;
                    scc.push(w);
                    if done {
                        break;
                    }
                }
                if scc.len() > 1 {
                    scc.sort();
                    st.sccs.push(scc);
                }
            }
        }

        let mut st = State {
            graph,
            next_index: 0,
            index: BTreeMap::new(),
            lowlink: BTreeMap::new(),
            stack: Vec::new(),
            on_stack: BTreeSet::new(),
            sccs: Vec::new(),
        };
        for node in graph.keys() {
            if !st.index.contains_key(node) {
                strongconnect(node, &mut st);
            }
        }
        st.sccs
    }

    #[test]
    fn production_vr_overlay_submodules_are_acyclic() {
        let (submodules, graph) = build_dependency_graph();
        assert!(
            !submodules.is_empty(),
            "expected non-empty production vr_overlay submodules"
        );
        assert!(
            graph.values().any(|deps| !deps.is_empty()),
            "expected non-empty dependency edges in vr_overlay graph"
        );
        for anchor in [
            "backend",
            "bridge",
            "control_protocol",
            "control_types",
            "dashboard",
            "gpu_ui",
            "placement",
            "player_audio_ui",
            "player_display",
            "runtime",
            "surface",
            "surface_frame",
            "surface_protocol",
            "ui_runtime",
        ] {
            assert!(
                submodules.contains(anchor),
                "expected core vr_overlay anchor module `{anchor}`"
            );
        }

        let sccs = tarjan_sccs(&graph);
        if !sccs.is_empty() {
            let mut details = String::new();
            for scc in &sccs {
                let scc_set: BTreeSet<&str> = scc.iter().map(String::as_str).collect();
                details.push_str(&format!("\nSCC (size {}): {:?}\n", scc.len(), scc));
                for node in scc {
                    let edges: Vec<&String> = graph[node]
                        .iter()
                        .filter(|dep| scc_set.contains(dep.as_str()))
                        .collect();
                    details.push_str(&format!("  {node} -> {edges:?}\n"));
                }
            }
            panic!("Found non-trivial dependency cycles in vr_overlay:{details}");
        }

        for (a, deps) in &graph {
            for b in deps {
                assert!(
                    !graph.get(b).is_some_and(|b_deps| b_deps.contains(a)),
                    "Found bidirectional dependency between vr_overlay::{a} and vr_overlay::{b}"
                );
            }
        }

        // Architectural layering invariants
        let player_audio_deps = &graph["player_audio_ui"];
        for forbidden in ["backend", "surface", "control_protocol", "surface_protocol"] {
            assert!(
                !player_audio_deps.contains(forbidden),
                "vr_overlay::player_audio_ui must not depend on {forbidden}"
            );
        }
        for module in ["ocr_runtime", "vision_runtime", "surface", "ui_runtime"] {
            assert!(
                !graph[module].contains("runtime"),
                "vr_overlay::{module} must not depend on vr_overlay::runtime"
            );
        }
        assert!(
            !graph["backend"].contains("surface"),
            "vr_overlay::backend must not depend on vr_overlay::surface"
        );
        assert!(
            graph["control_types"].is_empty(),
            "vr_overlay::control_types must have no vr_overlay dependencies, found {:?}",
            graph["control_types"]
        );
        for forbidden in ["surface", "backend"] {
            assert!(
                !graph["surface_frame"].contains(forbidden),
                "vr_overlay::surface_frame must not depend on vr_overlay::{forbidden}"
            );
        }
    }
}
