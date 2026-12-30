#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod arrange;
mod bench;
mod ear;
mod effects;
mod export_screen;
mod files;
mod gpu;
mod history;
mod icons;
mod import;
mod layers;
mod loops;
mod midi;
mod music;
mod palette;
mod projector;
mod proof;
mod rack;
mod select;
mod sheet;
mod speaker;
mod stage;
mod surface;
mod tablet;
mod theme;
mod toolbar;

use std::path::PathBuf;
use std::process::ExitCode;

use eframe::egui::{IconData, ViewportBuilder};
use nigredo::Drawing;

const USAGE: &str = "\
Usage: nigredo [FILE...] [--seed N] [--out DIR] [--track FILE]
       nigredo --version

  FILE          a drawing to open, or pictures and videos to put in it
  --seed N      start from this seed instead of a random one
  --out DIR     where exports go (default: nigredo, in your pictures folder)
  --track FILE  a piece of music to draw to";

struct Options {
    drawing: Drawing,
    out: PathBuf,
    track: Option<PathBuf>,
    files: Vec<PathBuf>,
}

fn options(mut args: impl Iterator<Item = String>) -> Result<Option<Options>, String> {
    let (mut seed, mut out, mut track, mut files) = (None, None, None, Vec::new());
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--seed" => {
                let text = value()?;
                seed = Some(text.parse().map_err(|_| format!("not a seed: {text}"))?);
            }
            "--out" => out = Some(PathBuf::from(value()?)),
            "--track" => track = Some(PathBuf::from(value()?)),
            "-h" | "--help" => return Ok(None),
            name if !name.starts_with('-') => files.push(PathBuf::from(name)),
            _ => return Err(format!("unknown option: {arg}")),
        }
    }
    let pictures = || dirs::picture_dir().or_else(dirs::home_dir).unwrap_or_default();
    Ok(Some(Options {
        drawing: seed.map_or_else(Drawing::default, Drawing::with_seed),
        out: out.unwrap_or_else(|| pictures().join("nigredo")),
        track,
        files,
    }))
}

/// The picture of the program in the lists of windows.
fn icon() -> IconData {
    let png = include_bytes!("../packaging/icon.png");
    eframe::icon_data::from_png_bytes(png).unwrap_or_default()
}

fn main() -> ExitCode {
    if std::env::args().nth(1).is_some_and(|a| a == "--version" || a == "-V") {
        println!("nigredo {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let Options { drawing, out, track, files } = match options(std::env::args().skip(1)) {
        Ok(Some(options)) => options,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(problem) => {
            eprintln!("nigredo: {problem}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let native = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("nigredo")
            .with_app_id("nigredo")
            .with_icon(icon())
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([1160.0, 480.0]),
        ..Default::default()
    };
    match eframe::run_native(
        "nigredo",
        native,
        Box::new(|cc| Ok(Box::new(app::App::new(cc, drawing, out, track, files)))),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("nigredo: {e}");
            ExitCode::FAILURE
        }
    }
}
