//! Tells the linker where libmpv is, which `libmpv2-sys` does not.

fn main() -> Result<(), pkg_config::Error> {
    pkg_config::probe_library("mpv").map(|_| ())
}
