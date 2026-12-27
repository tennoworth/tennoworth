//! The problem history must not be able to hold text, and only the opt-in sender
//! may take anything from it. The types enforce most of that; this reads the
//! sources for what they cannot: no network code in the recorder, no text field
//! in anything written to the file or sent, and nothing sent but the closed
//! codes, a coarse count, the app version and the system.

#![cfg(test)]

use std::collections::BTreeSet;
use std::path::Path;
use syn::visit::Visit;

const NETWORK: &[&str] = &[
    "reqwest",
    "wfm_client",
    "std::net",
    "tokio::net",
    "TcpStream",
    "UdpSocket",
    "tungstenite",
    "hyper",
    "tauri",
    "telemetry::",
    "process::Command",
];
/// Holds bytes, but only `rust/<our crate>/src/....rs` gets in: see its tests.
const LOCATION: (&str, &str) = ("CrashLocation", "u8");
/// Random bytes, made in the sender and used for one report.
const TOKEN: (&str, &str) = ("Token", "u8");
const SENDER: &str = "src/services/telemetry/problems.rs";
const PLAIN: &[&str] = &["bool", "u16", "u32", "i64", "Vec", "Option"];

fn sources() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/services/diagnostics");
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| {
            assert!(path.is_file(), "teach this gate about {}", path.display());
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read_to_string(&path).unwrap())
        })
        .collect();
    files.sort();
    files
}

/// The source without its test module, which does not ship. Only one that ends
/// the file is left out, so code after it is still read.
fn shipped(source: &str) -> &str {
    let Some((code, tests)) = source.split_once("\n#[cfg(test)]\nmod tests {\n") else {
        return source;
    };
    let ends_the_file =
        tests.lines().filter(|line| *line == "}").count() == 1 && tests.trim_end().ends_with("\n}");
    if ends_the_file {
        code
    } else {
        source
    }
}

fn network_uses(source: &str) -> Vec<&'static str> {
    let code: String = shipped(source)
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .map(|line| format!("{line}\n"))
        .collect::<String>();
    NETWORK
        .iter()
        .chain(&["wfm_trading"])
        .filter(|name| code.contains(**name))
        .copied()
        .collect()
}

/// Every type that can be serialized, with the names its fields use.
#[derive(Default)]
struct Written {
    derived: BTreeSet<String>,
    manual: BTreeSet<String>,
    fields: Vec<(String, BTreeSet<String>)>,
}

struct Names(BTreeSet<String>);

impl<'ast> Visit<'ast> for Names {
    fn visit_path_segment(&mut self, segment: &'ast syn::PathSegment) {
        self.0.insert(segment.ident.to_string());
        syn::visit::visit_path_segment(self, segment);
    }
}

impl Written {
    fn add(&mut self, name: &syn::Ident, attrs: &[syn::Attribute], fields: Vec<&syn::Field>) {
        let derives = attrs.iter().any(|attr| {
            let mut names = Names(BTreeSet::new());
            attr.path().is_ident("derive")
                && attr
                    .parse_args_with(
                        syn::punctuated::Punctuated::<syn::Path, syn::Token![,]>::parse_terminated,
                    )
                    .is_ok_and(|paths| {
                        paths.iter().for_each(|path| names.visit_path(path));
                        names.0.contains("Serialize")
                    })
        });
        if derives {
            self.derived.insert(name.to_string());
        }
        let mut used = Names(BTreeSet::new());
        for field in fields {
            used.visit_type(&field.ty);
        }
        self.fields.push((name.to_string(), used.0));
    }
}

impl<'ast> Visit<'ast> for Written {
    fn visit_item_struct(&mut self, item: &'ast syn::ItemStruct) {
        self.add(&item.ident, &item.attrs, item.fields.iter().collect());
    }

    fn visit_item_enum(&mut self, item: &'ast syn::ItemEnum) {
        let fields = item.variants.iter().flat_map(|v| v.fields.iter()).collect();
        self.add(&item.ident, &item.attrs, fields);
    }

    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        let serializes = item
            .trait_
            .as_ref()
            .and_then(|(path, _)| path.segments.last())
            .is_some_and(|segment| segment.ident == "Serialize");
        if serializes {
            let mut names = Names(BTreeSet::new());
            names.visit_type(&item.self_ty);
            self.manual.extend(names.0);
        }
    }
}

/// Serializable types, and `Problem`, whose fields are not numbers, flags,
/// lists, or other serializable types from the same module.
fn text_fields(sources: &[&str]) -> Vec<String> {
    let mut written = Written::default();
    for source in sources {
        written.visit_file(&syn::parse_file(source).unwrap());
    }
    let types: BTreeSet<_> = written.derived.union(&written.manual).cloned().collect();
    written
        .fields
        .iter()
        .filter(|(name, _)| types.contains(name) || name == "Problem")
        .flat_map(|(name, used)| {
            used.iter()
                .filter(|used| !PLAIN.contains(&used.as_str()) && !types.contains(*used))
                .filter(|used| ![LOCATION, TOKEN].contains(&(name.as_str(), used.as_str())))
                .map(move |used| format!("{name}: {used}"))
        })
        .collect()
}

#[test]
fn the_history_has_no_network_code() {
    let sources = sources();
    assert!(sources.len() >= 3, "found {}", sources.len());
    for (name, source) in &sources {
        assert_eq!(network_uses(source), Vec::<&str>::new(), "{name}");
    }
}

#[test]
fn nothing_written_can_hold_text() {
    let sources = sources();
    let texts: Vec<_> = sources.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(text_fields(&texts), Vec::<String>::new());
}

fn sender() -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(SENDER)).unwrap()
}

fn code_of(source: &str) -> String {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .map(|line| format!("{line}\n"))
        .collect()
}

#[test]
fn nothing_sent_can_hold_text() {
    let mut sources: Vec<_> = sources().into_iter().map(|(_, text)| text).collect();
    sources.push(sender());
    let texts: Vec<_> = sources.iter().map(String::as_str).collect();
    assert_eq!(text_fields(&texts), Vec::<String>::new());
}

/// A field added to either type needs a new consent and a new contract first.
#[test]
fn a_report_has_exactly_the_agreed_fields() {
    let file = syn::parse_file(&sender()).unwrap();
    let fields = |name: &str| -> Vec<String> {
        file.items
            .iter()
            .find_map(|item| match item {
                syn::Item::Struct(item) if item.ident == name => Some(
                    item.fields
                        .iter()
                        .map(|field| field.ident.as_ref().unwrap().to_string())
                        .collect(),
                ),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(
        fields("Report"),
        ["v", "token", "version", "os", "problems"]
    );
    assert_eq!(fields("Reported"), ["code", "count"]);
}

#[test]
fn the_sender_posts_one_typed_report_and_reads_no_detail() {
    let code = code_of(&sender());
    assert_eq!(code.matches(".json(").count(), 1);
    assert!(code.contains(".json(report)"));
    assert!(code.contains("report: &Report,"));
    for detail in [
        "location",
        "http_status",
        "json!",
        ".header(",
        ".query(",
        "format!(",
    ] {
        assert!(!code.contains(detail), "{detail}");
    }
}

/// The sender is the only code outside the recorder and its Settings commands
/// that reads the history.
#[test]
fn only_settings_and_the_sender_read_the_history() {
    fn walk(dir: &Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|ext| ext == "rs")
                && code_of(&std::fs::read_to_string(&path).unwrap())
                    .contains("diagnostics::history")
            {
                let root = Path::new(env!("CARGO_MANIFEST_DIR"));
                let name = path.strip_prefix(root).unwrap().to_string_lossy();
                found.push(name.replace('\\', "/"));
            }
        }
    }
    let mut found = Vec::new();
    walk(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut found,
    );
    found.sort();
    assert_eq!(found, ["src/commands/diagnostics.rs", SENDER]);
}

/// The service refuses a report with a code it does not know, so a new code is
/// added to the shared list, and to the service, first.
#[test]
fn the_service_knows_every_code() {
    let sources = sources();
    let (_, codes) = sources.iter().find(|(name, _)| name == "codes.rs").unwrap();
    let file = syn::parse_file(codes).unwrap();
    let here: BTreeSet<String> = file
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Enum(item) if item.ident == "ProblemCode" => Some(&item.variants),
            _ => None,
        })
        .unwrap()
        .iter()
        .map(|variant| {
            let mut name = String::new();
            for c in variant.ident.to_string().chars() {
                if c.is_uppercase() && !name.is_empty() {
                    name.push('_');
                }
                name.extend(c.to_lowercase());
            }
            name
        })
        .collect();
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/diagnostics-report.json"
    ))
    .unwrap();
    let shared: BTreeSet<String> = fixture["codes"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|codes| codes.as_array().unwrap())
        .map(|code| code.as_str().unwrap().to_string())
        .collect();
    assert_eq!(here, shared);
}

#[test]
fn the_only_way_in_takes_a_problem() {
    let sources = sources();
    let (_, module) = sources.iter().find(|(name, _)| name == "mod.rs").unwrap();
    assert!(module.contains("pub fn record(problem: Problem) {"));
}

/// The module writes through `atomic_file`, which the gate allows only because
/// it reaches nothing beyond `std`. A dependency there would reach in here.
#[test]
fn the_file_writer_depends_on_std_only() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../atomic-file/Cargo.toml");
    let manifest = std::fs::read_to_string(manifest).unwrap();
    for line in manifest.lines().map(str::trim) {
        assert!(
            !(line.starts_with('[') && line.contains("dependencies")),
            "atomic-file grew a dependency table: {line}"
        );
    }
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../atomic-file/src/lib.rs");
    let source = std::fs::read_to_string(source).unwrap();
    assert_eq!(network_uses(&source), Vec::<&str>::new());
}

#[test]
fn the_gate_sees_what_it_forbids() {
    assert_eq!(network_uses("use reqwest::Client;"), ["reqwest"]);
    assert_eq!(network_uses("wfm_trading::http::get()"), ["wfm_trading"]);
    // No crate that can reach the network is excused, its file helpers included.
    assert_eq!(
        network_uses("wfm_trading::platform::write_restricted(path, bytes)"),
        ["wfm_trading"]
    );
    assert!(network_uses("atomic_file::write(path, bytes, Access::Private)").is_empty());
    let tests = "\n#[cfg(test)]\nmod tests {\n    use reqwest::Client;\n}\n";
    assert!(network_uses(tests).is_empty());
    assert_eq!(network_uses(&format!("use reqwest;{tests}")), ["reqwest"]);
    for after in [
        "fn f() { reqwest::get() }",
        "mod x {\n    use reqwest;\n}\n",
    ] {
        assert_eq!(network_uses(&format!("{tests}{after}")), ["reqwest"]);
    }
    for (source, found) in [
        ("#[derive(Serialize)] struct A { b: String }", "A: String"),
        (
            "#[derive(Clone, serde::Serialize)] struct A { b: Option<PathBuf> }",
            "A: PathBuf",
        ),
        ("struct A(Box<str>); impl Serialize for A {}", "A: Box"),
        ("enum Problem { A { why: String } }", "Problem: String"),
        ("#[derive(Serialize)] struct A { b: [u8; 96] }", "A: u8"),
    ] {
        assert!(
            text_fields(&[source]).contains(&found.to_string()),
            "{source}"
        );
    }
    let fine = "#[derive(Serialize)] struct A { b: Vec<B>, c: u32 } \
                #[derive(Serialize)] enum B { C } struct Other { path: PathBuf }";
    assert!(text_fields(&[fine]).is_empty());
}

/// The typed diagnostic fields that cross IPC beside an error message carry
/// only a fixed category and a numeric status. This reads the contract sources
/// because those types live outside `services/diagnostics`.
#[test]
fn typed_error_fields_carry_no_text() {
    fn is_text_type(ty: &syn::Type) -> bool {
        let mut names = Names(BTreeSet::new());
        names.visit_type(ty);
        names.0.iter().any(|name| name == "String" || name == "str")
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = std::fs::read_to_string(root.join("src/contracts/command_error.rs")).unwrap();
    let file = syn::parse_file(&source).unwrap();
    let mut saw_cmd = false;
    let mut saw_category = false;
    for item in &file.items {
        match item {
            syn::Item::Struct(item) if item.ident == "CmdError" => {
                saw_cmd = true;
                for field in &item.fields {
                    let name = field.ident.as_ref().unwrap().to_string();
                    // `code` and `message` are the visible error, never written
                    // to feedback as text; every other field must stay typed.
                    if name == "code" || name == "message" {
                        continue;
                    }
                    assert!(!is_text_type(&field.ty), "CmdError.{name} holds text");
                }
            }
            syn::Item::Enum(item) if item.ident == "ErrorCategory" => {
                saw_category = true;
                for variant in &item.variants {
                    assert!(
                        variant.fields.is_empty(),
                        "ErrorCategory::{} has fields",
                        variant.ident
                    );
                }
            }
            _ => {}
        }
    }
    assert!(saw_cmd && saw_category);

    let source = std::fs::read_to_string(root.join("src/services/inventory/auto_scan.rs")).unwrap();
    let file = syn::parse_file(&source).unwrap();
    let mut saw_detail = false;
    for item in &file.items {
        if let syn::Item::Struct(item) = item {
            if item.ident != "FailureDetail" {
                continue;
            }
            saw_detail = true;
            for field in &item.fields {
                let name = field.ident.as_ref().unwrap().to_string();
                assert!(!is_text_type(&field.ty), "FailureDetail.{name} holds text");
            }
        }
    }
    assert!(saw_detail);
}
