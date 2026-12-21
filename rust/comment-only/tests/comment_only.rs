use comment_only::{classify_diff, classify_git, is_comment_only_file};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    #[allow(
        clippy::expect_used,
        reason = "test fixture setup; an error fails the test"
    )]
    fn new(prefix: &str) -> Self {
        let n = NEXT_TEMP.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!("{prefix}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[allow(
    clippy::expect_used,
    reason = "test fixture helper; an error fails the test"
)]
fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn check(path: &str, before: &str, after: &str) -> bool {
    is_comment_only_file(path, before, after)
}

#[test]
fn rust_comments_only() {
    let base = [
        "// module note",
        "//// Not a doc comment",
        "pub const N: usize = 2; // trailing",
        "/* outer /* inner */ still comment */",
        "pub fn f<'a>(s: &'a str) -> char {",
        "    let raw = r#\"// not a comment /* nor this */\"#;",
        "    let plain = \"// string\";",
        "    let _ = '\\''; // char",
        "    _ = s; raw.len() + plain.len();",
        "    '/'",
        "}",
        "",
    ]
    .join("\n");
    let edited = [
        "// module note rewritten",
        "//// Not a doc comment, reflowed",
        "pub const N: usize = 2; // gone",
        "",
        "pub fn f<'a>(s: &'a str) -> char {",
        "    let raw = r#\"// not a comment /* nor this */\"#;",
        "    let plain = \"// string\";",
        "    let _ = '\\'';",
        "    _ = s; raw.len() + plain.len();",
        "    '/'",
        "}",
        "",
    ]
    .join("\n");
    assert!(check("rust/x.rs", &base, &edited));
    assert!(!check(
        "rust/x.rs",
        &base,
        &base.replace("// not a comment", "// changed")
    ));
    assert!(!check(
        "rust/x.rs",
        &base,
        &base.replace("\"// string\"", "\"// changed\"")
    ));
    assert!(!check(
        "rust/x.rs",
        &base,
        &base.replace("let _ = '\\'';", "let _ = 'x';")
    ));
    assert!(!check(
        "rust/x.rs",
        &base,
        &base.replace("N: usize = 2", "N: usize = 3")
    ));
}

#[test]
fn js_ts_comments_only() {
    let base = [
        "// line comment",
        "/** block comment */",
        "const t = `// not a comment ${1 + 2} /* not this */`;",
        "const r = /[/*]/g;",
        "const q = /a\\//;",
        "const d = a / b; // trailing comment",
        "const s = '// string';",
        "export { t, r, q, d, s };",
        "",
    ]
    .join("\n");
    let edited = [
        "// line comment reflowed",
        "",
        "const t = `// not a comment ${1 + 2} /* not this */`;",
        "const r = /[/*]/g;",
        "const q = /a\\//;",
        "const d = a / b;",
        "const s = '// string';",
        "export { t, r, q, d, s };",
        "",
    ]
    .join("\n");
    assert!(check("frontend/x.ts", &base, &edited));
    assert!(!check(
        "frontend/x.ts",
        &base,
        &base.replace("/[/*]/g", "/[/*]+/g")
    ));
    assert!(!check(
        "frontend/x.ts",
        &base,
        &base.replace("a / b", "a / c")
    ));
    assert!(!check(
        "frontend/x.ts",
        &base,
        &base.replace("/* not this */", "/* changed */")
    ));
    assert!(!check(
        "frontend/x.ts",
        &base,
        &base.replace("'// string'", "'// changed'")
    ));
    assert!(!check(
        "frontend/x.ts",
        &base,
        &base.replace("1 + 2", "1 + 3")
    ));
}

#[test]
fn svelte_comments_only() {
    let base = [
        "<script lang=\"ts\">",
        "  // script comment",
        "  let x = $state(1);",
        "</script>",
        "",
        "<!-- markup comment -->",
        "<p>{x}</p>",
        "<style>",
        "  /* style comment */",
        "  p { color: red; }",
        "</style>",
        "",
    ]
    .join("\n");
    let edited = [
        "<script lang=\"ts\">",
        "  // reflowed script comment",
        "  let x = $state(1);",
        "</script>",
        "",
        "<!-- markup comment reflowed -->",
        "<p>{x}</p>",
        "<style>",
        "  /* reflowed style comment */",
        "  p { color: red; }",
        "</style>",
        "",
    ]
    .join("\n");
    assert!(check("frontend/src/App.svelte", &base, &edited));
    assert!(!check(
        "frontend/src/App.svelte",
        &base,
        &base.replace("$state(1)", "$state(2)")
    ));
    assert!(!check(
        "frontend/src/App.svelte",
        &base,
        &base.replace("color: red", "color: blue")
    ));
    let commented = "<script>\n// one\n</script>\n<!-- <script>not code</script> -->\n";
    assert!(check(
        "frontend/src/App.svelte",
        commented,
        "<script>\n// two\n</script>\n<!-- changed -->\n"
    ));
}

#[test]
fn other_languages_and_config_files() {
    assert!(check(
        "frontend/a.css",
        "/* a */\np { content: \"/* x */\"; }\n",
        "/* b */\np { content: \"/* x */\"; }\n"
    ));
    assert!(!check(
        "frontend/a.css",
        "p { content: \"/* x */\"; }\n",
        "p { content: \"/* changed */\"; }\n"
    ));
    assert!(check(
        "deploy/cloudflare-web/wrangler.jsonc",
        "// a\n{ \"name\": \"x\" }\n",
        "{ \"name\": \"x\" } // b\n"
    ));
    assert!(!check(
        "deploy/cloudflare-web/wrangler.jsonc",
        "{ \"name\": \"x\" }\n",
        "{ \"name\": \"y\" }\n"
    ));

    let toml = "# top\nname = \"x\" # trailing\nmulti = \"\"\"\n# data\n\"\"\"\n";
    assert!(check(
        "rust/Cargo.toml",
        toml,
        "name = \"x\"\nmulti = \"\"\"\n# data\n\"\"\"\n"
    ));
    assert!(!check(
        "rust/Cargo.toml",
        toml,
        "name = \"y\"\nmulti = \"\"\"\n# data\n\"\"\"\n"
    ));
    assert!(!check(
        "rust/Cargo.toml",
        toml,
        &toml.replace("# data", "# changed")
    ));

    let yaml = "key: value # note\nquoted: \"# not a comment\"\nblock: |\n  # data\n  line\n";
    assert!(check(
        "a.yml",
        yaml,
        "key: value\nquoted: \"# not a comment\"\nblock: |\n  # data\n  line\n"
    ));
    assert!(!check(
        "a.yml",
        yaml,
        &yaml.replace("key: value", "key: other")
    ));
    assert!(!check("a.yml", yaml, &yaml.replace("# data", "# changed")));
    assert!(!check("a.yml", yaml, &yaml.replace("  line", "    line")));

    let unit = "# header\n; second\n[Service]\nExecStart=/bin/true\n";
    assert!(check(
        "deploy/systemd/x.service",
        unit,
        "[Service]\nExecStart=/bin/true\n"
    ));
    assert!(!check(
        "deploy/systemd/x.service",
        unit,
        &unit.replace("/bin/true", "/bin/false")
    ));

    let caddy = "# comment\n:8080 {\n  respond \"a # b\"\n}\n";
    assert!(check(
        "deploy/caddy/Caddyfile",
        caddy,
        ":8080 {\n  respond \"a # b\"\n}\n"
    ));
    assert!(!check(
        "deploy/caddy/Caddyfile",
        caddy,
        &caddy.replace("a # b", "a # c")
    ));

    let ignore = "# comment\n/node_modules/\n\\#literal\n";
    assert!(check(".gitignore", ignore, "/node_modules/\n\\#literal\n"));
    assert!(!check(
        ".gitignore",
        ignore,
        "/node_modules/\n/dist/\n\\#literal\n"
    ));
}

#[test]
fn shell_comments_only() {
    let base = "#!/usr/bin/env bash\n\
# header\n\
set -euo pipefail\n\
echo $# \"a # b\" 'c # d' foo#bar\n\
value=\"$(printf '%s' \"$1\" \\\n\
  | tr -d '\"') \" # trailing\n\
cat <<EOF\n\
# data\n\
EOF\n";
    let base = base.replace("'\"') \" # trailing", "'\"')\" # trailing");
    let edited = base
        .replace("# header", "# changed header")
        .replace(" # trailing", "");
    assert!(check("deploy/bin/x.sh", &base, &edited));
    assert!(!check(
        "deploy/bin/x.sh",
        &base,
        &base.replace("#!/usr/bin/env bash", "#!/bin/sh")
    ));
    assert!(!check(
        "deploy/bin/x.sh",
        &base,
        &base.replace("echo $#", "echo $1")
    ));
    assert!(!check(
        "deploy/bin/x.sh",
        &base,
        &base.replace("foo#bar", "foo#baz")
    ));
    assert!(!check(
        "deploy/bin/x.sh",
        &base,
        &base.replace("# data", "# changed")
    ));
    assert!(check(
        "deploy/bin/x.sh",
        "cat <<<\"$x\" # c\n",
        "cat <<<\"$x\"\n"
    ));
    assert!(check(
        "deploy/bin/x.sh",
        "x=\"$(echo a # c\n)\"\n",
        "x=\"$(echo a\n)\"\n"
    ));
}

#[test]
fn directive_comments_are_code() {
    let cases = [
        ("a.test.ts", "// @ts-nocheck"),
        ("a.ts", "// @ts-expect-error"),
        ("a.ts", "/// <reference types=\"vite/client\" />"),
        ("a.ts", "// @vitest-environment jsdom"),
        ("a.ts", "// eslint-disable-next-line no-console"),
        ("a.ts", "/*! notice */"),
        ("a.ts", "/* @license MIT */"),
        (
            "a.svelte",
            "<!-- svelte-ignore a11y_no_static_element_interactions -->",
        ),
        ("a.css", "/* stylelint-disable */"),
        ("a.rs", "// SAFETY: the handle outlives the call"),
        ("a.sh", "# shellcheck disable=SC2086"),
    ];
    for (path, directive) in cases {
        let with = format!("{directive}\n\n");
        assert!(!check(path, &with, "\n\n"), "removed: {directive}");
        assert!(!check(path, "\n\n", &with), "added: {directive}");
        assert!(check(path, &with, &with), "unchanged: {directive}");
    }
}

#[test]
fn rust_doc_comments_are_code() {
    for (before, after) in [
        (
            "fn f() {\n    g();\n    // tail\n}\n",
            "fn f() {\n    g();\n    /// tail\n}\n",
        ),
        (
            "fn f() {}\n// x\nfn g() {}\n",
            "fn f() {}\n//! x\nfn g() {}\n",
        ),
        (
            "/// - a\n///   b\nfn f() {}\n",
            "/// - a\n/// b\nfn f() {}\n",
        ),
        ("/** a\n\n b */\nfn f() {}\n", "/** a\n b */\nfn f() {}\n"),
        ("/* a */\nfn f() {}\n", "/** a */\nfn f() {}\n"),
    ] {
        assert!(!check("a.rs", before, after), "{after}");
    }
    assert!(check("a.rs", "/**/\nfn f() {}\n", "/* x */\nfn f() {}\n"));
}

#[test]
fn directives_keep_their_place_while_prose_beside_them_moves() {
    let base = "// prose\n// @ts-expect-error\na();\nb();\n";
    assert!(check(
        "a.ts",
        base,
        "// other\n// longer prose\n// @ts-expect-error\na();\nb();\n"
    ));
    assert!(!check(
        "a.ts",
        base,
        "// prose\na();\n// @ts-expect-error\nb();\n"
    ));
}

#[test]
fn every_line_of_a_licence_notice_is_code() {
    for base in [
        "/*!\n * Copyright A\n */\nf();\n",
        "/*\n * Copyright A\n * @license MIT\n */\nf();\n",
    ] {
        assert!(!check("a.ts", base, &base.replace("Copyright A", "A")));
    }
    let prose = "/*\n * Prose A\n */\nf();\n";
    assert!(check("a.ts", prose, &prose.replace("Prose A", "B")));
}

#[test]
fn unsupported_and_line_endings_fail_closed() {
    assert!(!check("docs/ci.md", "# a\n", "# b\n"));
    assert!(!check("frontend/public/market.json", "{}\n", "{}\n"));
    assert!(!check("bin/tool", "#!/bin/sh\n# a\n", "#!/bin/sh\n# b\n"));
    assert!(!check(
        "rust/x.rs",
        "// a\nfn f() {}\n",
        "// a\r\nfn f() {}\r\n"
    ));
    assert!(check("rust/x.rs", "fn f() {}\n", "fn f() {}\n"));
}

#[allow(
    clippy::expect_used,
    reason = "test fixture helper; an error fails the test"
)]
fn make_repo(files: &[(&str, &str)]) -> TempDir {
    let dir = TempDir::new("comment-only");
    git(dir.path(), &["init", "-q"]);
    git(dir.path(), &["config", "user.email", "test@example.com"]);
    git(dir.path(), &["config", "user.name", "Test"]);
    for (path, content) in files {
        let full = dir.path().join(path);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).expect("parent");
        }
        fs::write(full, content).expect("write fixture");
    }
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-q", "-m", "base"]);
    dir
}

fn commit_all(dir: &Path, message: &str) {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", message]);
}

#[test]
fn classify_diff_checks_code_and_file_operations() {
    let dir = make_repo(&[
        ("rust/a.rs", "// a\npub fn f() {}\n"),
        ("README.md", "readme\n"),
    ]);
    let path = dir.path();
    fs::write(path.join("rust/a.rs"), "// b\npub fn f() {}\n").expect("edit");
    commit_all(path, "comments");
    assert!(classify_diff(path, "HEAD~1", "HEAD").comment_only);

    fs::write(path.join("rust/a.rs"), "// b\npub fn g() {}\n").expect("edit");
    commit_all(path, "code");
    assert!(!classify_diff(path, "HEAD~1", "HEAD").comment_only);

    fs::write(path.join("rust/new.rs"), "// new\n").expect("add");
    commit_all(path, "added");
    assert!(!classify_diff(path, "HEAD~1", "HEAD").comment_only);

    fs::rename(path.join("rust/new.rs"), path.join("rust/renamed.rs")).expect("rename");
    commit_all(path, "rename");
    assert!(!classify_diff(path, "HEAD~1", "HEAD").comment_only);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(path.join("rust/a.rs"))
            .expect("metadata")
            .permissions();
        perms.set_mode(0o755);
        fs::set_permissions(path.join("rust/a.rs"), perms).expect("chmod");
        commit_all(path, "mode");
        assert!(!classify_diff(path, "HEAD~1", "HEAD").comment_only);
    }

    assert!(!classify_diff(path, "HEAD", "HEAD").comment_only);
}

#[test]
fn binary_files_fail_closed() {
    let dir = make_repo(&[("frontend/a.ts", "// a\nconst x = 1;\n")]);
    let path = dir.path();
    fs::write(path.join("frontend/a.ts"), [0x2f, 0x2f, 0x20, 0x00, 0x0a]).expect("binary");
    commit_all(path, "binary");
    assert!(!classify_diff(path, "HEAD~1", "HEAD").comment_only);
}

#[test]
fn cli_style_fetch_resolves_a_shallow_checkout() {
    let source = make_repo(&[("rust/a.rs", "// a\npub fn f() {}\n")]);
    fs::write(source.path().join("rust/a.rs"), "// b\npub fn f() {}\n").expect("edit");
    commit_all(source.path(), "comments");
    let base = git(source.path(), &["rev-parse", "HEAD~1"])
        .trim()
        .to_string();
    let head = git(source.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_string();

    let other = TempDir::new("comment-only-shallow");
    git(other.path(), &["init", "-q"]);
    let remote = source.path().to_string_lossy().to_string();
    git(other.path(), &["remote", "add", "origin", &remote]);
    let result = classify_git(other.path(), &base, &head, None, None);
    assert!(result.comment_only);
}
