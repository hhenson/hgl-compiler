//! A run's supplied configuration beside the program's own declarations, on
//! the SDK.

use super::{argument, hgl_in, scratch, sdk_named, text, write};

/// RUN-6, UNIT-10: an application that injects no `run_config` reads its own
/// declaration of that name, whatever configuration starts it.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_supplied_configuration_hides_no_declaration() {
    if !sdk_named() {
        return;
    }
    let root = scratch("supplied_config_name");
    write(
        &root,
        "src/shared.hgl",
        "module demo.shared\nexport const run_config: i64 = 4\n",
    );
    let entry = "fn chosen(const window: duration?) -> bool { yield 0s: window == 7s }\n";
    let settings = "struct Settings { length: duration }\n\
                    const run_config: Settings = Settings(length: 7s)\n";
    for (name, statements) in [
        (
            "shadow",
            format!("{settings}{entry}eval chosen(run_config.length)\n"),
        ),
        (
            "typed",
            "const run_config: i64 = 4\n\
             fn four(const k: i64) -> bool { yield 0s: k == 4 }\neval four(run_config)\n"
                .to_string(),
        ),
        (
            "imported",
            "use demo.shared::{run_config}\n\
             fn four(const k: i64) -> bool { yield 0s: k == 4 }\neval four(run_config)\n"
                .to_string(),
        ),
        ("control", format!("{entry}eval chosen(7s)\n")),
    ] {
        write(
            &root,
            &format!("src/{name}.hgl"),
            &format!("application demo.{name}\n{statements}"),
        );
        let source = argument(&root.join("src"));
        let application = format!("demo.{name}");
        let started = |config: &[&str]| {
            let mut arguments = vec!["run", &source, "--application", &application];
            arguments.extend(["--target", "hgraph"]);
            arguments.extend(config);
            let output = hgl_in(&arguments, &[], &[]);
            assert_eq!(
                output.status.code(),
                Some(0),
                "{name}: {}",
                text(&output.stderr)
            );
            text(&output.stdout).to_string()
        };
        let at =
            |start: &str| format!("{start}  true\nran {application} on hgraph: 1 publication\n");
        assert_eq!(started(&[]), at("1970-01-01T00:00:00.000001Z"), "{name}");
        assert_eq!(
            started(&[
                "--config",
                "start=@2026-01-02T00:00:00Z",
                "--config",
                "length=1s"
            ]),
            at("2026-01-02T00:00:00Z"),
            "{name}: the run takes the configuration, and the entry its declaration"
        );
    }
}
