//! The editor against the rows of `TOOL_OPTIONS.md` and `docs/usage.md`. Each script in
//! `headless/editor/` drives the fake port and holds its own tree assertions; a row
//! with no script fails `every_row_has_a_script`.
use image::GenericImageView;
use serde_json::Value;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::Command,
};

const SCRIPTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/headless/editor");

/// Scripts for behaviour the docs describe in prose, not in a table.
const PROSE: [&str; 20] = [
    "open-still-cancelled",
    "open-still-while-busy",
    "text-draft-before-still",
    "backdrop-motion",
    "recolour-keeps-opacity",
    "lens-follows-drag",
    "lens-tile-held",
    "raster-follows",
    "transform-together",
    "color-drag-undo",
    "lens-source",
    "long-stroke",
    "nav-zoom",
    "color-picker",
    "clipboard",
    "file-dialogs",
    "menus",
    "wide-image",
    "editor-keys",
    "sidebar-keeps-keys",
];

fn slug(row: &str) -> String {
    row.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// First column of the markdown table under the header starting with `header`.
fn rows(doc: &str, header: &str) -> Vec<String> {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(doc)).unwrap();
    let mut lines = text.lines();
    assert!(
        lines.any(|line| line.starts_with(&format!("| {header} |"))),
        "{doc} has no table headed {header}"
    );
    lines
        .skip(1)
        .take_while(|line| line.starts_with('|'))
        .map(|line| line.split('|').nth(1).unwrap().trim().to_string())
        .collect()
}

fn documented() -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for row in rows("TOOL_OPTIONS.md", "Tool") {
        names.insert(format!("options-{}", slug(&row)));
    }
    for row in rows("docs/usage.md", "Tool") {
        names.insert(format!("tool-{}", slug(&row)));
    }
    for row in rows("docs/usage.md", "Format") {
        names.insert(format!("export-{}", slug(&row)));
    }
    names
}

#[test]
fn every_row_has_a_script() {
    let names = documented();
    assert_eq!(names.len(), 27, "{names:?}");
    for name in &names {
        let exists = Path::new(SCRIPTS).join(format!("{name}.json")).exists();
        assert!(exists, "row {name} has no script");
    }
}

fn fixture(dir: &Path) -> Vec<(&'static str, String)> {
    let wide = dir.join("wide-input.png");
    if !wide.exists() {
        image::RgbaImage::from_pixel(8400, 66, image::Rgba([90, 100, 120, 255]))
            .save(&wide)
            .unwrap();
    }
    let small = dir.join("small-input.png");
    if !small.exists() {
        image::RgbaImage::from_pixel(64, 48, image::Rgba([20, 200, 90, 255]))
            .save(&small)
            .unwrap();
    }
    let large = dir.join("large-input.png");
    if !large.exists() {
        image::RgbaImage::from_pixel(1000, 700, image::Rgba([70, 90, 110, 255]))
            .save(&large)
            .unwrap();
    }
    std::fs::write(dir.join("not-an-image.txt"), "text").unwrap();
    vec![
        ("$FIXTURE", format!("{SCRIPTS}/fixture.png")),
        ("$LARGE", large.display().to_string()),
        ("$WIDE_SMALL", small.display().to_string()),
        ("$WIDE", wide.display().to_string()),
        ("$OUT", dir.display().to_string()),
    ]
}

/// Walks the accessibility tree, giving each node `path`: its keyed ancestors' keys and
/// its own, joined with `/`.
fn nodes(node: &Value, parent: &str, out: &mut Vec<Value>) {
    let path = match node["key"].as_str() {
        Some(key) if parent.is_empty() => key.to_string(),
        Some(key) => format!("{parent}/{key}"),
        None => parent.to_string(),
    };
    let mut keyed = node.clone();
    keyed["path"] = Value::from(path.clone());
    out.push(keyed);
    for child in node["children"].as_array().into_iter().flatten() {
        nodes(child, &path, out);
    }
}

/// True when the element or node at `path` is the one `key` names: a key alone names
/// the element keyed so; a key path (`cleanup-choices/segment1`) names the element whose
/// keyed ancestors end in it, as a script's tap finds it.
fn names(key: &str, own: &Value, path: &Value) -> bool {
    if !key.contains('/') {
        return *own == key;
    }
    let mut keyed = path.as_str().unwrap_or("").rsplit('/').filter(|s| {
        !(s.len() > 1 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_digit()))
    });
    key.rsplit('/').all(|want| keyed.next() == Some(want))
}

/// True when every field in `expected` matches `actual`; numbers within 0.01, or
/// within `{"min": a, "max": b}`.
fn subset(expected: &Value, actual: &Value) -> bool {
    match (expected, actual) {
        (Value::Number(a), Value::Number(b)) => {
            (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 0.01
        }
        (Value::Object(range), Value::Number(b))
            if range.keys().all(|key| key == "min" || key == "max") =>
        {
            let b = b.as_f64().unwrap();
            range
                .get("min")
                .is_none_or(|min| b >= min.as_f64().unwrap())
                && range
                    .get("max")
                    .is_none_or(|max| b <= max.as_f64().unwrap())
        }
        (Value::Object(a), Value::Object(b)) => a
            .iter()
            .all(|(key, value)| b.get(key).is_some_and(|other| subset(value, other))),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| subset(x, y))
        }
        _ => expected == actual,
    }
}

fn near(a: [u8; 4], b: &Value) -> bool {
    a.iter()
        .zip(b.as_array().unwrap())
        .all(|(x, y)| (*x as i64 - y.as_i64().unwrap()).abs() <= 3)
}

fn check_image(
    fail: &mut Vec<String>,
    image: &image::DynamicImage,
    expected: &Value,
    source: &image::DynamicImage,
) {
    let (width, height) = image.dimensions();
    if let Some(size) = expected["size"].as_array()
        && [width as u64, height as u64] != [size[0].as_u64().unwrap(), size[1].as_u64().unwrap()]
    {
        fail.push(format!("image is {width}×{height}, expected {size:?}"));
    }
    let xy = |p: &Value| (p[0].as_u64().unwrap() as u32, p[1].as_u64().unwrap() as u32);
    for pixel in expected["pixels"].as_array().into_iter().flatten() {
        let (x, y) = xy(pixel);
        let found = image.get_pixel(x, y).0;
        if !near(found, &pixel[2]) {
            fail.push(format!("pixel {x},{y} is {found:?}, expected {}", pixel[2]));
        }
    }
    for point in expected["changed"].as_array().into_iter().flatten() {
        let (x, y) = xy(point);
        if image.get_pixel(x, y) == source.get_pixel(x, y) {
            fail.push(format!("pixel {x},{y} did not change"));
        }
    }
    for point in expected["unchanged"].as_array().into_iter().flatten() {
        let (x, y) = xy(point);
        if image.get_pixel(x, y) != source.get_pixel(x, y) {
            fail.push(format!("pixel {x},{y} changed"));
        }
    }
}

/// A GIF's size, frame count and each frame's delay in hundredths of a second.
fn gif_facts(path: &Path) -> Result<Value, String> {
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::Indexed);
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut decoder = options.read_info(file).map_err(|e| e.to_string())?;
    let size = [decoder.width(), decoder.height()];
    let mut delays = BTreeSet::new();
    let mut frames = 0;
    while let Some(frame) = decoder.read_next_frame().map_err(|e| e.to_string())? {
        delays.insert(frame.delay);
        frames += 1;
    }
    let delay = match delays.len() {
        1 => serde_json::json!(delays.first()),
        _ => serde_json::json!(delays),
    };
    Ok(serde_json::json!({"size": size, "frames": frames, "delay": delay}))
}

/// Nothing may sit under the window buttons, with or without Back: the failures from the
/// `chrome` report `--chrome` writes into every tree. The editor window has traffic lights,
/// so a tree without them means the scan did not happen, and that fails too.
fn overlaps(tree: &Value) -> Vec<String> {
    let chrome = &tree["chrome"];
    if !chrome["trafficLights"].is_array() {
        return vec![format!(
            "no traffic lights in the tree's chrome report: {chrome}"
        )];
    }
    let Some(found) = chrome["overlaps"].as_array() else {
        return vec![format!("no overlaps in the tree's chrome report: {chrome}")];
    };
    found
        .iter()
        .map(|o| {
            format!(
                "{} overlaps the traffic lights, visible {}",
                o["path"], o["visible"]
            )
        })
        .collect()
}

/// Checks what one assertion holds at its mark, from the tree the run wrote there. A file
/// assertion is read after its run ends, so its mark is always the run's last.
fn check(name: &str, tree: &Value, clipboard: &Path, expected: &Value) -> Vec<String> {
    let at = expected["at"].as_str().unwrap();
    let mut fail = overlaps(tree);
    let elements = tree["elements"].as_array().unwrap();
    let element = |key: &str| elements.iter().find(|e| names(key, &e["key"], &e["path"]));
    let mut a11y = vec![];
    nodes(&tree["accessibility"], "", &mut a11y);
    let node = |key: &str| a11y.iter().find(|n| names(key, &n["key"], &n["path"]));
    let has_state = |key: &str, state: &str| {
        node(key).is_some_and(|n| {
            n["states"]
                .as_array()
                .is_some_and(|states| states.iter().any(|s| s == state))
        })
    };
    for key in expected["present"].as_array().into_iter().flatten() {
        if element(key.as_str().unwrap()).is_none() {
            fail.push(format!("{key} is missing"));
        }
    }
    for key in expected["absent"].as_array().into_iter().flatten() {
        if element(key.as_str().unwrap()).is_some() {
            fail.push(format!("{key} should be gone"));
        }
    }
    for key in expected["checked"].as_array().into_iter().flatten() {
        if !has_state(key.as_str().unwrap(), "checked") {
            fail.push(format!(
                "{key} should be checked: {:?}",
                node(key.as_str().unwrap())
            ));
        }
    }
    for key in expected["unchecked"].as_array().into_iter().flatten() {
        if !has_state(key.as_str().unwrap(), "unchecked") {
            fail.push(format!("{key} should be unchecked"));
        }
    }
    // An action button has no checked state, so a screen reader does not call it a checkbox.
    for key in expected["stateless"].as_array().into_iter().flatten() {
        let key = key.as_str().unwrap();
        if node(key).is_none() || has_state(key, "checked") || has_state(key, "unchecked") {
            fail.push(format!("{key} should be a plain button: {:?}", node(key)));
        }
    }
    for (key, want) in expected["text"].as_object().into_iter().flatten() {
        let found = element(key).and_then(|e| e["text"].as_str());
        if found != want.as_str() && !(want == "" && found.is_none()) {
            fail.push(format!("{key} reads {found:?}, expected {want}"));
        }
    }
    for (key, want) in expected["label"].as_object().into_iter().flatten() {
        let found = element(key).and_then(|e| e["label"].as_str());
        if found != want.as_str() {
            fail.push(format!("{key} is labelled {found:?}, expected {want}"));
        }
    }
    for (key, want) in expected["value"].as_object().into_iter().flatten() {
        let found = node(key).and_then(|n| n["value"].as_str());
        if found != want.as_str() {
            fail.push(format!("{key} is {found:?}, expected {want}"));
        }
    }
    for (key, want) in expected["rect"].as_object().into_iter().flatten() {
        match element(key) {
            Some(found) if subset(want, &found["rect"]) => {}
            found => fail.push(format!(
                "{key} rect {:?}, expected {want}",
                found.map(|f| &f["rect"])
            )),
        }
    }
    if let Some(want) = expected["status_contains"].as_str() {
        let found = element("status")
            .and_then(|e| e["text"].as_str())
            .unwrap_or("");
        if !found.contains(want) {
            fail.push(format!(
                "status reads {found:?}, expected to contain {want:?}"
            ));
        }
    }
    if let Some(want) = expected["canvas"].as_str() {
        let found = node("canvas")
            .and_then(|n| n["name"].as_str())
            .unwrap_or("");
        if !found.contains(want) {
            fail.push(format!(
                "canvas reads {found:?}, expected to contain {want:?}"
            ));
        }
    }
    let state: Value = element("editor-state")
        .and_then(|e| serde_json::from_str(e["label"].as_str()?).ok())
        .unwrap_or(Value::Null);
    if !expected["state"].is_null() && !subset(&expected["state"], &state) {
        fail.push(format!("state is {state}, expected {}", expected["state"]));
    }
    if let Some(want) = expected["marks"].as_array() {
        let empty = vec![];
        let found = state["marks"].as_array().unwrap_or(&empty);
        if found.len() != want.len() {
            fail.push(format!(
                "{} marks, expected {}: {found:?}",
                found.len(),
                want.len()
            ));
        }
        for (index, (want, found)) in want.iter().zip(found).enumerate() {
            if !subset(want, found) {
                fail.push(format!("mark {index} is {found}, expected {want}"));
            }
        }
    }
    if let Some(want) = expected["points_over"].as_array() {
        let index = want[0].as_u64().unwrap();
        let least = want[1].as_u64().unwrap() as usize;
        let found = state["marks"][index as usize]["points"]
            .as_array()
            .map_or(0, Vec::len);
        if found <= least {
            fail.push(format!(
                "mark {index} has {found} points, expected over {least}"
            ));
        }
    }
    let source = image::open(format!("{SCRIPTS}/fixture.png")).unwrap();
    if !expected["png"].is_null() {
        let path = expected["png"]["path"].as_str().unwrap();
        match image::open(PathBuf::from(path)) {
            Ok(image) => check_image(&mut fail, &image, &expected["png"], &source),
            Err(error) => fail.push(format!("{path}: {error}")),
        }
    }
    if !expected["clipboard"].is_null() {
        match image::open(clipboard.join("image.png")) {
            Ok(image) => check_image(&mut fail, &image, &expected["clipboard"], &source),
            Err(error) => fail.push(format!("clipboard image: {error}")),
        }
    }
    if !expected["gif"].is_null() {
        let path = expected["gif"]["path"].as_str().unwrap();
        match gif_facts(Path::new(path)) {
            Ok(found) => {
                let want = serde_json::json!({
                    "size": expected["gif"]["size"],
                    "frames": expected["gif"]["frames"],
                    "delay": expected["gif"]["delay"],
                });
                if !subset(&want, &found) {
                    fail.push(format!("{path} is {found}, expected {want}"));
                }
            }
            Err(error) => fail.push(format!("{path}: {error}")),
        }
    }
    for (path, want) in expected["file_text"].as_object().into_iter().flatten() {
        let found = std::fs::read_to_string(path).unwrap_or_else(|e| e.to_string());
        if found.trim() != want.as_str().unwrap() {
            fail.push(format!("{path} reads {found:?}, expected {want}"));
        }
    }
    for path in expected["no_file"].as_array().into_iter().flatten() {
        if Path::new(path.as_str().unwrap()).exists() {
            fail.push(format!("{path} should not exist"));
        }
    }
    if let Some(want) = expected["clipboard_text"].as_str() {
        let found = std::fs::read_to_string(clipboard.join("text.txt")).unwrap_or_default();
        if found != want {
            fail.push(format!("clipboard text is {found:?}, expected {want:?}"));
        }
    }
    fail.into_iter()
        .map(|message| format!("{name} at {at}: {message}"))
        .collect()
}

/// Keys of an assertion that read a file the app wrote: the clipboard or an export.
const FILE_READS: [&str; 6] = [
    "png",
    "gif",
    "clipboard",
    "clipboard_text",
    "file_text",
    "no_file",
];

/// A script's assertions as runs: in mark order, a run ending at each assertion that reads
/// a file, so the file is read when the run that wrote it stopped at that mark.
fn runs(name: &str) -> Vec<Vec<usize>> {
    let body = std::fs::read_to_string(format!("{SCRIPTS}/{name}.json")).unwrap();
    let parsed: Value = serde_json::from_str(&body).unwrap();
    let asserts = parsed["asserts"].as_array().map_or(&[][..], Vec::as_slice);
    assert!(!asserts.is_empty(), "{name} asserts nothing");
    let time = |mark: &str| {
        let events = parsed["events"].as_array().unwrap();
        let event = events
            .iter()
            .find(|e| e["type"] == "mark" && e["name"] == mark);
        event
            .and_then(|e| e["t"].as_f64())
            .unwrap_or_else(|| panic!("{name} has no mark {mark}"))
    };
    let mut order: Vec<usize> = (0..asserts.len()).collect();
    order.sort_by(|a, b| {
        time(asserts[*a]["at"].as_str().unwrap())
            .total_cmp(&time(asserts[*b]["at"].as_str().unwrap()))
    });
    let mut runs = vec![vec![]];
    for index in order {
        runs.last_mut().unwrap().push(index);
        if FILE_READS.iter().any(|key| !asserts[index][*key].is_null()) {
            runs.push(vec![]);
        }
    }
    runs.retain(|run| !run.is_empty());
    runs
}

/// Plays one script once, in a folder of its own, writing the tree at each of
/// its assertions' marks, then checks them. Runs of one script go in parallel without
/// sharing a clipboard or an export folder.
fn run_script(name: &str, indices: &[usize]) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let clipboard = dir.join("clipboard");
    std::fs::create_dir(&clipboard).unwrap();
    let mut body = std::fs::read_to_string(format!("{SCRIPTS}/{name}.json")).unwrap();
    for (from, to) in fixture(dir) {
        body = body.replace(from, &to);
    }
    let parsed: Value = serde_json::from_str(&body).unwrap();
    let script = dir.join("script.json");
    std::fs::write(&script, &body).unwrap();
    let at = |index: usize| parsed["asserts"][index]["at"].as_str().unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_attn-lens"));
    command
        .env("ATTN_LENS_FAKE_CLIPBOARD", &clipboard)
        .env(
            "ATTN_LENS_FAKE_VIDEO_ENCODER",
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/video-encoder"),
        )
        .arg("--script")
        .arg(&script)
        .args([
            "--window",
            "editor",
            "--scale",
            "1",
            "--chrome",
            "--no-draw",
        ]);
    // Rune writes the tree at the i-th `--tree-at` time to `tree.{i}.json` beside `--tree`,
    // and the run stops at `--at`, its last mark, so a later copy can't replace a file
    // this run's last assertion reads.
    let marks: Vec<String> = indices
        .iter()
        .map(|&index| format!("mark:{}", at(index)))
        .collect();
    command
        .arg("--tree")
        .arg(dir.join("tree.json"))
        .arg("--tree-at")
        .arg(marks.join(","))
        .arg("--at")
        .arg(marks.last().unwrap());
    let run = command.output().unwrap();
    if !run.status.success() {
        let marks: Vec<&str> = indices.iter().map(|&index| at(index)).collect();
        return vec![format!(
            "{name} at {}: {}",
            marks.join(", "),
            String::from_utf8_lossy(&run.stderr)
        )];
    }
    indices
        .iter()
        .enumerate()
        .flat_map(|(i, &index)| {
            let path = dir.join(format!("tree.{i}.json"));
            let tree: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            check(name, &tree, &clipboard, &parsed["asserts"][index])
        })
        .collect()
}

#[test]
fn every_script_holds() {
    let runs: Vec<(String, Vec<usize>)> = documented()
        .into_iter()
        .chain(PROSE.iter().map(|name| name.to_string()))
        // `EDITOR_SCRIPTS=a,b cargo test --test editor` runs only those scripts.
        .filter(|name| {
            std::env::var("EDITOR_SCRIPTS")
                .map_or(true, |only| only.split(',').any(|wanted| wanted == name))
        })
        .flat_map(|name| runs(&name).into_iter().map(move |run| (name.clone(), run)))
        .collect();
    let queue = std::sync::Mutex::new(runs);
    let failures = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get().min(8)) {
            scope.spawn(|| {
                loop {
                    let Some((name, indices)) = queue.lock().unwrap().pop() else {
                        return;
                    };
                    let failed = run_script(&name, &indices);
                    failures.lock().unwrap().extend(failed);
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_script_exists_only_for_a_row_or_a_named_purpose() {
    let known = documented();
    for entry in std::fs::read_dir(SCRIPTS).unwrap() {
        let name = entry.unwrap().path();
        if name.extension().is_some_and(|ext| ext == "json") {
            let stem = name.file_stem().unwrap().to_str().unwrap();
            assert!(
                known.contains(stem) || PROSE.contains(&stem),
                "{stem} is not run by any test"
            );
        }
    }
}
