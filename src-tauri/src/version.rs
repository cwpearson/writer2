/// The Cargo package version, e.g. `2.0.0`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The short git SHA of the build, suffixed with `-dirty` when the working tree
/// had uncommitted changes. `None` when git was unavailable at build time.
pub fn git_sha() -> Option<&'static str> {
    match option_env!("WRITER_GIT_SHA") {
        Some(sha) if !sha.is_empty() && sha != "unknown" => Some(sha),
        _ => None,
    }
}

/// Human-readable version for display, e.g. `2.0.0 (deeca8c2-dirty)`.
pub fn display() -> String {
    match git_sha() {
        Some(sha) => format!("{VERSION} ({sha})"),
        None => VERSION.to_string(),
    }
}

/// Copyright line for the About panel, stamped with the build year.
pub fn copyright() -> String {
    let year = env!("WRITER_BUILD_YEAR");
    format!("Copyright (c) {year} Carl Pearson")
}
