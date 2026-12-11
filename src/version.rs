//! Single version source (AGENTS.md §Versioning lockstep X.Y.Z.B).
//! Cargo.toml mirrors X.Y.Z only (semver has no 4th component).

pub const MAJOR: u32 = 0;
pub const MINOR: u32 = 3;
pub const PATCH: u32 = 0;
#[allow(dead_code)] // fourth component; FULL below is the stamped form
pub const BUILD: u32 = 0;

pub const FULL: &str = "0.3.0.0";
pub const DISPLAY: &str = "0.3";

#[cfg(test)]
mod tests {
    #[test]
    fn cargo_version_mirrors_xyz() {
        let ours = format!("{}.{}.{}", super::MAJOR, super::MINOR, super::PATCH);
        assert_eq!(ours, env!("CARGO_PKG_VERSION"));
        assert_eq!(super::FULL, "0.3.0.0");
        assert_eq!(super::DISPLAY, "0.3");
    }
}
