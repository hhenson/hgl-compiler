//! The HTML API site through the driver, including SDOC-7, SDOC-8 and SDOC-10.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::tempdir;

const API: &str = hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/doc_html/source/api.hgl");

const TYPES: &str =
    hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/doc_html/source/types.hgl");

fn input(directory: &Path, line_end: &str) {
    fs::create_dir_all(directory).unwrap();
    for (name, source) in [("api.hgl", API), ("types.hgl", TYPES)] {
        fs::write(directory.join(name), source.replace('\n', line_end)).unwrap();
    }
}

fn write_site(directory: &Path, source: &Path, extra: &[&str]) -> PathBuf {
    let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .current_dir(directory)
        .arg("doc")
        .arg(source)
        .args(extra)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    directory.join("hgl-doc")
}

fn snapshot(directory: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn collect(root: &Path, directory: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect(root, &path, files);
            } else {
                files.insert(
                    path.strip_prefix(root).unwrap().to_owned(),
                    fs::read(&path).unwrap(),
                );
            }
        }
    }
    let mut files = BTreeMap::new();
    collect(directory, directory, &mut files);
    files
}

fn hrefs(html: &str) -> impl Iterator<Item = &str> {
    html.split("href=\"")
        .skip(1)
        .filter_map(|tail| tail.split_once('"').map(|(href, _)| href))
}

fn internal_link_targets_exist(directory: &Path, files: &BTreeMap<PathBuf, Vec<u8>>) {
    for (filename, bytes) in files {
        if filename
            .extension()
            .is_none_or(|extension| extension != "html")
        {
            continue;
        }
        let page = directory.join(filename);
        let html = std::str::from_utf8(bytes).unwrap();
        let scripts = html
            .split("src=\"")
            .skip(1)
            .filter_map(|tail| tail.split_once('"').map(|(src, _)| src));
        let links = hrefs(html).filter(|href| {
            !href.split_once(':').is_some_and(|(scheme, _)| {
                scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
            })
        });
        for href in links.chain(scripts) {
            let (target, anchor) = href
                .split_once('#')
                .map_or((href, None), |(path, id)| (path, Some(id)));
            let target = if target.is_empty() {
                page.clone()
            } else {
                page.parent().unwrap().join(target)
            };
            assert!(
                target.is_file(),
                "{filename:?} links to a missing file: {href}"
            );
            if let Some(anchor) = anchor.filter(|anchor| !anchor.is_empty()) {
                let contents = fs::read_to_string(target).unwrap();
                assert!(
                    contents.contains(&format!("id=\"{anchor}\"")),
                    "{filename:?} links to a missing anchor: {href}"
                );
            }
        }
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn documentation_site_links_visible_declarations_and_web_destinations() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    input(&source, "\n");
    let site = write_site(root.path(), &source, &[]);
    let files = snapshot(&site);
    let index = fs::read_to_string(site.join("index.html")).unwrap();
    assert!(index.contains("guide.api") && index.contains("guide.types"));
    let api = fs::read_to_string(site.join("modules/mod-guide.api.html")).unwrap();
    assert!(api.contains("increment"));
    assert!(api.contains("The integer candidate.") && api.contains("The text candidate."));
    assert!(api.contains("<table") && api.contains("The options are evaluated once."));
    assert_eq!(api.matches("The input value.").count(), 1);
    assert!(api.contains("&lt;script&gt;") && !api.contains("<script>alert"));
    assert!(api.contains(
        "<a href=\"https://example.invalid/external\">External label</a> (<code>https://example.invalid/external</code>)"
    ));
    assert!(api.contains("External picture (<code>https://example.invalid/picture.png</code>)"));
    assert!(!api.contains("<img"));
    assert!(
        api.contains("<code>private_marker</code>")
            && !api.contains("Private implementation detail.")
    );
    assert!(api.contains("<th scope=\"col\">Default</th>"));
    assert!(api.contains("class=\"keyword\">assert"));
    assert!(api.contains("<h4><strong>Further reading</strong></h4>"));
    assert!(api.contains("$<code class=\"formula-inline\">shared</code>$"));
    assert!(api.contains("class=\"language-math\">a^2+b^2=c^2"));
    assert!(api.contains("class=\"language-mermaid\">graph LR; A --&gt; B"));
    assert!(api.contains("class=\"language-math\">\\badHglCommand{b}"));
    assert!(api.contains("class=\"language-mermaid\">not a diagram"));
    assert_eq!(
        hrefs(&api)
            .filter(|href| href.contains("mod-guide.types.html#"))
            .count(),
        4
    );
    assert!(api.contains("<code>value</code>") && api.contains("<code>hidden_elsewhere</code>"));
    internal_link_targets_exist(&site, &files);

    let private = root.path().join("private");
    write_site(
        root.path(),
        &source,
        &["--format", "html", "--out", "private", "--private"],
    );
    let api = fs::read_to_string(private.join("modules/mod-guide.api.html")).unwrap();
    assert!(api.contains("Private implementation detail."));
    assert!(hrefs(&api).any(|href| href == "#decl-private_marker"));
    assert_eq!(
        hrefs(&api)
            .filter(|href| href.contains("mod-guide.types.html#"))
            .count(),
        4,
        "a declaration private to another module remains outside this comment's scope"
    );
    internal_link_targets_exist(&private, &snapshot(&private));
}

/// SDOC-4: separate table columns preserve modes (FN-1, FN-15 and FN-16)
/// on names and keep both FN-8 pack marks with their types.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn documentation_site_shows_parameter_modes_and_packs() {
    let root = tempdir().unwrap();
    let source = root.path().join("parameters.hgl");
    fs::write(
        &source,
        concat!(
            "module parameters\n",
            "export const fn modes{const offset: i64 = 1}(const count: i64, var values: list<i64>) -> i64 => count + offset\n",
            "export const fn packs<...Names>(items: ...bool, fields: ...{Names}) -> i64 => 0\n",
            "export fn observe(ref input: i64) { when {} }\n",
        ),
    )
    .unwrap();
    let site = write_site(root.path(), &source, &[]);
    let page = fs::read_to_string(site.join("modules/mod-parameters.html")).unwrap();
    for (name, ty, default) in [
        ("const offset", "i64", "<code>1</code>"),
        ("const count", "i64", "—"),
        ("var values", "list&lt;i64&gt;", "—"),
        ("ref input", "i64", "—"),
        ("items", "...bool", "—"),
        ("fields", "...{Names}", "—"),
    ] {
        assert!(
            page.contains(&format!(
                "<th scope=\"row\"><code>{name}</code></th><td><code>{ty}</code></td><td>{default}</td>"
            )),
            "no table row for {name}: {ty}"
        );
    }
}

/// SDOC-7: Markdown destinations are visible, and only HTTP(S) link
/// labels carry external anchors.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn documentation_site_shows_markdown_destinations_as_text() {
    let root = tempdir().unwrap();
    let source = root.path().join("destinations.hgl");
    fs::write(
        &source,
        r#"module destinations

/** [**Web**](HTTPS://example.invalid/page?x=1&y=2)

[`home`](http://example.invalid/home)

[Relative](../guide)
[Fragment](#fragment)
[Other](custom:inert)
[Script](javascript:inert)
[Data](data:text/plain,inert)
[Quoted](<https://example.invalid/"q">)

[![Picture](https://example.invalid/picture.png)](https://example.invalid/gallery)
*/
export const fn home() -> i64 => 1
"#,
    )
    .unwrap();
    let site = write_site(root.path(), &source, &[]);
    let page = fs::read_to_string(site.join("modules/mod-destinations.html")).unwrap();
    assert!(page.contains(concat!(
        "<a href=\"HTTPS://example.invalid/page?x=1&amp;y=2\"><strong>Web</strong></a> ",
        "(<code>HTTPS://example.invalid/page?x=1&amp;y=2</code>)",
    )));
    assert!(page.contains(concat!(
        "<a href=\"http://example.invalid/home\"><code>home</code></a> ",
        "(<code>http://example.invalid/home</code>)",
    )));
    assert!(page.contains(concat!(
        "<a href=\"https://example.invalid/gallery\">Picture</a> ",
        "(<code>https://example.invalid/picture.png</code>) ",
        "(<code>https://example.invalid/gallery</code>)",
    )));
    assert!(page.contains("(<code>https://example.invalid/&quot;q&quot;</code>)"));
    assert!(!page.contains("<img"));
    for (label, destination) in [
        ("Relative", "../guide"),
        ("Fragment", "#fragment"),
        ("Other", "custom:inert"),
        ("Script", "javascript:inert"),
        ("Data", "data:text/plain,inert"),
    ] {
        assert!(page.contains(&format!("{label} (<code>{destination}</code>)")));
        assert!(!hrefs(&page).any(|href| href == destination));
    }
}

/// SDOC-4 and SDOC-7: initializer blocks stay in signatures, and the
/// parameter table and section headings use the extracted Markdown.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn site_renders_initializer_headers_and_entry_markdown() {
    let root = tempdir().unwrap();
    let source = root.path().join("extraction.hgl");
    fs::write(
        &source,
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/doc_extraction.hgl"),
    )
    .unwrap();
    let site = write_site(root.path(), &source, &["--private"]);
    let page = fs::read_to_string(site.join("modules/mod-extraction_check.html")).unwrap();
    for signature in [
        "export const answer: i64 = { 42 }",
        "count: i64 = { 42 }",
        "export const fn closed_header() -&gt; i64",
        "test named_header",
    ] {
        assert!(page.contains(&format!(
            "<pre class=\"signature\"><code>{signature}</code></pre>"
        )));
    }
    assert!(page.contains("<p>First paragraph.</p>"));
    assert!(page.contains("<th>Key</th><th>Value</th>"));
    assert!(page.contains("<li>Item"));
    assert_eq!(page.matches("data-example=\"shown\"").count(), 1);
    assert!(!page.contains("data-example=\"runnable\""));
    assert!(page.contains("<p>Last paragraph.</p>"));
    for heading in ["Options", "Rules", "Status", "Notes for display", "Notes"] {
        assert!(page.contains(&format!("<h4>{heading}</h4>")));
    }
    assert!(page.contains("<p>A custom section.</p>"));
    assert!(page.contains("<p>The same-line heading remains prose in the model.</p>"));
    assert!(!page.contains("<h4>Examples</h4>"));

    let opening = root.path().join("opening.hgl");
    fs::write(
        &opening,
        r#"module opening_html

/** Examples:
    ~~~hgl
    assert false
    ~~~
*/
export const fenced_opening: i64 = 1

/** Custom phrase:
    Opening summary.

Notes:
    Genuine later **Markdown** section.
*/
export const custom_opening: i64 = 2

/** Modes for display.
- modes:
    - fast

    - slow
*/
export const listed_opening: i64 = 3
"#,
    )
    .unwrap();
    let opening_site = write_site(root.path(), &opening, &[]);
    let opening_page =
        fs::read_to_string(opening_site.join("modules/mod-opening_html.html")).unwrap();
    assert_eq!(opening_page.matches("data-example=\"shown\"").count(), 1);
    assert!(!opening_page.contains("data-example=\"runnable\""));
    assert!(!opening_page.contains("<h4>Examples</h4>"));
    assert!(opening_page.contains("<p>Examples:</p>"));
    assert!(opening_page.contains("<p>Custom phrase:\nOpening summary.</p>"));
    assert!(opening_page.contains("<h4>Notes</h4>"));
    assert!(opening_page.contains("<strong>Markdown</strong>"));
    // SDOC-7: both items belong to the same inner list after the summary.
    let (_, list) = opening_page.split_once("fast").unwrap();
    let (items, _) = list.split_once("</ul>").unwrap();
    assert!(items.contains("slow"), "{opening_page}");
}

/// SDOC-3 and SDOC-7: generated titles and Markdown use the containing
/// module, part, article, or section to set their heading levels.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn documentation_headings_follow_their_containing_outline() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    fs::create_dir(&source).unwrap();
    fs::write(
        source.join("main.hgl"),
        r#"/** # Module overview */
module outline

/**
# Public overview

Public details
--------------

Notes:
    # Public note

    ~~~text
    # Literal source
    ~~~
*/
export operator echo<T>(value: T) -> T

/**
# Candidate overview

Type Args:
    T: The input type.

Args:
    value: The input value.

        # Argument detail

Returns:
    # Return detail

    More detail
    -----------

Examples:
    ~~~hgl
    assert true
    ~~~
*/
impl const fn echo<T>(value: T) -> T => value

export struct Packet {
    /**
    Member prose.

    **Member note**:
        # Member detail
    */
    value: i64
}
"#,
    )
    .unwrap();
    fs::write(
        source.join("extra.hgl"),
        "/** # Part overview */\nmodule outline part details\n",
    )
    .unwrap();
    let site = write_site(root.path(), &source, &[]);
    let page = fs::read_to_string(site.join("modules/mod-outline.html")).unwrap();
    for (level, label) in [
        (2, "Module overview"),
        (2, "Part details"),
        (3, "Part overview"),
        (4, "Public overview"),
        (5, "Public details"),
        (5, "Public note"),
        (4, "Candidates"),
        (5, "echo"),
        (6, "Candidate overview"),
        (6, "Type arguments"),
        (6, "Arguments"),
        (6, "Returns"),
        (6, "Examples"),
        (4, "Members"),
        (5, "value"),
        (6, "<strong>Member note</strong>"),
    ] {
        let heading = format!("<h{level}>{label}</h{level}>");
        assert!(page.contains(&heading), "Missing {heading}");
    }
    for (level, label) in [
        (7, "Argument detail"),
        (7, "Return detail"),
        (8, "More detail"),
        (7, "Member detail"),
    ] {
        let heading = format!("<div role=\"heading\" aria-level=\"{level}\">{label}</div>");
        assert!(page.contains(&heading), "Missing {heading}");
    }
    assert_eq!(page.matches("<h1>").count(), 1);
    assert!(page.contains("<code class=\"language-text\"># Literal source\n</code>"));
    assert!(page.contains("data-example=\"runnable\""));
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn site_bytes_do_not_depend_on_source_location_or_line_endings() {
    let lf = tempdir().unwrap();
    let crlf = tempdir().unwrap();
    let first_source = lf.path().join("source");
    let second_source = crlf.path().join("source");
    input(&first_source, "\n");
    input(&second_source, "\r\n");
    let first = write_site(lf.path(), &first_source, &[]);
    let second = write_site(crlf.path(), &second_source, &[]);
    assert_eq!(snapshot(&first), snapshot(&second));
}

#[test]
fn documentation_site_matches_the_golden_pages() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    input(&source, "\n");
    let site = write_site(root.path(), &source, &[]);
    for (path, expected) in [
        (
            "index.html",
            hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/doc_html/golden/index.html")
                .as_bytes(),
        ),
        (
            "modules/mod-guide.api.html",
            hgl_test_paths::fixture!(
                "crates/hgl_cli/tests/fixtures/doc_html/golden/mod-guide.api.html"
            )
            .as_bytes(),
        ),
        (
            "modules/mod-guide.types.html",
            hgl_test_paths::fixture!(
                "crates/hgl_cli/tests/fixtures/doc_html/golden/mod-guide.types.html"
            )
            .as_bytes(),
        ),
    ] {
        assert_eq!(fs::read(site.join(path)).unwrap(), expected, "{path}");
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn modules_that_differ_in_case_have_distinct_paths() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("upper.hgl"), "module guide.Types\n").unwrap();
    fs::write(source.join("lower.hgl"), "module guide.types\n").unwrap();
    let site = write_site(root.path(), &source, &[]);
    let index = fs::read_to_string(site.join("index.html")).unwrap();
    let upper = hrefs(&index)
        .find(|path| path.ends_with(".~54ypes.html"))
        .unwrap();
    let lower = "modules/mod-guide.types.html";
    assert_ne!(upper.to_ascii_lowercase(), lower);
    assert!(
        fs::read_to_string(site.join(upper))
            .unwrap()
            .contains("<h1>guide.Types</h1>")
    );
    assert!(
        fs::read_to_string(site.join(lower))
            .unwrap()
            .contains("<h1>guide.types</h1>")
    );
}

/// SDOC-8 and SDOC-10: private declarations and unrelated additions leave
/// public links intact. Names repeated on a page still have separate anchors.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn declaration_anchors_survive_private_and_unrelated_declarations() {
    let root = tempdir().unwrap();
    let source = root.path().join("source.hgl");
    let declarations = r#"
struct Hidden { shared: i64 }
/** The field is `Shown.shared` and the operator is `choose`. */
export struct Shown { shared: i64 }
export operator choose<T>(value: T) -> i64
impl const fn choose(value: i64) -> i64 => value
impl const fn choose(value: str) -> i64 => 0
"#;
    fs::write(&source, format!("module anchors\n{declarations}")).unwrap();
    let public = write_site(root.path(), &source, &[]);
    write_site(root.path(), &source, &["--out", "private", "--private"]);
    fs::write(
        &source,
        format!("module anchors\nexport const earlier: i64 = 1\n{declarations}"),
    )
    .unwrap();
    write_site(root.path(), &source, &["--out", "expanded"]);
    for (site, private) in [
        (public, false),
        (root.path().join("private"), true),
        (root.path().join("expanded"), false),
    ] {
        let page = fs::read_to_string(site.join("modules/mod-anchors.html")).unwrap();
        for anchor in ["Shown", "shared", "choose", "choose-2", "choose-3"] {
            assert_eq!(page.matches(&format!("id=\"decl-{anchor}\"")).count(), 1);
        }
        assert_eq!(page.contains("id=\"decl-shared-2\""), private);
        assert!(page.contains(r##"<a href="#decl-shared"><code>Shown.shared</code></a>"##));
        assert!(page.contains(r##"<a href="#decl-choose"><code>choose</code></a>"##));
        let search = fs::read_to_string(site.join("search-index.js")).unwrap();
        assert!(search.contains(r#""href":"modules/mod-anchors.html#decl-Shown""#));
        assert!(search.contains(r#""href":"modules/mod-anchors.html#decl-choose""#));
        internal_link_targets_exist(&site, &snapshot(&site));
    }
}

/// SDOC-8: paths for long module names stay distinct even on a
/// case-insensitive filesystem and do not depend on the other modules.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn long_module_paths_survive_unrelated_modules() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    fs::create_dir(&source).unwrap();
    let prefix = format!("zz.{}", "long_module_part_for_reference.".repeat(8));
    let lower = format!("{prefix}values");
    let upper = format!("{prefix}Values");
    for (file, module) in [("lower.hgl", &lower), ("upper.hgl", &upper)] {
        fs::write(
            source.join(file),
            format!("module {module}\nexport const answer: i64 = 13\n"),
        )
        .unwrap();
    }
    fs::write(
        source.join("reference.hgl"),
        format!(
            "/** See `lower::answer` and `upper::answer`. */\n\
             module reference\nuse {lower} as lower\nuse {upper} as upper\n"
        ),
    )
    .unwrap();
    let original = write_site(root.path(), &source, &[]);
    fs::write(source.join("earlier.hgl"), "module a.first\n").unwrap();
    write_site(root.path(), &source, &["--out", "expanded"]);
    let references = |site: &Path| {
        let page = fs::read_to_string(site.join("modules/mod-reference.html")).unwrap();
        hrefs(&page)
            .filter_map(|link| link.strip_suffix("#decl-answer").map(str::to_owned))
            .collect::<Vec<_>>()
    };
    let paths = references(&original);
    let [lower_path, upper_path] = paths.as_slice() else {
        panic!("Expected two cross-module destinations, found {paths:?}");
    };
    assert_ne!(
        lower_path.to_ascii_lowercase(),
        upper_path.to_ascii_lowercase()
    );
    let expanded = root.path().join("expanded");
    assert_eq!(references(&expanded), paths);
    for (path, module) in [(lower_path, lower), (upper_path, upper)] {
        assert!(path.len() <= 205, "{path}");
        let contents = fs::read_to_string(expanded.join("modules").join(path)).unwrap();
        assert!(contents.contains(&format!("<h1>{module}</h1>")));
    }
    internal_link_targets_exist(&expanded, &snapshot(&expanded));
}

/// SDOC-10, TST-1: test-local candidates have their own private articles.
/// A module candidate shares its operator's search result in both modes.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn the_offline_search_index_matches_the_pages_and_visibility() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    input(&source, "\n");
    fs::write(
        source.join("test_local_declarations.hgl"),
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/test_local_declarations.hgl"),
    )
    .unwrap();
    let public = write_site(root.path(), &source, &[]);
    write_site(root.path(), &source, &["--out", "private", "--private"]);
    for (site, private) in [(public, false), (root.path().join("private"), true)] {
        let index = fs::read_to_string(site.join("search-index.js")).unwrap();
        let payload = index
            .strip_prefix("const hglDeclarations = ")
            .and_then(|content| content.strip_suffix(";\n"))
            .unwrap();
        let entries: Vec<serde_json::Value> = serde_json::from_str(payload).unwrap();
        let mut has_private = false;
        let mut operators = 0;
        let mut classify = 0;
        let mut local = 0;
        for entry in entries {
            let name = entry["canonicalName"].as_str().unwrap();
            has_private |= name == "guide.api::private_marker";
            operators += usize::from(name == "guide.api::choose");
            let href = entry["href"].as_str().unwrap();
            let (file, anchor) = href.split_once('#').unwrap();
            assert!(file.starts_with("modules/") && !file.contains(':'));
            let page = fs::read_to_string(site.join(file)).unwrap();
            assert!(page.contains(&format!("id=\"{anchor}\"")), "{href}");
            if name == "demo.test_local_declarations::classify" {
                classify += 1;
            }
            if name == "demo.test_local_declarations::local_candidate::classify" {
                local += 1;
                let (_, article) = page
                    .split_once(&format!("<article id=\"{anchor}\">"))
                    .unwrap();
                let (article, _) = article.split_once("</article>").unwrap();
                assert!(
                    article.contains("test_local_declarations.hgl:81</p>"),
                    "{article}"
                );
            }
        }
        assert_eq!(has_private, private);
        assert_eq!(operators, 1, "candidates use the operator's search result");
        assert_eq!(classify, 1);
        assert_eq!(local, usize::from(private));
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn the_site_copies_the_renderer_bundles_and_their_licenses() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    input(&source, "\n");
    let site = write_site(root.path(), &source, &[]);
    for (file, expected) in [
        (
            "vendor/katex/katex.min.js",
            include_bytes!("../../hgl_doc/vendor/katex/katex.min.js").as_slice(),
        ),
        (
            "vendor/katex/LICENSE",
            include_bytes!("../../hgl_doc/vendor/katex/LICENSE").as_slice(),
        ),
        (
            "vendor/mermaid/mermaid.min.js",
            include_bytes!("../../hgl_doc/vendor/mermaid/mermaid.min.js").as_slice(),
        ),
        (
            "vendor/mermaid/LICENSE",
            include_bytes!("../../hgl_doc/vendor/mermaid/LICENSE").as_slice(),
        ),
        (
            "vendor/mermaid/THIRD-PARTY-NOTICES.txt",
            include_bytes!("../../hgl_doc/vendor/mermaid/THIRD-PARTY-NOTICES.txt").as_slice(),
        ),
    ] {
        assert_eq!(fs::read(site.join(file)).unwrap(), expected, "{file}");
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn renderer_assets_follow_the_pages_that_use_them() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("core.hgl"), "module core\n").unwrap();
    for (output, comment, math, mermaid) in [
        (
            "plain",
            "Ordinary text.\n\n~~~mermaid ignored\nA --> B\n~~~",
            false,
            false,
        ),
        ("math", "A formula $`x^2`$.", true, false),
        (
            "diagram",
            "~~~mermaid\nflowchart LR; A --> B\n~~~",
            false,
            true,
        ),
    ] {
        fs::write(
            source.join("assets.hgl"),
            format!("module guide.assets\n/**\n{comment}\n*/\nexport const marker: i64 = 1\n"),
        )
        .unwrap();
        write_site(root.path(), &source, &["--out", output]);
        let site = root.path().join(output);
        let page = fs::read_to_string(site.join("modules/mod-guide.assets.html")).unwrap();
        assert_eq!(
            page.contains("../renderers.js"),
            math || mermaid,
            "{output}"
        );
        assert_eq!(
            site.join("renderers.js").is_file(),
            math || mermaid,
            "{output}"
        );
        assert_eq!(
            site.join("vendor/katex/katex.min.js").is_file(),
            math,
            "{output}"
        );
        assert_eq!(
            site.join("vendor/mermaid/mermaid.min.js").is_file(),
            mermaid,
            "{output}"
        );
        assert_eq!(
            site.join("vendor/mermaid/THIRD-PARTY-NOTICES.txt")
                .is_file(),
            mermaid,
            "{output}"
        );
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn rejected_source_does_not_create_the_site() {
    let root = tempdir().unwrap();
    let source = root.path().join("bad.hgl");
    fs::write(
        &source,
        "module guide.bad\nexport const fail: i64 = unknown\n",
    )
    .unwrap();
    let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .current_dir(root.path())
        .args(["doc", "bad.hgl"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!root.path().join("hgl-doc").exists());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("name.unknown")
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn a_nonempty_unmarked_directory_is_left_alone() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    input(&source, "\n");
    fs::write(root.path().join("index.html"), "my index").unwrap();
    fs::write(root.path().join("site.css"), "my CSS").unwrap();
    let before = snapshot(root.path());
    let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .current_dir(root.path())
        .args(["doc", "source", "--out", "."])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("neither empty nor an hgl doc site"));
    assert_eq!(snapshot(root.path()), before);
}

#[cfg(unix)]
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn an_output_site_can_be_rebuilt_under_a_read_only_parent() {
    use std::os::unix::fs::PermissionsExt;

    let root = tempdir().unwrap();
    let source = root.path().join("source");
    input(&source, "\n");
    let parent = root.path().join("read-only");
    let site = parent.join("site");
    fs::create_dir_all(&site).unwrap();
    let permissions = fs::metadata(&parent).unwrap().permissions();
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o555)).unwrap();

    let generate = || {
        Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
            .current_dir(root.path())
            .args(["doc", "source", "--out", "read-only/site"])
            .output()
            .unwrap()
    };
    let first = generate();
    fs::write(site.join("CNAME"), "docs.example.org").unwrap();
    fs::remove_file(source.join("api.hgl")).unwrap();
    let rebuild = generate();
    fs::set_permissions(&parent, permissions).unwrap();

    for output in [first, rebuild] {
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    assert!(site.join("index.html").is_file());
    assert!(!site.join("modules/mod-guide.api.html").exists());
    assert_eq!(
        fs::read_to_string(site.join("CNAME")).unwrap(),
        "docs.example.org"
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn rebuilding_an_owned_site_removes_private_pages_and_stale_assets() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("core.hgl"), "module core\n").unwrap();
    fs::write(
        source.join("stable.hgl"),
        "module guide.stable\nexport const visible: i64 = 1\nconst hidden: i64 = 2\n",
    )
    .unwrap();
    let removed = source.join("removed.hgl");
    fs::write(
        &removed,
        "module guide.removed\n/**\n~~~mermaid\nflowchart LR; A --> B\n~~~\n*/\nexport const gone: i64 = 3\n",
    )
    .unwrap();

    let site = write_site(root.path(), &source, &["--private"]);
    let stable = site.join("modules/mod-guide.stable.html");
    let removed_page = site.join("modules/mod-guide.removed.html");
    let renderer = site.join("vendor/mermaid/mermaid.min.js");
    assert!(fs::read_to_string(&stable).unwrap().contains("hidden"));
    assert!(removed_page.is_file());
    assert!(renderer.is_file());

    fs::write(site.join("CNAME"), "docs.example.org").unwrap();
    fs::write(site.join("modules/notes.txt"), "local notes").unwrap();
    fs::remove_file(removed).unwrap();
    write_site(root.path(), &source, &[]);

    assert!(!fs::read_to_string(stable).unwrap().contains("hidden"));
    assert!(
        !fs::read_to_string(site.join("search-index.js"))
            .unwrap()
            .contains("hidden")
    );
    assert!(!removed_page.exists());
    assert!(!renderer.exists());
    assert!(!site.join("renderers.js").exists());
    assert!(!site.join("vendor/mermaid/THIRD-PARTY-NOTICES.txt").exists());
    assert_eq!(
        fs::read_to_string(site.join("CNAME")).unwrap(),
        "docs.example.org"
    );
    assert_eq!(
        fs::read_to_string(site.join("modules/notes.txt")).unwrap(),
        "local notes"
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn an_unrelated_file_in_an_owned_site_cannot_be_overwritten() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    input(&source, "\n");
    let site = write_site(root.path(), &source, &[]);
    fs::write(
        site.join("modules/mod-guide.extra.html"),
        "a hand-written page",
    )
    .unwrap();
    fs::write(
        source.join("extra.hgl"),
        "module guide.extra\nexport const extra: i64 = 3\n",
    )
    .unwrap();
    let before = snapshot(&site);
    let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .current_dir(root.path())
        .args(["doc", "source"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("cannot replace unrelated"));
    assert_eq!(snapshot(&site), before);

    fs::remove_file(site.join("modules/mod-guide.extra.html")).unwrap();
    write_site(root.path(), &source, &[]);
    let page = fs::read_to_string(site.join("modules/mod-guide.extra.html")).unwrap();
    assert!(page.contains("extra"));
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn a_site_manifest_cannot_claim_an_unrelated_file() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    input(&source, "\n");
    let site = write_site(root.path(), &source, &[]);
    fs::write(site.join("notes.txt"), "local notes").unwrap();
    fs::write(site.join(".hgl-doc-files"), "notes.txt\n").unwrap();
    let before = snapshot(&site);
    let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .current_dir(root.path())
        .args(["doc", "source"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("invalid file name"));
    assert_eq!(snapshot(&site), before);
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn a_legacy_site_reuses_its_marker() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    input(&source, "\n");
    let site = root.path().join("hgl-doc");
    fs::create_dir(&site).unwrap();
    let marker = site.join(".hgl-doc");
    let version = "hgl doc HTML site version 1\n";
    fs::write(&marker, version).unwrap();

    write_site(root.path(), &source, &[]);
    assert!(site.join("index.html").is_file());
    assert_eq!(fs::read_to_string(marker).unwrap(), version);
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn concurrent_first_writes_and_rebuilds_leave_one_complete_site() {
    let root = tempdir().unwrap();
    for (file, module) in [("left.hgl", "guide.left"), ("right.hgl", "guide.right")] {
        fs::write(
            root.path().join(file),
            format!("module {module}\nexport const value: i64 = 1\n"),
        )
        .unwrap();
    }
    let left = root.path().join("left.hgl");
    let right = root.path().join("right.hgl");
    let site = root.path().join("hgl-doc");
    fs::create_dir(&site).unwrap();
    write_site(root.path(), &left, &["--out", "expected-left"]);
    write_site(root.path(), &right, &["--out", "expected-right"]);
    let expected_left = snapshot(&root.path().join("expected-left"));
    let expected_right = snapshot(&root.path().join("expected-right"));

    let publish = |source: &Path| {
        Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
            .current_dir(root.path())
            .arg("doc")
            .arg(source)
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    };
    // The first pair both target the empty directory. The second pair
    // both replace a site installed by a previous run.
    for _ in 0..2 {
        for child in [publish(&left), publish(&right)] {
            let output = child.wait_with_output().unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let actual = snapshot(&site);
        assert!(actual == expected_left || actual == expected_right);
    }
}

/// SDOC-8 follows UNIT-10 for qualified names. A formal can hide the
/// import alias in the documentation for its own declaration (UNIT-12).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn a_hidden_qualifier_is_plain_code_in_its_declaration_documentation() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    fs::create_dir(&source).unwrap();
    fs::write(
        source.join("provider.hgl"),
        "module doc.provider\nexport const fn marker() -> i64 => 7\n",
    )
    .unwrap();
    fs::write(
        source.join("consumer.hgl"),
        r#"module doc.consumer
use doc.provider as dep
/** Linked `dep::marker`. */
export const fn ordinary() -> i64 => dep::marker()
/** Hidden `dep::marker`. */
export const fn shadowed(dep: i64) -> i64 => dep
"#,
    )
    .unwrap();
    let site = write_site(root.path(), &source, &[]);
    let page = fs::read_to_string(site.join("modules/mod-doc.consumer.html")).unwrap();
    assert!(
        page.contains(
            r##"Linked <a href="mod-doc.provider.html#decl-marker"><code>dep::marker</code></a>."##
        ),
        "{page}"
    );
    assert!(page.contains("Hidden <code>dep::marker</code>."), "{page}");
}

/// #484 item 8, SDOC-4 and SDOC-8: declarations remain associated with
/// their owner while references use the source module's visible names.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn documentation_navigation_associates_external_candidates_and_signature_types() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    fs::create_dir(&source).unwrap();
    for (name, content) in [
        (
            "api.hgl",
            hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/doc_item8/api.hgl"),
        ),
        (
            "impls.hgl",
            hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/doc_item8/impls.hgl"),
        ),
        (
            "types.hgl",
            hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/doc_item8/types.hgl"),
        ),
    ] {
        fs::write(source.join(name), content).unwrap();
    }
    let site = write_site(root.path(), &source, &[]);
    let api = fs::read_to_string(site.join("modules/mod-guide.api.html")).unwrap();
    let implementations = fs::read_to_string(site.join("modules/mod-guide.impls.html")).unwrap();
    let types = fs::read_to_string(site.join("modules/mod-guide.types.html")).unwrap();
    assert!(api.contains("Declared in <a href=\"mod-guide.impls.html\">guide.impls</a>"));
    assert!(api.contains("External Price candidate."));
    // SDOC-4: the same source site is displayed on both pages.
    for page in [&api, &implementations] {
        let choose = page.split_once("fn choose(value: ").unwrap().1;
        assert!(choose.starts_with("<a href=\"mod-guide.types.html#decl-Price\">types::Price</a>"));
    }
    assert!(implementations.contains("Candidates for other modules"));
    let contributions = implementations
        .split("<h2>Candidates for other modules</h2>")
        .nth(1)
        .unwrap();
    assert!(
        contributions.find("guide.api::measure").unwrap()
            < contributions.find("guide.api::choose").unwrap()
    );
    assert!(
        implementations.contains("href=\"mod-guide.api.html#decl-choose-2\">guide.api::choose</a>")
    );
    for page in [&api, &implementations, &types] {
        assert!(page.contains("aria-label=\"Module contents\""));
    }
    let article = implementations
        .split("<article id=\"decl-copy_price\">")
        .nth(1)
        .unwrap()
        .split("</article>")
        .next()
        .unwrap();
    let signature = article.split("</pre>").next().unwrap();
    assert_eq!(
        signature
            .matches("href=\"mod-guide.types.html#decl-Price\"")
            .count(),
        2,
        "{signature}"
    );
    assert!(!signature.contains("href=\"mod-guide.types.html#decl-value\""));
    assert!(
        article.find("More introductory context.").unwrap()
            < article.find("<h4>Arguments</h4>").unwrap()
    );
    assert!(
        article.find("<h4>Arguments</h4>").unwrap() < article.find("<h4>Examples</h4>").unwrap()
    );
    assert!(article.find("<h4>Arguments</h4>").unwrap() < article.find("<h4>Rules</h4>").unwrap());
    let generic = implementations
        .split("<article id=\"decl-generic\">")
        .nth(1)
        .unwrap()
        .split("</pre>")
        .next()
        .unwrap();
    assert!(
        !generic.contains("mod-guide.types.html#decl-Price"),
        "generic and parameter bindings stay text: {generic}"
    );
    assert!(implementations.contains("= &quot;types::Price&quot;</code></pre>"));
    assert!(!types.contains("href=\"#decl-secret\""));
    let shadowed = types
        .split("<article id=\"decl-shadowed\">")
        .nth(1)
        .unwrap()
        .split("</pre>")
        .next()
        .unwrap();
    assert!(!shadowed.contains("href=\"#decl-number\""), "{shadowed}");
    // SDOC-4/FN-14: anonymous parameters shadow module declarations only
    // in their own body, including a nested function and a retained default.
    for (name, module_references) in [
        ("anonymous_result", 2),
        ("inferred_result", 1),
        ("nested_result", 1),
        ("block_result", 1),
        ("with_default", 1),
    ] {
        let signature = types
            .split(&format!("<article id=\"decl-{name}\">"))
            .nth(1)
            .unwrap()
            .split("</pre>")
            .next()
            .unwrap();
        assert_eq!(
            signature.matches("href=\"#decl-n\"").count(),
            module_references,
            "{signature}"
        );
        assert!(!signature.contains("href=\"#decl-value\""), "{signature}");
    }
    // CTRL-12, EXPR-3/17 and FN-19: both dictionary iteration names,
    // single-name loops, locals and list/pack comprehension bindings stay
    // plain when a visible module declaration has the same spelling.
    for name in [
        "summed",
        "with_loop_default",
        "let_result",
        "var_result",
        "single_loop",
        "list_loop",
        "pack_loop",
        "total",
    ] {
        let signature = types
            .split(&format!("<article id=\"decl-{name}\">"))
            .nth(1)
            .unwrap()
            .split("</pre>")
            .next()
            .unwrap();
        assert!(!signature.contains("href=\"#decl-value\""), "{signature}");
        if matches!(name, "summed" | "with_loop_default") {
            assert!(signature.contains("href=\"#decl-entries\""), "{signature}");
        }
    }
    // EXPR-17: a list's loop form binds its names in its entry, so its
    // iterable still links to the module's `entries`; the binder and the
    // entry use stay plain.
    for name in ["keyed_loop", "bare_loop"] {
        let keyed = types
            .split(&format!("<article id=\"decl-{name}\">"))
            .nth(1)
            .unwrap()
            .split("</pre>")
            .next()
            .unwrap();
        assert_eq!(
            keyed.matches("href=\"#decl-entries\"").count(),
            1,
            "{keyed}"
        );
    }
    // SDOC-4: the binding site stays plain for both functions and constants.
    for name in ["with_default", "with_loop_default", "summed"] {
        let signature = types
            .split(&format!("<article id=\"decl-{name}\">"))
            .nth(1)
            .unwrap()
            .split("</pre>")
            .next()
            .unwrap();
        assert!(
            !signature.contains(&format!("href=\"#decl-{name}\"")),
            "{signature}"
        );
    }
    // SDOC-4: implicit and numbered enum members declare their name;
    // a reference in a field default still points to the enum member.
    for name in ["buy", "sell"] {
        let signature = types
            .split(&format!("<h5>{name}</h5>"))
            .nth(1)
            .unwrap()
            .split("</pre>")
            .next()
            .unwrap();
        assert!(!signature.contains("<a "), "{signature}");
    }
    assert!(types.contains("href=\"#decl-sell-2\">Side.sell</a>"));
    internal_link_targets_exist(&site, &snapshot(&site));
    let private = root.path().join("private");
    write_site(root.path(), &source, &["--private", "--out", "private"]);
    let types = fs::read_to_string(private.join("modules/mod-guide.types.html")).unwrap();
    assert!(types.contains("= <a href=\"#decl-secret\">secret</a>"));
    internal_link_targets_exist(&private, &snapshot(&private));
}

/// ERR-16, SDOC-1, SDOC-8 and SDOC-10: HTML pages omit error codes by default
/// and publish them with `--private` using visible, unambiguous string labels,
/// safe anchors and resolved code-span links, including empty and whitespace
/// codes and applications.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn documentation_site_publishes_module_error_codes() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    fs::create_dir_all(&source).unwrap();
    fs::write(
        source.join("orders.hgl"),
        r#"module guide.orders

errors {
    /** Rejected by `whole_lots`.

    Notes:
        Pass a multiple of 100.
    */
    "order.lot",
    "order.refused",
    /** Empty code. */
    "",
    "a b",
    "a  b",
    "a\tb",
}

export const fn whole_lots(quantity: i64) -> result<i64, error> {
    if quantity % 100 != 0 {
        return err(error(message: "quantity must be whole lots", code: "order.lot"))
    }
    return ok(quantity // 100)
}
"#,
    )
    .unwrap();
    fs::write(
        source.join("only_codes.hgl"),
        r#"module guide.only_codes

errors {
    /** Standalone code. */
    "only.code",
}
"#,
    )
    .unwrap();
    fs::write(
        source.join("app.hgl"),
        r#"application guide.app

errors {
    /** Application refusal. */
    "app.failed",
}

fn entry() -> i64 => 1

run entry()
"#,
    )
    .unwrap();
    fs::write(source.join("plain.hgl"), "module guide.plain\n").unwrap();

    // SDOC-10, ERR-16: default output omits error codes and their comments for
    // both modules and applications.
    let public = write_site(root.path(), &source, &[]);
    let public_files = snapshot(&public);
    for (page, hidden) in [
        ("modules/mod-guide.orders.html", "Pass a multiple of 100."),
        ("modules/mod-guide.only_codes.html", "Standalone code."),
        ("modules/mod-guide.app.html", "Application refusal."),
    ] {
        let html = fs::read_to_string(public.join(page)).unwrap();
        assert!(!html.contains("Error codes"), "{page}: {html}");
        assert!(!html.contains(hidden), "{page}: {html}");
    }
    internal_link_targets_exist(&public, &public_files);

    // `--private` publishes module and application error codes.
    let private = root.path().join("private");
    write_site(root.path(), &source, &["--private", "--out", "private"]);
    let private_files = snapshot(&private);

    let orders = fs::read_to_string(private.join("modules/mod-guide.orders.html")).unwrap();
    assert!(orders.contains("<li>Error codes<ul>"));
    assert!(orders.contains("<h2>Error codes</h2>"));
    assert!(orders.contains("href=\"#error-order.lot\"><code>&quot;order.lot&quot;</code></a>"));
    assert!(orders.contains("<article id=\"error-order.lot\">"));
    assert!(orders.contains("<h3><code>&quot;order.lot&quot;</code></h3>"));
    // SDOC-8: code span inside an error code's comment links to `whole_lots`.
    assert!(orders.contains("<a href=\"#decl-whole_lots\"><code>whole_lots</code></a>"));
    // SDOC-7: headings inside the error code's comment stay below `<h3>`.
    assert!(orders.contains("<h4>Notes</h4>"));
    // Undocumented code still appears.
    assert!(orders.contains("<article id=\"error-order.refused\">"));
    // Empty and whitespace-bearing codes keep visible, distinct labels in both
    // Contents and headings despite HTML whitespace collapsing.
    for (anchor, label) in [
        ("error-", "&quot;&quot;"),
        ("error-a~20b", "&quot;a b&quot;"),
        ("error-a~20~20b", "&quot;a\\u{20}\\u{20}b&quot;"),
        ("error-a~09b", "&quot;a\\tb&quot;"),
    ] {
        assert!(
            orders.contains(&format!("href=\"#{anchor}\"><code>{label}</code></a>")),
            "missing contents entry for {anchor}: {orders}"
        );
        assert!(
            orders.contains(&format!(
                "<article id=\"{anchor}\">\n<h3><code>{label}</code></h3>"
            )),
            "missing heading for {anchor}: {orders}"
        );
    }

    let only_codes = fs::read_to_string(private.join("modules/mod-guide.only_codes.html")).unwrap();
    assert!(only_codes.contains("<nav class=\"contents\""));
    assert!(only_codes.contains("<h2>Error codes</h2>"));
    assert!(only_codes.contains("Standalone code."));

    let app = fs::read_to_string(private.join("modules/mod-guide.app.html")).unwrap();
    assert!(app.contains("<h2>Error codes</h2>"));
    assert!(app.contains("Application refusal."));

    let plain = fs::read_to_string(private.join("modules/mod-guide.plain.html")).unwrap();
    assert!(!plain.contains("Error codes"));

    internal_link_targets_exist(&private, &private_files);
}

/// The sample module's declarations, alongside the bundled core modules.
fn sample_declarations(source: &Path) -> Vec<serde_json::Value> {
    let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .args(["doc", "--format", "json"])
        .arg(source)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let model: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    model["modules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|module| module["name"] == "sample")
        .unwrap()["declarations"]
        .as_array()
        .unwrap()
        .clone()
}

/// SDOC-3, SDOC-4: repeated headings share one table in signature order.
/// The JSON model retains each section and its own keys.
#[test]
fn repeated_argument_sections_share_rows_and_keep_prose() {
    let root = tempdir().unwrap();
    let source = root.path().join("sample.hgl");
    fs::write(
        &source,
        r#"module sample

/** Add.
Args:
    x: Left.
    First note.
Args:
    y: Right.
    Second note.
*/
export const fn add(x: i64, y: i64) -> i64 => x + y

/** Pick.
Type Args:
    A: First type.
    Third note.
Type Args:
    B: Second type.
    Fourth note.
Args:
    Only prose.
*/
export const fn pick<A, B>(a: A, b: B) -> A => a
"#,
    )
    .unwrap();
    let site = write_site(root.path(), &source, &[]);
    let page = fs::read_to_string(site.join("modules/mod-sample.html")).unwrap();
    for (key, description) in [
        ("x", "Left."),
        ("y", "Right."),
        ("A", "First type."),
        ("B", "Second type."),
    ] {
        let row = format!("<th scope=\"row\"><code>{key}</code>");
        assert_eq!(page.matches(&row).count(), 1);
        let cells = page
            .split_once(&row)
            .unwrap()
            .1
            .split_once("</tr>")
            .unwrap()
            .0;
        assert!(cells.contains(description), "{cells}");
    }
    let mut previous = 0;
    for note in [
        "First note.",
        "Second note.",
        "Third note.",
        "Fourth note.",
        "Only prose.",
    ] {
        assert_eq!(page.matches(note).count(), 1);
        let at = page.find(note).unwrap();
        assert!(previous < at);
        previous = at;
    }
    assert!(page.rfind("</table>").unwrap() < page.find("Only prose.").unwrap());
    let declarations = sample_declarations(&source);
    for (item, heading, keys) in [(0, "Args:", ["x", "y"]), (1, "Type Args:", ["A", "B"])] {
        let sections = &declarations[item]["documentation"]["sections"];
        for (index, key) in keys.iter().enumerate() {
            assert_eq!(sections[index]["heading"], heading);
            assert_eq!(sections[index]["entries"][0]["key"], *key);
        }
    }
}

/// SDOC-7, SDOC-9: list indentation and authored section margins
/// determine the placement of shown examples.
#[test]
fn shown_fences_keep_their_markdown_containers() {
    let root = tempdir().unwrap();
    let source = root.path().join("sample.hgl");
    fs::write(
        &source,
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/doc_fences.hgl"),
    )
    .unwrap();
    let site = write_site(root.path(), &source, &[]);
    let page = fs::read_to_string(site.join("modules/mod-sample.html")).unwrap();
    for name in ["first", "second", "loose", "x"] {
        let article = page
            .split_once(&format!("id=\"decl-{name}\""))
            .unwrap()
            .1
            .split_once("</article>")
            .unwrap()
            .0;
        assert_eq!(
            article.matches("<figure data-example=\"shown\">").count(),
            1,
            "{article}"
        );
        assert!(!article.contains("~~~"));
        if name == "x" {
            assert_eq!(
                article
                    .matches("<figure data-example=\"runnable\">")
                    .count(),
                1
            );
        } else {
            let item = article
                .split_once("<li>")
                .unwrap()
                .1
                .split_once("</li>")
                .unwrap()
                .0;
            assert!(
                item.contains("Demo") && item.contains("<figure data-example=\"shown\">"),
                "{item}"
            );
        }
    }
    let declarations = sample_declarations(&source);
    for name in ["first", "second", "loose"] {
        let item = declarations
            .iter()
            .find(|item| item["name"] == name)
            .unwrap();
        assert_eq!(
            item["documentation"]["examples"],
            serde_json::json!([{"code":"assert true\n","position":null,"runnable":false}])
        );
    }
}

/// SDOC-8: a visible longer module path only wins when it has the subject.
#[test]
fn dotted_links_try_the_owner_after_a_missing_module_subject() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    input(&source, "\n");
    fs::write(
        source.join("side.hgl"),
        "module guide.types.Side\nexport const marker: i64 = 1\n",
    )
    .unwrap();
    for import in ["", "use guide.types.Side as extra\n"] {
        let api = API
            .replace("module guide.api\n", &format!("module guide.api\n{import}"))
            .replace(
                "uses its full name.",
                "uses its full name. See `guide.types.Side.marker`.",
            );
        fs::write(source.join("api.hgl"), api).unwrap();
        let site = write_site(root.path(), &source, &[]);
        let page = fs::read_to_string(site.join("modules/mod-guide.api.html")).unwrap();
        assert_eq!(
            page.matches(
                "href=\"mod-guide.types.html#decl-sell\"><code>guide.types.Side.sell</code>"
            )
            .count(),
            1
        );
        assert_eq!(page.matches("href=\"mod-guide.types.~53ide.html#decl-marker\"><code>guide.types.Side.marker</code>").count(), usize::from(!import.is_empty()));
    }
}

/// SDOC-8, FN-4: the pair in the imported module occupies the name.
/// Both links go to the longer module. The alias selects the enum member.
#[test]
fn dotted_module_pair_does_not_link_to_an_enum_member() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("types.hgl"), TYPES).unwrap();
    fs::write(
        source.join("side.hgl"),
        r#"module guide.types.Side
export const fn sell(value: i64) -> i64 => value
export fn sell(value: i64) -> i64 {
    when { return value }
}
"#,
    )
    .unwrap();
    fs::write(
        source.join("api.hgl"),
        r#"module guide.api
use guide.types as types
use guide.types.Side as extra

/** See `guide.types.Side.sell` and `types::Side.sell`. */
export const price: i64 = 1
"#,
    )
    .unwrap();
    let site = write_site(root.path(), &source, &[]);
    let page = fs::read_to_string(site.join("modules/mod-guide.api.html")).unwrap();
    assert_eq!(
        page.matches("<code>guide.types.Side.sell</code>").count(),
        2
    );
    for anchor in ["decl-sell", "decl-sell-2"] {
        let link = format!(
            r#"<a href="mod-guide.types.~53ide.html#{anchor}"><code>guide.types.Side.sell</code></a>"#
        );
        assert!(page.contains(&link), "{page}");
    }
    assert!(page.contains("href=\"mod-guide.types.html#decl-sell\"><code>types::Side.sell</code>"));
}

/// Checks how many names of a declaration's signature link to `target`.
fn assert_signature_links(page: &str, name: &str, target: &str, count: usize) {
    let signature = page
        .split_once(&format!("id=\"decl-{name}\""))
        .unwrap()
        .1
        .split_once("</pre>")
        .unwrap()
        .0;
    assert_eq!(
        signature.matches(&format!("href=\"{target}\"")).count(),
        count,
        "{signature}"
    );
}

/// SDOC-4, UNIT-10, UNIT-12: only the uses within each binding's scope
/// stay plain. SDOC-8 still sees the formal in the comment.
#[test]
fn signatures_link_outer_names_at_their_written_sites() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    fs::create_dir(&source).unwrap();
    let types = format!(
        "{}\n{}",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/doc_item8/types.hgl"),
        r#"
export const initializers: i64 = {
    let before = value
    let value = value
    value
}
export const after_loop: i64 = {
    var acc = 0
    for key, value in entries { acc = acc + value }
    acc + value
}
export const fn after_pack<...Ps>(answer: i64 = count_values(...{for value in arg_keys(Ps): if value == value { 1 } else { 2 }}) + value, items: ...{Ps}) -> i64 => answer
"#
    );
    fs::write(source.join("types.hgl"), types).unwrap();
    fs::write(
        source.join("consumer.hgl"),
        r#"module consumer
use guide.types as dep

/** See `dep::Price`. */
export const fn copy_price(dep: dep::Price) -> dep::Price => dep
export const fn renamed(x: dep::Price) -> dep::Price => x
export const summed: i64 = {
    var acc = 0
    for dep in [1, 2] { acc += dep }
    acc + dep::value
}
export const control: i64 = {
    var acc = 0
    for item in [1, 2] { acc += item }
    acc + dep::value
}
"#,
    )
    .unwrap();
    let site = write_site(root.path(), &source, &[]);
    let consumer = fs::read_to_string(site.join("modules/mod-consumer.html")).unwrap();
    let types = fs::read_to_string(site.join("modules/mod-guide.types.html")).unwrap();
    for (page, name, target, count) in [
        (
            &consumer,
            "copy_price",
            "mod-guide.types.html#decl-Price",
            2,
        ),
        (&consumer, "renamed", "mod-guide.types.html#decl-Price", 2),
        (&consumer, "summed", "mod-guide.types.html#decl-value", 1),
        (&consumer, "control", "mod-guide.types.html#decl-value", 1),
        (&types, "initializers", "#decl-value", 2),
        (&types, "after_loop", "#decl-value", 1),
        (&types, "after_pack", "#decl-value", 1),
    ] {
        assert_signature_links(page, name, target, count);
    }
    assert!(consumer.contains("<code>dep::Price</code>"));
    assert!(consumer.contains("copy_price(dep: <a "));
    assert!(consumer.contains("for dep in [1, 2] { acc += dep }"));
    assert!(types.contains("if value == value"));
    assert!(types.contains("let value = <a href=\"#decl-value\">value</a>\n    value"));
}

/// SDOC-4, UNIT-10: a parameter is not in scope in the signature's types,
/// and is in an `expect` (FN-20) and in the law a default asks (GEN-18). A
/// generic parameter is in scope in all of them.
#[test]
fn a_type_links_a_constant_that_a_parameter_shares_its_name_with() {
    let root = tempdir().unwrap();
    let source = root.path().join("sample.hgl");
    fs::write(
        &source,
        r#"module sample

errors {
    "sample.bad"
}
export const width: i64 = 4
export const fn copy_row(width: i64, row: list<i64, width>) -> list<i64, width>
    expect width > 0 raises "sample.bad"
    => row
export const fn configured{const width: i64 = 1}(row: list<i64, width>) -> list<i64, width> => row
export const fn twice(row: list<i64, width>) -> list<i64, width> => row
export const fn generic<const width: i64>(row: list<i64, width>) -> list<i64, width> => row
export const fn f(a: i64, b: i64) -> i64 => a + b
export const fn law<const known: bool = associative(f)>(f: const fn(i64, i64) -> i64) -> bool => known
"#,
    )
    .unwrap();
    let site = write_site(root.path(), &source, &[]);
    let page = fs::read_to_string(site.join("modules/mod-sample.html")).unwrap();
    for (name, target, count) in [
        ("copy_row", "#decl-width", 2),
        ("configured", "#decl-width", 2),
        ("twice", "#decl-width", 2),
        ("generic", "#decl-width", 0),
        ("law", "#decl-f", 0),
    ] {
        assert_signature_links(&page, name, target, count);
    }
    assert!(page.contains("copy_row(width: i64"));
    assert!(page.contains("expect width &gt; 0"));
}

/// SDOC-3, SDOC-7: an entry that no table row shows keeps its text, its
/// links and its fence, in a service, whose `path` no declaration writes
/// (SVC-3). An application has no parameters, so its example is prose.
#[test]
fn an_entry_without_a_table_row_keeps_its_example() {
    let root = tempdir().unwrap();
    let source = root.path().join("source");
    fs::create_dir(&source).unwrap();
    let args = r#"Args:
    path: The `feed_path`, see [guide][ref].

        ~~~hgl no-run
        let x: i64 = 1
        ~~~

    [Ref]: https://example.com/guide
"#;
    fs::write(
        source.join("sample.hgl"),
        format!(
            "module sample\n\nexport const feed_path: str = \"a\"\n\n\
             /** Streams ticks.\n\n{args}    Prose after.\n*/\nexport feed tick() -> i64\n\n\
             /** Streams one.\n\n{args}    key: The key, see [guide][ref].\n*/\nexport subscribe one(key: i64) -> i64\n"
        ),
    )
    .unwrap();
    fs::write(
        source.join("app.hgl"),
        r#"/** Runs.

The `feed_path`, see [guide][ref].

~~~hgl no-run
let x: i64 = 1
~~~

[Ref]: https://example.com/guide
*/
application sample.app

use sample::{feed_path}

fn idle() { when {} }

run idle()
"#,
    )
    .unwrap();
    let site = write_site(root.path(), &source, &[]);
    let read = |name: &str| fs::read_to_string(site.join("modules").join(name)).unwrap();
    let page = read("mod-sample.html");
    let article = |name: &str| {
        page.split_once(&format!("id=\"decl-{name}\""))
            .unwrap()
            .1
            .split_once("</article>")
            .unwrap()
            .0
    };
    let application = read("mod-sample.app.html");
    for text in [article("tick"), article("one")] {
        assert_eq!(
            text.matches("<dt><code>path</code></dt>").count(),
            1,
            "{text}"
        );
    }
    for text in [article("tick"), article("one"), &application] {
        assert!(
            text.contains("decl-feed_path\"><code>feed_path</code></a>"),
            "{text}"
        );
        assert_eq!(
            text.matches("<figure data-example=\"shown\">").count(),
            1,
            "{text}"
        );
        assert!(
            text.contains("<span class=\"keyword\">let</span>"),
            "{text}"
        );
        assert!(!text.contains("~~~"), "{text}");
        assert!(!text.contains("[guide]"), "{text}");
    }
    let tick = article("tick");
    assert!(tick.find("</dl>").unwrap() < tick.find("Prose after.").unwrap());
    // A key with a row stays in the table alone.
    assert!(!article("one").contains("<dt><code>key</code>"));
    assert_eq!(article("one").matches("The key, ").count(), 1);
    // The definition is in the prose, and holds for the list and the table.
    let link = "<a href=\"https://example.com/guide\">guide</a>";
    for (name, count) in [("tick", 1), ("one", 2)] {
        assert_eq!(article(name).matches(link).count(), count);
    }
}

/// SDOC-7: the first link reference definition of a section in source order
/// holds in all of it, also over a later one beside the link, and keeps the
/// destination and title it has inside a quote.
#[test]
fn the_first_reference_definition_of_a_section_holds() {
    let root = tempdir().unwrap();
    let source = root.path().join("sample.hgl");
    fs::write(
        &source,
        r#"module sample

/** Prose first.

Args:
    [ref]: https://example.com/first

    path: See [guide][ref].

        [ref]: https://example.com/second
*/
export feed prose_first() -> i64

/** Entry first.

Args:
    path: See [guide][ref].

        [ref]: https://example.com/first

    Also [guide][REF].

    [ref]: https://example.com/second
*/
export feed entry_first() -> i64

/** Quoted.

Args:
    > [ref]:
    > https://example.com/first
    > "Two
    > lines"

    path: See [guide][ref].
*/
export feed quoted() -> i64
"#,
    )
    .unwrap();
    let site = write_site(root.path(), &source, &[]);
    let page = fs::read_to_string(site.join("modules/mod-sample.html")).unwrap();
    assert_eq!(
        page.matches("<a href=\"https://example.com/first\">guide</a>")
            .count(),
        3,
        "{page}"
    );
    assert!(
        page.contains("<a href=\"https://example.com/first\" title=\"Two\nlines\">guide</a>"),
        "{page}"
    );
    assert!(!page.contains("https://example.com/second"), "{page}");
}

/// SDOC-3, SDOC-7: a continuation, list item or quote stays Markdown prose.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn authored_headings_preserve_commonmark_blocks() {
    let root = tempdir().unwrap();
    let source = root.path().join("blocks.hgl");
    fs::write(
        &source,
        r#"module blocks

/**
The result is computed as
follows:

    total = a*b*c

- modes:

    - fast
    - slow

1. step:

    Continue here.

> quote:
    Continued.

Notes for display:

    Authored section.
*/
export const fn compute(x: i64) -> i64 => x
"#,
    )
    .unwrap();
    let site = write_site(root.path(), &source, &[]);
    let page = fs::read_to_string(site.join("modules/mod-blocks.html")).unwrap();
    for prose in [
        "The result is computed as\nfollows:",
        "total = a*b*c",
        "<ul>",
        "<ol>",
        "<blockquote>",
    ] {
        assert!(page.contains(prose), "{page}");
    }
    for heading in ["follows", "- modes", "1. step", "&gt; quote"] {
        assert!(!page.contains(&format!("<h4>{heading}</h4>")), "{page}");
    }
    assert!(page.contains("<h4>Notes for display</h4>"), "{page}");
}

/// SDOC-3, SDOC-7: the first definition wins even inside a quote.
/// Repeated definitions stay in the prose and the displayed example survives.
#[test]
fn requirement_entries_keep_links_and_fenced_prose() {
    let root = tempdir().unwrap();
    let source = root.path().join("sample.hgl");
    fs::write(
        &source,
        r#"module sample

/** Read.
Requires:
    N == 3: See [rule].

    > [rule]: /details

    [rule]: /other

    [rule]: /other-again

    - [rule]: /other-listed

    ~~~hgl no-run
    let value: i64 = 3
    ~~~
*/
export const fn read<const N: i64 = 3>() -> i64 requires N == 3 => N
"#,
    )
    .unwrap();
    let site = write_site(root.path(), &source, &[]);
    let page = fs::read_to_string(site.join("modules/mod-sample.html")).unwrap();
    assert_eq!(page.matches("<dt><code>N == 3</code></dt>").count(), 1);
    // The site displays relative destinations as text (SDOC-7).
    assert!(page.contains("rule (<code>/details</code>)"), "{page}");
    assert!(!page.contains("/other"), "{page}");
    assert_eq!(page.matches("<figure data-example=\"shown\">").count(), 1);
    assert!(
        page.contains("<span class=\"keyword\">let</span>"),
        "{page}"
    );
    assert!(!page.contains("[rule]"), "{page}");
}
