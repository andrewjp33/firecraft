//! FireCraft started as the PNG optimizer (`firecraft --optimize-png LEVEL`).
#![allow(clippy::unwrap_used)]

use std::io::{Read as _, Write as _};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use firecraft_doc::{Document, ExportFormat};
use firecraft_io::export::{PNG_OPTIMIZER_ARGUMENT, export_file, optimize_png, optimize_png_in_process};
use firecraft_raster::Rgba;

fn firecraft() -> Command {
    Command::new(env!("CARGO_BIN_EXE_firecraft"))
}

/// A PNG file that isn't optimized, with busy pixels.
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut picture = firecraft_raster::RgbaImage::new(width, height, Rgba::new(0, 0, 0, 255));
    for (i, p) in picture.pixels_mut().iter_mut().enumerate() {
        let (x, y) = (i % width as usize, i / width as usize);
        *p = Rgba::new((x * 7 + y * y / 9) as u8, (y * 5 ^ x) as u8, (x * y / 20) as u8, 255);
    }
    let mut doc = Document::from_image(picture, None);
    (doc.export.format, doc.export.png_optimize) = (ExportFormat::Png32, 0);
    export_file(&doc, &doc.export).unwrap()
}

#[test]
fn it_makes_the_same_file_and_says_how_far_it_is() {
    let png = png(200, 150);
    for level in [1, 2, 5, 6, 7] {
        let steps = Mutex::new(Vec::new());
        let tell = |step| steps.lock().unwrap().push(step);
        let made = optimize_png_in_process(firecraft(), &png, level, &AtomicBool::new(false), &tell).unwrap();
        assert!(made.unwrap() == optimize_png(png.clone(), level), "level {level}");
        let steps = steps.into_inner().unwrap();
        assert!(steps.len() >= 3 && steps.is_sorted_by(|a, b| a.from <= b.from), "level {level}: {steps:?}");
        assert!(steps.last().unwrap().to > 0.99, "level {level}: {steps:?}");
    }
}

/// Level 7 takes many minutes for this one.
#[test]
fn it_ends_at_once_when_stopped_or_when_firecraft_ends() {
    let png = png(4000, 3000);
    let stop = AtomicBool::new(false);
    std::thread::scope(|s| {
        let optimizer = s.spawn(|| optimize_png_in_process(firecraft(), &png, 7, &stop, &|_| {}));
        std::thread::sleep(Duration::from_secs(1));
        assert!(!optimizer.is_finished());
        let start = Instant::now();
        stop.store(true, Ordering::Relaxed);
        assert!(optimizer.join().unwrap().unwrap().is_none());
        assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
    });

    let mut program = firecraft();
    program.args([PNG_OPTIMIZER_ARGUMENT, "7"]).stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut process = program.spawn().unwrap();
    let mut input = process.stdin.take().unwrap();
    input.write_all(&(png.len() as u64).to_le_bytes()).unwrap();
    input.write_all(&png).unwrap();
    process.stdout.as_mut().unwrap().read_exact(&mut [0; 9]).unwrap();
    let start = Instant::now();
    drop(input);
    process.wait().unwrap();
    assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
}

#[test]
fn a_program_that_isnt_there_or_ends_early_is_an_error() {
    let run = |program: &str| optimize_png_in_process(Command::new(program), &png(20, 20), 2, &AtomicBool::new(false), &|_| {});
    assert!(run("/nowhere/firecraft").is_err());
    let damaged = optimize_png_in_process(firecraft(), b"not a PNG", 2, &AtomicBool::new(false), &|_| {});
    assert_eq!(damaged.unwrap().unwrap(), b"not a PNG");
    #[cfg(unix)]
    assert!(run("false").is_err());
}
