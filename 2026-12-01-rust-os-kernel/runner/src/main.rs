//! `runner <kernel.elf> <command>`
//!
//! Commands:
//!   image <out>        write the Multiboot (ELF32) image to <out>
//!   run [display]      boot interactively (display: gtk, sdl, curses; default: QEMU's choice)
//!   test <mode>        boot with `test=<mode>`, print the serial output, exit 0 on success

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use runner::elf::{find_multiboot_header, to_elf32};
use runner::qemu::{self, EXIT_SUCCESS, Options, Qemu};

fn usage() -> ExitCode {
    eprintln!("usage: runner <kernel.elf> image <out> | run [display] | test <mode>");
    ExitCode::from(2)
}

fn make_image(kernel: &Path) -> Result<PathBuf, String> {
    let elf = std::fs::read(kernel).map_err(|e| format!("{}: {e}", kernel.display()))?;
    let image = to_elf32(&elf).map_err(|e| e.to_string())?;
    find_multiboot_header(&image).ok_or("no Multiboot header in the first 8 KiB")?;
    let out = kernel.with_extension("multiboot.elf");
    std::fs::write(&out, image).map_err(|e| e.to_string())?;
    Ok(out)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [kernel, command, rest @ ..] = args.as_slice() else { return usage() };
    let image = match make_image(Path::new(kernel)) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("runner: {e}");
            return ExitCode::FAILURE;
        }
    };
    match (command.as_str(), rest) {
        ("image", [out]) => match std::fs::copy(&image, out) {
            Ok(_) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("runner: {e}");
                ExitCode::FAILURE
            }
        },
        ("run", display) => {
            let opts = Options {
                display: display.first().cloned(),
                ..Default::default()
            };
            let mut cmd = qemu::command(&image, &opts);
            cmd.args(["-serial", "stdio"]);
            match cmd.status() {
                // 33: the `exit` command; 0: the window was closed.
                Ok(s) if matches!(s.code(), Some(EXIT_SUCCESS) | Some(0)) => ExitCode::SUCCESS,
                Ok(s) => {
                    eprintln!("runner: QEMU exited with {s}");
                    ExitCode::FAILURE
                }
                Err(e) => {
                    eprintln!("runner: could not start QEMU: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        ("test", [mode]) => {
            let opts = Options {
                append: Some(format!("test={mode}")),
                ..Default::default()
            };
            let result = Qemu::spawn(&image, &opts)
                .map_err(|e| e.to_string())
                .and_then(|q| q.wait_exit(Duration::from_secs(120)));
            match result {
                Ok((code, out)) => {
                    print!("{out}");
                    if code == EXIT_SUCCESS {
                        ExitCode::SUCCESS
                    } else {
                        eprintln!("runner: test={mode} failed (QEMU exit status {code})");
                        ExitCode::FAILURE
                    }
                }
                Err(e) => {
                    eprintln!("runner: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        _ => usage(),
    }
}
