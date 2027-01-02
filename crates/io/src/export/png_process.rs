//! The PNG optimizer in a process of its own, for the desktop: its compressors can't be interrupted, and a
//! large picture may keep one busy for minutes (level 7), but a process can be ended at any moment, which
//! frees its memory as well. It is the program itself, started with [`PNG_OPTIMIZER_ARGUMENT`].
//!
//! It gets the file through its standard input (the length, then the bytes), and answers through its
//! standard output: [`STEP`] with each stretch of the work, and at the end [`FILE`] with the file. Its input stays open
//! meanwhile: when it closes, FireCraft has ended, and the optimizer does too.

use std::io::{self, Read, Write};
use std::process::{ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use super::{ExportStep, PngProgress, png_log_target};

/// Followed by the level: the program is to be the optimizer, and call [`png_optimizer_main`].
pub const PNG_OPTIMIZER_ARGUMENT: &str = "--optimize-png";

const STEP: u8 = 1;
const FILE: u8 = 2;

fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get)
}

/// Follows the optimizer by its log messages, and passes on how far it is.
struct Messages(Mutex<PngProgress>);

impl log::Log for Messages {
    fn enabled(&self, m: &log::Metadata<'_>) -> bool {
        png_log_target(m.target())
    }

    fn log(&self, r: &log::Record<'_>) {
        if self.enabled(r.metadata()) {
            let mut progress = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(step) = progress.heard(&r.args().to_string()) {
                // (If nobody listens any more, the input is closed too.)
                let _ = tell(step);
            }
        }
    }

    fn flush(&self) {}
}

fn tell(step: ExportStep) -> io::Result<()> {
    let mut message = vec![STEP];
    message.extend(step.from.to_le_bytes());
    message.extend(step.to.to_le_bytes());
    let mut out = io::stdout().lock();
    out.write_all(&message)?;
    out.flush()
}

fn read_bytes(from: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut length = [0; 8];
    from.read_exact(&mut length)?;
    let length = u64::from_le_bytes(length);
    let mut bytes = Vec::new();
    from.take(length).read_to_end(&mut bytes)?;
    if bytes.len() as u64 == length { Ok(bytes) } else { Err(io::ErrorKind::UnexpectedEof.into()) }
}

/// What the program does when started as the optimizer, at this level.
pub fn png_optimizer_main(level: u8) -> io::Result<()> {
    static LOGGER: OnceLock<Messages> = OnceLock::new();
    let png = read_bytes(&mut io::stdin().lock())?;
    std::thread::spawn(|| {
        // Nothing more comes: this waits for FireCraft to end, or crash.
        let _ = io::stdin().lock().read(&mut [0]);
        std::process::exit(1);
    });
    let progress = PngProgress::new(level, threads(), &png);
    tell(progress.step())?;
    if log::set_logger(LOGGER.get_or_init(|| Messages(Mutex::new(progress)))).is_ok() {
        log::set_max_level(log::LevelFilter::Trace);
    }
    let made = super::optimize_png(png, level);
    let mut out = io::stdout().lock();
    out.write_all(&[FILE])?;
    out.write_all(&(made.len() as u64).to_le_bytes())?;
    out.write_all(&made)?;
    out.flush()
}

enum Heard {
    Step(ExportStep),
    End(io::Result<Vec<u8>>),
}

/// Have a process optimize `png`. `program` starts this program. `tell` hears how far it is. `Ok(None)`: `stop` was set
/// meanwhile, which ends it at once.
pub fn optimize_png_in_process(
    mut program: Command,
    png: &[u8],
    level: u8,
    stop: &AtomicBool,
    tell: &dyn Fn(ExportStep),
) -> io::Result<Option<Vec<u8>>> {
    program.arg(PNG_OPTIMIZER_ARGUMENT).arg(level.to_string());
    let mut process = program.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let (Some(input), Some(output)) = (process.stdin.take(), process.stdout.take()) else {
        return Err(io::ErrorKind::BrokenPipe.into());
    };
    std::thread::scope(|scope| {
        let (send, heard) = channel();
        scope.spawn(move || {
            let end = converse(input, output, png, &send);
            let _ = send.send(Heard::End(end));
        });
        let end = loop {
            if stop.load(Ordering::Relaxed) {
                break Ok(None);
            }
            match heard.recv_timeout(Duration::from_millis(20)) {
                Ok(Heard::Step(step)) => tell(step),
                Ok(Heard::End(end)) => break end.map(Some),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break Err(io::ErrorKind::BrokenPipe.into()),
            }
        };
        // (Ended already, unless it was stopped or went wrong. The thread's pipes close with it.)
        let _ = process.kill();
        let _ = process.wait();
        end
    })
}

fn converse(mut input: ChildStdin, mut output: ChildStdout, png: &[u8], send: &Sender<Heard>) -> io::Result<Vec<u8>> {
    input.write_all(&(png.len() as u64).to_le_bytes())?;
    input.write_all(png)?;
    input.flush()?;
    loop {
        let mut kind = [0];
        output.read_exact(&mut kind)?;
        match kind {
            [STEP] => {
                let (mut from, mut to) = ([0; 4], [0; 4]);
                output.read_exact(&mut from)?;
                output.read_exact(&mut to)?;
                let step = ExportStep { from: f32::from_le_bytes(from), to: f32::from_le_bytes(to) };
                let _ = send.send(Heard::Step(step));
            }
            [FILE] => return read_bytes(&mut output),
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
    }
}
