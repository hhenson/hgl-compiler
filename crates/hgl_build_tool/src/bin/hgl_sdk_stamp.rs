//! Private entry point for CMake, packaging and SDK reuse, in that order.
//! Cargo packs it with the tests. A source build can compile it directly.

#[path = "../sdk_stamp.rs"]
mod sdk_stamp;

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [file, tag, commit, rest @ ..] = args.as_slice() else {
        return Err("missing SDK stamp or pins".into());
    };
    let stamp = sdk_stamp::Stamp::read(file.as_ref()).map_err(|e| format!("{file}: {e}"))?;
    stamp.verify(tag, commit, rest.first().map(String::as_str))?;
    match rest {
        [] | [_] => Ok(()),
        [_, deps, rpath] => {
            stamp.require("dependencies", Some(deps))?;
            stamp.require("install-rpath", (!rpath.is_empty()).then_some(rpath))
        }
        _ => Err("unexpected SDK stamp arguments".into()),
    }
}
