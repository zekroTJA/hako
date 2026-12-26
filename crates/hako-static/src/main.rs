//! Renders a Hako workspace as a static, read-only website that looks like the app.

mod image;
mod page;
mod render;
mod site;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use hako_lib::theme::{self, ACCENTS};

/// Renders a Hako workspace as a static, read-only website.
#[derive(Parser)]
#[command(version)]
pub struct Args {
    /// The workspace's folder
    workspace: PathBuf,
    /// The folder to write the website to
    #[arg(short, long, value_name = "DIR", default_value = "site")]
    output: PathBuf,
    #[arg(short, long, value_name = "COLOR", default_value = ACCENTS[0].0)]
    #[arg(value_parser = accent, help = accent_help())]
    accent: [u8; 3],
    /// The website's name [default: the name of the workspace's folder]
    #[arg(short, long, value_name = "NAME")]
    title: Option<String>,
    /// The note to start on, by its title or path [default: "index" or "readme" at the top level,
    /// else the first note]
    #[arg(long, value_name = "NOTE")]
    home: Option<String>,
    /// Write into a folder that has other files in it, replacing those with the same names
    #[arg(short, long)]
    force: bool,
}

fn accent_names() -> String {
    ACCENTS.map(|(name, _)| name).join(", ")
}

fn accent_help() -> String {
    format!(
        "The accent color: {}, or a hex code like \"#7c6cf0\"",
        accent_names()
    )
}

fn accent(s: &str) -> Result<[u8; 3], String> {
    theme::accent(s).ok_or_else(|| format!("use one of {}, or a hex code", accent_names()))
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn main() -> ExitCode {
    let args = Args::parse();
    match site::build(&args) {
        Ok(done) => {
            println!(
                "Wrote {} and {} to {}",
                count(done.notes, "note"),
                count(done.files, "attached file"),
                args.output.display()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn the_command_line_is_sound() {
        Args::command().debug_assert();
        let accent = |a: &str| Args::try_parse_from(["hako-static", ".", "--accent", a]);
        assert_eq!(accent("teal").unwrap().accent, [0x1a, 0xa3, 0x9a]);
        assert_eq!(accent("#102030").unwrap().accent, [0x10, 0x20, 0x30]);
        assert!(accent("mauve").is_err());
    }
}
