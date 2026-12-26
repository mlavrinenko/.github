use anyhow::{Result, ensure};
use clap::{Args, ValueEnum};

#[derive(Clone, Copy, ValueEnum)]
pub(super) enum Preset {
    /// Immutable v* tags and a crates-io environment restricted to those tags.
    Rust,
}

#[derive(Args, Default)]
pub(super) struct Options {
    /// Use a built-in release policy instead of specifying tags and environment.
    #[arg(long, value_enum, conflicts_with_all = ["tags", "environment"])]
    preset: Option<Preset>,
    /// Release tag pattern without refs/tags/ (default: v*).
    #[arg(long, value_name = "PATTERN")]
    tags: Option<String>,
    /// Deployment environment to restrict to matching tags.
    #[arg(long, value_name = "NAME")]
    environment: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Policy<'a> {
    pub tags: &'a str,
    pub environment: Option<&'a str>,
}

pub(super) const CRATES_IO: &str = "crates-io";

pub(super) const RUST: Policy<'static> = Policy {
    tags: "v*",
    environment: Some(CRATES_IO),
};

impl Options {
    pub fn resolve(&self) -> Result<Policy<'_>> {
        match self.preset {
            Some(Preset::Rust) => Ok(RUST),
            None => {
                let tags = self.tags.as_deref().unwrap_or("v*");
                ensure!(
                    !tags.starts_with("refs/")
                        && !tags.contains("..")
                        && tags.split('/').all(|part| !part.is_empty()
                            && !part.starts_with('.')
                            && !part.ends_with('.')
                            && part
                                .bytes()
                                .all(|c| c.is_ascii_alphanumeric() || b".-_*".contains(&c))),
                    "expected a short tag pattern such as v* or release/*"
                );
                let environment = self.environment.as_deref();
                if let Some(name) = environment {
                    ensure!(
                        crate::valid_name(name),
                        "invalid deployment environment name"
                    );
                }
                Ok(Policy { tags, environment })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cli, Task};
    use clap::Parser;

    fn options(command: &str, flags: &[&str]) -> Options {
        let cli = Cli::try_parse_from(
            ["gh-mt", command, "owner/tool"]
                .into_iter()
                .chain(flags.iter().copied()),
        )
        .unwrap();
        match cli.command {
            Task::Protect {
                policy,
                require_pr: false,
                ..
            }
            | Task::Audit { policy, .. } => policy,
            _ => panic!("unexpected default protection mode"),
        }
    }

    #[test]
    fn preset_is_only_a_shortcut_for_generic_policy() {
        for command in ["protect", "audit"] {
            let preset = options(command, &["--preset", "rust"]);
            let manual = options(command, &["--tags", "v*", "--environment", "crates-io"]);
            assert_eq!(preset.resolve().unwrap(), manual.resolve().unwrap());
            assert_eq!(options(command, &[]).resolve().unwrap().environment, None);
            for flags in [
                ["--environment", "../private"],
                ["--tags", "refs/tags/v*"],
                ["--tags", ""],
            ] {
                let mut args = flags.to_vec();
                if flags[0] == "--tags" {
                    args.extend(["--environment", "pypi"]);
                }
                assert!(options(command, &args).resolve().is_err());
            }
        }
    }

    #[test]
    fn require_explicit_pr_mode_and_unambiguous_options() {
        let parse = |flags: &[&str]| {
            Cli::try_parse_from(
                ["gh-mt", "protect", "o/r"]
                    .into_iter()
                    .chain(flags.iter().copied()),
            )
        };
        assert!(parse(&["--check", "Linux"]).is_err());
        assert!(parse(&["--tags", "release/*"]).is_ok());
        assert!(Cli::try_parse_from(["gh-mt", "audit", "o/r", "--tags", "release/*"]).is_err());
        assert!(parse(&["--require-pr", "--check", "Linux", "--preset", "rust"]).is_ok());
        assert!(parse(&["--preset", "rust", "--tags", "other*"]).is_err());
        assert!(parse(&["--preset", "rust", "--environment", "other"]).is_err());
        assert!(Cli::try_parse_from(["gh-mt", "audit", "--crates", "o/r"]).is_ok());
    }
}
