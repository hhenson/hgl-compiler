//! Keep path auditing independent of a file's spelling or ELF compression.

use super::*;

#[test]
fn a_forbidden_include_flag_is_detected() -> Result<()> {
    let root = tempfile::tempdir()?;
    let bundle = root.path().canonicalize()?;
    let build = bundle.join("forbidden-build");
    fs::write(
        bundle.join("arguments.txt"),
        format!("-I{}/x\n", build.display()),
    )?;
    let error = verify_paths(&bundle, &[build], None)
        .unwrap_err()
        .to_string();
    assert!(error.contains("build path in arguments.txt:"), "{error}");
    Ok(())
}

/// The shared walk asks for a directory where a link's target ends in `/`
/// or `/.`, as the system does. What an error means is the caller's to
/// say: the audit takes it for a missing tail (#3706).
#[cfg(unix)]
#[test]
fn a_link_target_keeps_its_directory_requirement() -> Result<()> {
    use std::os::unix::fs::symlink;

    let strict = |part: &Path| match part.symlink_metadata() {
        Ok(entry) if entry.is_symlink() => part.read_link().map(Some),
        Ok(_) => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    };
    let scratch = tempfile::tempdir()?;
    let root = scratch.path().canonicalize()?;
    fs::write(root.join("file"), "")?;
    fs::create_dir(root.join("directory"))?;
    for name in ["file", "directory", "missing"] {
        for (i, ending) in ["", "/", "/."].into_iter().enumerate() {
            let link = root.join(format!("{name}{i}"));
            symlink(format!("{name}{ending}"), &link)?;
            let found = resolve_path::resolve_path(&link, strict);
            if name == "file" && i > 0 {
                let error = found.expect_err(ending);
                assert_eq!(error.kind(), io::ErrorKind::NotADirectory);
            } else {
                assert_eq!(found?, root.join(name), "{name}{ending}");
            }
            assert_eq!(resolved(&link)?, root.join(name));
        }
    }
    Ok(())
}

#[test]
fn a_home_component_in_a_license_url_is_allowed() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let root = scratch.path().canonicalize()?;
    fs::write(
        root.join("LICENSE.txt"),
        "https://example.com/crates/home/license\n",
    )?;
    verify_paths(&root, &[], None)
}

#[test]
fn paths_after_a_rejected_match_are_checked() -> Result<()> {
    for (file, contents, diagnostic) in [
        (
            "katex.txt",
            "see x/home/a:/home/sample/build\n",
            "build path in katex.txt: /home/sample/build",
        ),
        (
            "simdjson.h",
            "// x/Users/a,/Users/sample/build\n",
            "build path in simdjson.h: /Users/sample/build",
        ),
        (
            "hgraphConfig.cmake",
            "set(X \"https://example.com/a:/opt/sample/build\")\n",
            "external path in hgraphConfig.cmake",
        ),
        (
            "hgl-sdk.txt",
            "x/home/a:/home/sample/build\n",
            "build path in hgl-sdk.txt: /home/sample/build",
        ),
    ] {
        let scratch = tempfile::tempdir()?;
        let bundle = scratch.path().canonicalize()?;
        fs::write(bundle.join(file), contents)?;
        let error = verify_paths(&bundle, &[], None)
            .expect_err(file)
            .to_string();
        assert!(error.contains(diagnostic), "{error}");
    }
    Ok(())
}

#[test]
fn shipped_sources_are_audited_without_treating_compile_flags_as_metadata() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let bundle = scratch.path().canonicalize()?;
    let sources = Path::new("hgraph-source");
    let file = sources.join("src/CMakeLists.txt");
    fs::create_dir_all(bundle.join(sources).join("src"))?;
    let contents = "target_compile_options(runtime PRIVATE /bigobj)\n";
    fs::write(bundle.join(&file), contents)?;
    verify_paths(&bundle, &[], Some(sources))?;

    let build = bundle.join("forbidden-build");
    fs::write(
        bundle.join(&file),
        format!("{contents}include({}/flags.cmake)\n", build.display()),
    )?;
    let error = verify_paths(&bundle, &[build], Some(sources))
        .unwrap_err()
        .to_string();
    assert!(error.contains("build path in "), "{error}");

    fs::write(bundle.join("hgl-sdk.txt"), "path=/some/other/place\n")?;
    let error = verify_paths(&bundle, &[], Some(sources))
        .unwrap_err()
        .to_string();
    assert!(error.contains("external path in hgl-sdk.txt"), "{error}");
    Ok(())
}

#[cfg(target_os = "linux")]
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: cc and objcopy")]
#[test]
fn a_forbidden_path_in_legacy_gnu_compressed_debug_is_detected() -> Result<()> {
    let available = |name| {
        Command::new(name)
            .arg("--version")
            .output()
            .is_ok_and(|result| result.status.success())
    };
    if !available("cc") || !available("objcopy") {
        return Ok(());
    }
    let scratch = tempfile::tempdir()?;
    let root = scratch.path().canonicalize()?;
    let build = root.join("forbidden-build");
    let bundle = root.join("bundle");
    fs::create_dir(&build)?;
    fs::create_dir(&bundle)?;
    fs::write(
        build.join("sample.c"),
        "int twice(int value) { return value + value; }\n",
    )?;
    let library = bundle.join("library.so");
    output(
        Command::new("cc")
            .args(["-g", "-gdwarf-4", "-fPIC", "-shared", "sample.c", "-o"])
            .arg(&library)
            .current_dir(&build),
    )?;
    output(
        Command::new("objcopy")
            .arg("--compress-debug-sections=zlib-gnu")
            .arg(&library),
    )?;
    // Retain only legacy names so uncompressed sections cannot trigger decoding.
    output(
        Command::new("objcopy")
            .arg("--remove-section=.debug_*")
            .arg(&library),
    )?;
    let bytes = fs::read(&library)?;
    let contains = |bit: &[u8]| bytes.windows(bit.len()).any(|window| window == bit);
    assert!(contains(b".zdebug_info"));
    assert!(!contains(b".debug_"));
    assert!(!contains(build.as_os_str().as_encoded_bytes()));
    let error = verify_paths(&bundle, &[build], None)
        .unwrap_err()
        .to_string();
    assert!(error.contains("build path in library.so:"), "{error}");
    Ok(())
}

#[test]
fn installed_metadata_checks_include_flags_and_each_path_list_member() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let bundle = scratch.path().canonicalize()?;
    let config = bundle.join("hgraphConfig.cmake");
    for value in [
        "-I/opt/vendor/include",
        "/usr/lib/hgraph:/opt/vendor/lib",
        "/opt/vendor/lib:/usr/lib/hgraph",
    ] {
        fs::write(&config, format!("set(X \"{value}\")\n"))?;
        let error = verify_paths(&bundle, &[], None).unwrap_err().to_string();
        assert!(
            error.contains("external path in hgraphConfig.cmake"),
            "{error}"
        );
    }
    fs::write(config, "set(X \"/usr/lib/hgraph:/usr/include/hgraph\")\n")?;
    verify_paths(&bundle, &[], None)
}

#[cfg(unix)]
#[test]
fn relative_links_stay_within_the_archive_and_keep_their_metadata_type() -> Result<()> {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir()?;
    let parent = temp.path().canonicalize()?;
    let bundle = parent.join("bundle");
    fs::create_dir(&bundle)?;
    let config = bundle.join("hgraphConfig.cmake");
    let data = bundle.join("config.data");
    let external = "set(X \"/opt/vendor/sdk\")\n";
    fs::write(&config, external)?;
    assert!(verify_paths(&bundle, &[], None).is_err());
    fs::rename(&config, &data)?;
    symlink("config.data", &config)?;
    let error = verify_paths(&bundle, &[], None).unwrap_err().to_string();
    assert!(
        error.contains("external path in hgraphConfig.cmake"),
        "{error}"
    );
    fs::write(data, "set(X \"${CMAKE_CURRENT_LIST_DIR}/sdk\")\n")?;

    fs::create_dir(parent.join("debug"))?;
    let link = bundle.join("include");
    fs::create_dir(bundle.join("headers"))?;
    symlink("../debug/../bundle/headers", &link)?;
    assert!(link.is_dir());
    let error = verify_paths(&bundle, &[], None).unwrap_err().to_string();
    assert!(error.contains("link escapes the bundle"), "{error}");
    let fresh = parent.join("fresh");
    fs::create_dir(&fresh)?;
    let moved = fresh.join("bundle");
    fs::rename(&bundle, &moved)?;
    assert!(!moved.join("include").exists());
    fs::rename(&moved, &bundle)?;
    fs::remove_file(&link)?;
    symlink("headers", &link)?;
    verify_paths(&bundle, &[], None)?;
    fs::rename(&bundle, &moved)?;
    assert!(moved.join("include").is_dir());
    verify_paths(&moved, &[], None)
}
