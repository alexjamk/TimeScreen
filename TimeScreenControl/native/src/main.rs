#![windows_subsystem = "windows"]
use anyhow::{ensure, Context, Result};
use chrono::{Duration, Local, NaiveDateTime as Time};
use serde_json::{json, Value as V};
mod background;
mod lock;
mod panel;
mod policy;
mod position;
mod remote;
mod store;
#[cfg(test)]
mod tests;
mod ui;
mod update;
mod win;
#[cfg(test)]
fn dir() -> std::path::PathBuf {
    tests::ROOT.with(Clone::clone)
}
use policy::*;
use store::*;
fn now() -> Time {
    Local::now().naive_local()
}
#[cfg(not(test))]
fn dir() -> std::path::PathBuf {
    std::path::PathBuf::from(r"C:\ProgramData\TimeScreen")
}
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args) {
        if args.is_empty() || args[0] == "--settings" {
            ui::message(&e.to_string())
        }
        std::process::exit(1)
    }
}
fn run(a: &[String]) -> Result<()> {
    match a.first().map(String::as_str) {
        Some("--preview") => ui::preview(),
        Some("--check-config") if win::admin() => {
            config()?;
            for file in ["remote_state.json", "break_state.json"] {
                ensure!(read(file)?.is_object(), "invalid state");
            }
            Ok(())
        }
        Some("--service") => win::service(),
        Some("--startup") if a == ["--startup", "auto", "install"] => win::install(),
        Some("--agent") => ui::agent(a.get(1).context("id")?.parse()?),
        Some("--grant") if win::admin() => {
            let u = win::current()?;
            change(|c| {
                ensure!(selected(c, &u), "user");
                grant(c, &u, 10, None, now())
            })
        }
        None if !win::admin() => win::elevate("--settings"),
        Some("--preview-settings") => panel::open(true).inspect_err(|e| eprintln!("{e}")),
        None | Some("--settings") if win::admin() => panel::open(false).or_else(|_| ui::settings()),
        _ => anyhow::bail!("Недоступно"),
    }
}
