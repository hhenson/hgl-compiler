# Abseil

Part of [Abseil](https://github.com/abseil/abseil-cpp) 20260817.0, for the
runtime library alone (#2823). Each file is byte for byte that release's.

- `sources.txt` names the files that are compiled: those `absl::Cord` needs in a
  build with `NDEBUG` or without it.
- The headers are those of `absl::Cord`'s CMake target and of the targets it
  depends on.

Nothing here is edited. A later release replaces every file, and `sources.txt`
where a link then lacks a name in a build without `NDEBUG`.
