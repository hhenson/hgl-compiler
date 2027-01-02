//! The command, with a program in the place of `hgl` that gives prepared
//! files: what it writes, what it refuses to write, and its exit status.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

use clap::Parser;

use super::*;

/// What the program in the place of `hgl` records of the one test.
const RUN: &str = "target hgraph\ntest demo::a\neval 2\ncell 0 1\nended\npassed\n";

/// The arguments that write every record.
const WRITE: [&str; 3] = ["--target", "hgraph", "--write-expected"];

/// A source with the test `name` alone.
fn source(name: &str) -> String {
    format!("module demo\ntest {name} {{ assert true }}\n")
}

/// A workspace with a pack of one folder, whose one test passes.
struct Workspace {
    directory: tempfile::TempDir,
}

impl Workspace {
    fn new() -> crate::Result<Self> {
        let directory = tempfile::tempdir()?;
        let made = Self { directory };
        // Its arguments: test ROOT --target NAME --results-json FILE --record FILE.
        crate::executable::publish_executable(
            &made.at("hgl"),
            "#!/bin/sh\nhere=$(dirname \"$0\")\n\
             if [ -f \"$here/during\" ]; then . \"$here/during\"; fi\ncp \"$here/results.json\" \"$6\"\n\
             cp \"$here/record.txt\" \"$8\"\nexit $(cat \"$here/status\")\n"
                .as_bytes(),
            fs::Permissions::from_mode(0o700),
        );
        fs::create_dir_all(made.at("conformance"))?;
        fs::create_dir_all(made.at("demo"))?;
        made.write("conformance/pack.toml", PACK)?;
        made.write("none.toml", "")?;
        made.write("rust.toml", "")?;
        made.gives("a", RUN)?;
        made.write("status", "0")?;
        Ok(made)
    }

    fn at(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    fn write(&self, name: &str, text: &str) -> crate::Result<()> {
        Ok(fs::write(self.at(name), text)?)
    }

    fn read(&self, name: &str) -> crate::Result<String> {
        Ok(fs::read_to_string(self.at(name))?)
    }

    /// The source has the test `name` alone, which passes with `record`.
    fn gives(&self, name: &str, record: &str) -> crate::Result<()> {
        self.write("demo/a.hgl", &source(name))?;
        self.reports(&[(name, "demo/a.hgl")], record)
    }

    /// The run passes each test of `cases`, in the file beside its name, and
    /// has the record `record`.
    fn reports(&self, cases: &[(&str, &str)], record: &str) -> crate::Result<()> {
        let results = cases.iter().map(|(name, file)| {
            let mut case = passed(&format!("demo::{name}"));
            case.site.place = Place {
                file: self.at(file).display().to_string(),
                line: 2,
                column: 6,
            };
            case
        });
        let results: Vec<_> = results.collect();
        fs::write(self.at("results.json"), serde_json::to_vec(&results)?)?;
        self.write("record.txt", record)
    }

    fn run(&self, more: &[&str]) -> crate::Result<u8> {
        let (hgl, root) = (self.at("hgl"), self.at(""));
        let mut arguments = vec!["tool", "judge", "--hgl", hgl.to_str().unwrap()];
        arguments.extend(["--root", root.to_str().unwrap()]);
        arguments.extend(more);
        crate::run(crate::Arguments::try_parse_from(arguments).unwrap().mode)
    }

    /// What the command says of input that it cannot use: exit status 2.
    fn unreadable(&self, more: &[&str]) -> String {
        let error = self.run(more).unwrap_err();
        assert!(error.is::<records::Unreadable>(), "{error}");
        error.to_string()
    }
}

/// It writes the expected record, judges a run by it, and finds a wrong cell, a
/// case that is not reported and a wrong exit status.
#[test]
fn the_command_writes_the_record_and_judges_by_it() -> crate::Result<()> {
    let pack = Workspace::new()?;
    // Nothing is expected yet.
    pack.unreadable(&["--target", "hgraph"]);
    assert_eq!(pack.run(&WRITE)?, 0);
    // The lock is a file of its own, and stays.
    assert!(pack.at("conformance/.judge.lock").exists());
    assert_eq!(
        pack.read("demo.txt")?,
        RUN.replace("target hgraph", "expected")
    );
    assert_eq!(pack.run(&["--target", "hgl-rust", "--folder", "demo"])?, 0);
    pack.unreadable(&["--target", "hgraph", "--folder", "gone"]);
    pack.unreadable(&["--target", "elsewhere"]);
    // No other target writes what it is then held to.
    pack.unreadable(&["--target", "hgl-rust", "--write-expected"]);

    // Two folders with one case are no pack, so neither record is written:
    // not both at once, and not one beside that of the other.
    let more = "[[folder]]\nname = \"more\"\nroot = \"demo\"\nexpected = \"more.txt\"\n";
    pack.write("conformance/pack.toml", &format!("{more}{PACK}"))?;
    pack.unreadable(&[&WRITE[..], &["--folder", "more"]].concat());
    fs::remove_file(pack.at("demo.txt"))?;
    pack.unreadable(&WRITE);
    assert!(!pack.at("more.txt").exists() && !pack.at("demo.txt").exists());
    // With no record of the other, one can be written.
    assert_eq!(pack.run(&[&WRITE[..], &["--folder", "demo"]].concat())?, 0);
    pack.write("conformance/pack.toml", PACK)?;

    pack.write("status", "1")?;
    assert_eq!(pack.run(&["--target", "hgraph"])?, 1);
    pack.write("status", "0")?;
    pack.write("record.txt", &RUN.replace("cell 0 1", "cell 0 2"))?;
    assert_eq!(pack.run(&["--target", "hgraph"])?, 1);
    pack.write("record.txt", RUN)?;
    pack.write(
        "demo/a.hgl",
        "module demo\ntest a { assert true }\ntest b { assert true }\n",
    )?;
    assert_eq!(pack.run(&["--target", "hgraph"])?, 1);
    // Nor is a record then written.
    fs::remove_file(pack.at("demo.txt"))?;
    assert_eq!(pack.run(&WRITE)?, 1);
    assert!(!pack.at("demo.txt").exists());
    Ok(())
}

/// TST-14: a result under the earlier name of a test is none of the test that
/// is written, though its place and its record are as before.
#[test]
fn a_renamed_test_needs_a_result_of_its_own() -> crate::Result<()> {
    let pack = Workspace::new()?;
    assert_eq!(pack.run(&WRITE)?, 0);
    pack.write("demo/a.hgl", "module demo\ntest b { assert true }\n")?;
    assert_eq!(pack.run(&["--target", "hgraph"])?, 1);
    assert_eq!(pack.run(&WRITE)?, 1);
    Ok(())
}

/// A record takes the place of no source, by a link of either kind, and of
/// nothing outside the workspace or that is no regular file.
#[test]
fn a_record_is_written_only_to_a_file_of_its_own() -> crate::Result<()> {
    let pack = Workspace::new()?;
    let source = pack.read("demo/a.hgl")?;
    let record = pack.at("demo.txt");

    symlink("demo/a.hgl", &record)?;
    let said = pack.unreadable(&WRITE);
    assert!(said.contains("is the source"), "{said}");
    fs::remove_file(&record)?;
    fs::hard_link(pack.at("demo/a.hgl"), &record)?;
    let said = pack.unreadable(&WRITE);
    assert!(said.contains("is the source"), "{said}");
    fs::remove_file(&record)?;
    assert_eq!(pack.read("demo/a.hgl")?, source);

    let outside = tempfile::tempdir()?;
    let notes = outside.path().join("notes.txt");
    fs::write(&notes, "notes")?;
    symlink(&notes, &record)?;
    let said = pack.unreadable(&WRITE);
    assert!(said.contains("outside the workspace"), "{said}");
    assert_eq!(fs::read_to_string(&notes)?, "notes");
    fs::remove_file(&record)?;

    pack.write("notes.txt", "notes")?;
    symlink("missing/../notes.txt", &record)?;
    pack.unreadable(&WRITE);
    assert_eq!(pack.read("notes.txt")?, "notes");
    fs::remove_file(&record)?;

    // A last slash asks for a directory, which no record is.
    for end in ["ref.txt/", "ref.txt/."] {
        symlink(end, &record)?;
        pack.unreadable(&WRITE);
        assert!(!pack.at("ref.txt").exists());
        fs::remove_file(&record)?;
    }

    fs::create_dir(&record)?;
    let said = pack.unreadable(&WRITE);
    assert!(said.contains("no regular file"), "{said}");
    fs::remove_dir(&record)?;

    // A link to a file of the workspace is followed, and stays.
    symlink("notes.txt", &record)?;
    assert_eq!(pack.run(&WRITE)?, 0);
    assert!(record.is_symlink());
    assert!(pack.read("notes.txt")?.starts_with("expected\n"));
    Ok(())
}

/// A link that changes while the compiler runs is checked as it is then.
#[test]
fn a_record_is_written_where_it_was_checked() -> crate::Result<()> {
    let pack = Workspace::new()?;
    let source = pack.read("demo/a.hgl")?;
    pack.write("during", "ln -s demo/a.hgl \"$here/demo.txt\"\n")?;
    let said = pack.unreadable(&WRITE);
    assert!(said.contains("is the source"), "{said}");
    assert!(pack.at("demo.txt").is_symlink());
    assert_eq!(pack.read("demo/a.hgl")?, source);
    Ok(())
}

/// A new record is no source of the next run: by its own name, or by a link
/// with the name of a source that has led to nothing so far.
#[test]
fn a_record_does_not_become_a_source() -> crate::Result<()> {
    let pack = Workspace::new()?;
    let layout = PACK.replace("demo.txt", "demo/new.hgl");
    pack.write("conformance/pack.toml", &layout)?;
    let said = pack.unreadable(&WRITE);
    assert!(said.contains("would become a source"), "{said}");
    assert!(!pack.at("demo/new.hgl").exists());

    symlink("../demo.txt", pack.at("demo/new.hgl"))?;
    for layout in [layout.as_str(), PACK] {
        pack.write("conformance/pack.toml", layout)?;
        let said = pack.unreadable(&WRITE);
        assert!(said.contains("would become a source"), "{said}");
        assert!(!pack.at("demo.txt").exists());
    }
    Ok(())
}

/// Nor does it give one by a directory that is made for it, or by a link from
/// the sources to the directory that it is in.
#[test]
fn a_record_gives_no_source_by_a_link() -> crate::Result<()> {
    for (link, end, expected) in [
        (
            "demo/new.hgl",
            "../missing/../missing/ref.txt",
            "missing/ref.txt",
        ),
        ("demo/new.hgl", "../missing/../notes.txt", "missing/ref.txt"),
        ("demo/more", "../missing/../lib", "missing/ref.txt"),
        ("demo/more", "../missing", "missing/deep/ref.hgl"),
        ("demo/more", "../records", "records/ref.hgl"),
    ] {
        let pack = Workspace::new()?;
        pack.write("notes.txt", "notes")?;
        fs::create_dir(pack.at("records"))?;
        fs::create_dir(pack.at("lib"))?;
        pack.write("lib/b.hgl", "module lib\n")?;
        symlink(end, pack.at(link))?;
        pack.write("conformance/pack.toml", &PACK.replace("demo.txt", expected))?;
        let said = pack.unreadable(&WRITE);
        assert!(said.contains("would become a source"), "{end}: {said}");
        assert!(!pack.at("missing").exists() && !pack.at(expected).exists());
    }
    Ok(())
}

/// A link that leads to a directory from then on is in order where that one
/// has no source. What it has is asked in turn, by its own links.
#[test]
fn a_record_can_open_a_directory_without_sources() -> crate::Result<()> {
    let pack = Workspace::new()?;
    let layout = PACK.replace("demo.txt", "missing/ref.txt");
    pack.write("conformance/pack.toml", &layout)?;
    fs::create_dir(pack.at("empty"))?;
    symlink("../missing/../empty", pack.at("demo/more"))?;
    for (end, wrong) in [
        ("../missing/ref.txt", "would become a source"),
        ("../missing/../empty", "would be a loop"),
    ] {
        symlink(end, pack.at("empty/new.hgl"))?;
        let said = pack.unreadable(&WRITE);
        assert!(said.contains(wrong), "{end}: {said}");
        assert!(!pack.at("missing").exists());
        fs::remove_file(pack.at("empty/new.hgl"))?;
    }
    assert_eq!(pack.run(&WRITE)?, 0);
    assert!(pack.at("demo/more").is_dir());
    assert_eq!(pack.run(&["--target", "hgraph"])?, 0);
    Ok(())
}

/// Outside the directories of the sources a record can have the name of one,
/// and a link that still leads nowhere does not hinder it.
#[test]
fn a_record_outside_the_sources_has_any_name() -> crate::Result<()> {
    let pack = Workspace::new()?;
    let layout = PACK.replace("demo.txt", "records/reference.hgl");
    pack.write("conformance/pack.toml", &layout)?;
    symlink("../gone/../records/reference.hgl", pack.at("demo/new.hgl"))?;
    // It is new at first, and then there.
    for _ in 0..2 {
        assert_eq!(pack.run(&WRITE)?, 0);
        assert!(
            pack.read("records/reference.hgl")?
                .starts_with("expected\n")
        );
        assert_eq!(pack.run(&["--target", "hgraph"])?, 0);
    }
    Ok(())
}

/// The sources are in a directory of the workspace, also through a link, and
/// can be the workspace itself.
#[test]
fn the_sources_are_in_the_workspace() -> crate::Result<()> {
    let pack = Workspace::new()?;
    let outside = tempfile::tempdir()?;
    symlink(outside.path(), pack.at("linked"))?;
    for (root, wrong) in [
        ("linked", "outside the workspace"),
        ("none.toml", "is no directory"),
        ("gone", "is no directory"),
    ] {
        let layout = PACK.replace("root = \"demo\"", &format!("root = \"{root}\""));
        pack.write("conformance/pack.toml", &layout)?;
        for arguments in [&["--target", "hgraph"][..], &WRITE] {
            let said = pack.unreadable(arguments);
            assert!(said.contains(wrong), "{said}");
        }
    }
    pack.write(
        "conformance/pack.toml",
        &PACK.replace("root = \"demo\"", "root = \".\""),
    )?;
    // The link is now below the root of the sources.
    let said = pack.unreadable(&WRITE);
    assert!(said.contains("linked leads outside"), "{said}");
    fs::remove_file(pack.at("linked"))?;
    // The compiler names a file by the root that it is given.
    let results = pack.read("results.json")?;
    pack.write(
        "results.json",
        &results.replace("/demo/a.hgl", "/./demo/a.hgl"),
    )?;
    assert_eq!(pack.run(&WRITE)?, 0);
    assert_eq!(pack.run(&["--target", "hgraph"])?, 0);
    Ok(())
}

/// The pack that is left after a record is written can be read: every pending
/// list is there, and names no case that the new record lacks.
#[test]
fn a_rewrite_keeps_the_cases_that_are_listed() -> crate::Result<()> {
    let pack = Workspace::new()?;
    fs::remove_file(pack.at("rust.toml"))?;
    let said = pack.unreadable(&WRITE);
    assert!(said.contains("rust.toml"), "{said}");
    assert!(!pack.at("demo.txt").exists());
    pack.write("rust.toml", "")?;
    assert_eq!(pack.run(&WRITE)?, 0);
    let old = pack.read("demo.txt")?;
    pack.write("rust.toml", "\"a window\" = [\"demo::a\"]\n")?;
    let renamed = RUN.replace("demo::a", "demo::b");
    pack.gives("b", &renamed)?;
    let said = pack.unreadable(&WRITE);
    assert!(
        said.contains("rust.toml") && said.contains("demo::a has no expected record"),
        "{said}"
    );
    assert_eq!(pack.read("demo.txt")?, old);
    // The list is renamed first, then the record is written.
    pack.write("rust.toml", "\"a window\" = [\"demo::b\"]\n")?;
    assert_eq!(pack.run(&WRITE)?, 0);
    assert_eq!(pack.run(&["--target", "hgraph"])?, 0);
    Ok(())
}

/// A record that is cut short is unreadable, whether it is judged or written.
#[test]
fn a_record_that_is_cut_short_has_one_exit_status() -> crate::Result<()> {
    let pack = Workspace::new()?;
    assert_eq!(pack.run(&WRITE)?, 0);
    pack.write("record.txt", "target hgraph\ntest demo::a\n")?;
    for arguments in [&["--target", "hgraph"][..], &WRITE] {
        let said = pack.unreadable(arguments);
        assert!(said.contains("ends within the test demo::a"), "{said}");
    }
    Ok(())
}

/// The lock is a new file as a record is: it gives the sources none, and is
/// made nowhere else by a link, also by one that is made during the run.
#[test]
fn the_lock_is_a_file_of_its_own() -> crate::Result<()> {
    let outside = tempfile::tempdir()?;
    let made = outside.path().join("made");
    let made = made.to_str().unwrap();
    let lock = "conformance/.judge.lock";
    for (link, end, wrong) in [
        ("demo/extra.hgl", "../conformance/.judge.lock", "a source"),
        (lock, made, "is a link"),
        (lock, "../made", "is a link"),
    ] {
        for during in [false, true] {
            let pack = Workspace::new()?;
            if during {
                pack.write("during", &format!("ln -s '{end}' \"$here/{link}\"\n"))?;
            } else {
                symlink(end, pack.at(link))?;
            }
            let said = pack.unreadable(&WRITE);
            assert!(said.contains(wrong), "{link} {during}: {said}");
            // `exists` follows a link: neither it nor its end is made.
            assert!(!pack.at(lock).exists() && !pack.at("made").exists());
            assert!(!Path::new(made).exists() && !pack.at("demo.txt").exists());
        }
    }
    Ok(())
}

/// A named pipe in the place of a file of the pack is refused, and no writer
/// is waited for: a command that waits fails here by the limit.
#[test]
fn a_named_pipe_is_not_waited_for() -> crate::Result<()> {
    let more = "[[folder]]\nname = \"more\"\nroot = \"demo\"\nexpected = \"more.txt\"\n";
    let judged = vec!["--target", "hgraph"];
    for (pipe, arguments) in [
        ("rust.toml", WRITE.to_vec()),
        ("rust.toml", judged.clone()),
        ("more.txt", [&WRITE[..], &["--folder", "demo"]].concat()),
        ("conformance/pack.toml", judged),
    ] {
        let pack = Workspace::new()?;
        if pipe == "more.txt" {
            pack.write("conformance/pack.toml", &format!("{more}{PACK}"))?;
        } else {
            assert_eq!(pack.run(&WRITE)?, 0);
            fs::remove_file(pack.at(pipe))?;
        }
        nix::unistd::mkfifo(&pack.at(pipe), nix::sys::stat::Mode::S_IRWXU)?;
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || sender.send(pack.unreadable(&arguments)));
        let said = receiver
            .recv_timeout(std::time::Duration::from_secs(60))
            .map_err(|error| format!("{pipe}: {error}"))?;
        assert!(said.contains("is no regular file"), "{pipe}: {said}");
    }
    Ok(())
}

/// The pack is read again under the lock: by a new one, the place of a record
/// can be that of a pending list.
#[test]
fn a_pack_that_changes_during_the_run_is_refused() -> crate::Result<()> {
    let pack = Workspace::new()?;
    let list = "\"a window\" = []\n";
    pack.write("demo.txt", list)?;
    let changed = PACK
        .replace("demo.txt", "new.txt")
        .replace("rust.toml", "demo.txt");
    pack.write("changed.toml", &changed)?;
    pack.write(
        "during",
        "cp \"$here/changed.toml\" \"$here/conformance/pack.toml\"\n",
    )?;
    let said = pack.unreadable(&WRITE);
    assert!(said.contains("changed during the run"), "{said}");
    assert_eq!(pack.read("demo.txt")?, list);
    assert!(!pack.at("new.txt").exists());
    // The next run is by the new pack.
    assert_eq!(pack.run(&WRITE)?, 0);
    assert_eq!(pack.read("demo.txt")?, list);
    assert!(pack.at("new.txt").exists());
    Ok(())
}

/// A new pack can have sources to which the lock would give one. It is refused
/// before the lock is made.
#[test]
fn a_pack_that_changes_during_the_run_gets_no_lock() -> crate::Result<()> {
    let pack = Workspace::new()?;
    let lock = "conformance/.judge.lock";
    fs::create_dir(pack.at("more"))?;
    symlink(format!("../{lock}"), pack.at("more/extra.hgl"))?;
    let more = "[[folder]]\nname = \"more\"\nroot = \"more\"\nexpected = \"more.txt\"\n";
    pack.write("changed.toml", &format!("{more}{PACK}"))?;
    pack.write(
        "during",
        "cp \"$here/changed.toml\" \"$here/conformance/pack.toml\"\n",
    )?;
    let said = pack.unreadable(&WRITE);
    assert!(said.contains("changed during the run"), "{said}");
    assert!(!pack.at(lock).exists() && !pack.at("demo.txt").exists());
    Ok(())
}

/// A walk of the sources skips a link that leads nowhere, and ends with an
/// error at one that goes through a file as if it were a directory. No new
/// file makes the one into the other.
#[test]
fn a_record_breaks_no_link_of_the_sources() -> crate::Result<()> {
    for (end, expected) in [
        ("../demo.txt/subdir", "demo.txt"),
        ("../demo.txt/", "demo.txt"),
        ("../demo.txt/../lib", "demo.txt"),
        ("../missing/ref.txt/subdir", "missing/ref.txt"),
        ("../missing/../notes.txt/subdir", "missing/ref.txt"),
        ("../conformance/.judge.lock/subdir", "demo.txt"),
    ] {
        let pack = Workspace::new()?;
        pack.write("notes.txt", "notes")?;
        fs::create_dir(pack.at("lib"))?;
        symlink(end, pack.at("demo/more"))?;
        pack.write("conformance/pack.toml", &PACK.replace("demo.txt", expected))?;
        let said = pack.unreadable(&WRITE);
        assert!(said.contains("its link would fail"), "{end}: {said}");
        assert!(!pack.at(expected).exists() && !pack.at("missing").exists());
    }
    Ok(())
}

/// A workspace whose folder has a file link and a directory link to sources
/// elsewhere in the workspace, and a directory outside it with the same ones.
fn linked() -> crate::Result<(Workspace, tempfile::TempDir)> {
    let (pack, outside) = (Workspace::new()?, tempfile::tempdir()?);
    for shared in [pack.at("shared"), outside.path().to_path_buf()] {
        fs::create_dir_all(shared.join("below"))?;
        fs::write(shared.join("b.hgl"), source("b"))?;
        fs::write(shared.join("below/c.hgl"), source("c"))?;
    }
    symlink("../shared/b.hgl", pack.at("demo/file.hgl"))?;
    symlink("../shared/below", pack.at("demo/directory"))?;
    let (head, test) = RUN.split_once('\n').unwrap();
    let tests = ["a", "b", "c"].map(|name| test.replace("demo::a", &format!("demo::{name}")));
    pack.reports(
        &[
            ("a", "demo/a.hgl"),
            ("b", "demo/file.hgl"),
            ("c", "demo/directory/c.hgl"),
        ],
        &format!("{head}\n{}", tests.concat()),
    )?;
    Ok((pack, outside))
}

/// What the judge says of the link `link` of the workspace `pack`.
fn leads_outside(pack: &Workspace, link: &str) -> String {
    let link = pack.at(link);
    format!(
        "demo: the link {} leads outside the workspace",
        link.display()
    )
}

/// A link to another place in the workspace is followed. One to nothing is no
/// source, wherever it points.
#[test]
fn a_link_that_stays_in_the_workspace_is_followed() -> crate::Result<()> {
    let (pack, outside) = linked()?;
    symlink(outside.path().join("gone"), pack.at("demo/.#lock.hgl"))?;
    assert_eq!(pack.run(&WRITE)?, 0);
    assert_eq!(pack.run(&["--target", "hgraph"])?, 0);
    Ok(())
}

/// A link that leads outside the workspace is refused before the compiler
/// starts: to a file, to a directory, and behind a link that stays inside.
#[test]
fn a_link_that_leads_outside_the_workspace_is_refused() -> crate::Result<()> {
    let (pack, outside) = linked()?;
    assert_eq!(pack.run(&WRITE)?, 0);
    pack.write("during", ": > \"$here/started\"\n")?;
    for (target, link, named) in [
        ("b.hgl", "demo/out.hgl", "demo/out.hgl"),
        ("below", "demo/out", "demo/out"),
        ("b.hgl", "shared/below/out.hgl", "demo/directory/out.hgl"),
    ] {
        symlink(outside.path().join(target), pack.at(link))?;
        for arguments in [&["--target", "hgraph"][..], &WRITE] {
            assert_eq!(pack.unreadable(arguments), leads_outside(&pack, named));
        }
        fs::remove_file(pack.at(link))?;
    }
    assert!(!pack.at("started").exists());
    Ok(())
}

/// So is one that is led outside while the compiler runs, to a source with the
/// same case at the same place.
#[test]
fn a_link_that_changes_during_the_run_is_refused() -> crate::Result<()> {
    for (link, target) in [("demo/file.hgl", "b.hgl"), ("demo/directory", "below")] {
        for arguments in [&["--target", "hgraph"][..], &WRITE] {
            let (pack, outside) = linked()?;
            assert_eq!(pack.run(&WRITE)?, 0);
            if arguments == WRITE {
                fs::remove_file(pack.at("demo.txt"))?;
            }
            let target = outside.path().join(target);
            // Made here, so that no path is quoted for the shell. The old link
            // goes first: `mv` would move into the directory that it leads to.
            symlink(&target, pack.at("next"))?;
            pack.write(
                "during",
                &format!("rm \"$here/{link}\"\nmv \"$here/next\" \"$here/{link}\"\n"),
            )?;
            assert_eq!(pack.unreadable(arguments), leads_outside(&pack, link));
            // The run did change it, and a refused run writes nothing.
            assert_eq!(fs::read_link(pack.at(link))?, target);
            assert_eq!(pack.at("demo.txt").exists(), arguments != WRITE);
        }
    }
    Ok(())
}

/// So is the root of a folder that is led outside while the compiler runs, to
/// a copy with the same case at the same place. Within the workspace it may be
/// a link.
#[test]
fn a_root_that_changes_during_the_run_is_refused() -> crate::Result<()> {
    for arguments in [&["--target", "hgraph"][..], &WRITE] {
        let (pack, outside) = (Workspace::new()?, tempfile::tempdir()?);
        fs::write(outside.path().join("a.hgl"), source("a"))?;
        fs::rename(pack.at("demo"), pack.at("local"))?;
        symlink("local", pack.at("demo"))?;
        assert_eq!(pack.run(&WRITE)?, 0);
        assert_eq!(pack.run(&["--target", "hgraph"])?, 0);
        if arguments == WRITE {
            fs::remove_file(pack.at("demo.txt"))?;
        }
        symlink(outside.path(), pack.at("next"))?;
        pack.write(
            "during",
            "rm \"$here/demo\"\nmv \"$here/next\" \"$here/demo\"\n",
        )?;
        let said = pack.unreadable(arguments);
        assert!(
            said.starts_with("demo: ") && said.ends_with("outside the workspace"),
            "{said}"
        );
        // The run did change it, and a refused run writes nothing.
        assert_eq!(fs::read_link(pack.at("demo"))?, outside.path());
        assert_eq!(pack.at("demo.txt").exists(), arguments != WRITE);
    }
    Ok(())
}
