// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![no_main]

//! The shell of docs/kernel/userland.md §6: redirection, pipes, `;`, the `cd`
//! and `exit` builtins, and script mode.

extern crate alloc;

#[macro_use]
extern crate user_lib;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use user_lib::console::{fprintf, getchar};
use user_lib::parse::atoi;
use user_lib::signal::{SIGINT, signal};
use user_lib::{OpenFlags, close, dup, errno, exec, fork, getcwd, open, pipe, read, waitpid};

const ENOENT: i32 = 2;
const PROMPT: &str = "$ ";

/// One stage of a pipeline: the command, its arguments and its redirections.
struct Stage {
    argv: Vec<String>,
    input: Option<String>,
    output: Option<String>,
}

impl Stage {
    /// Split one pipeline segment into a command, its arguments and its
    /// redirections; `<` and `>` each consume the following token.
    fn parse(segment: &str) -> Self {
        let mut argv = Vec::new();
        let mut input = None;
        let mut output = None;
        let mut tokens = segment.split_whitespace();
        while let Some(token) = tokens.next() {
            match token {
                "<" => input = tokens.next().map(|path| format!("{}\0", path)),
                ">" => output = tokens.next().map(|path| format!("{}\0", path)),
                // exec copies these as C strings, so each carries its NUL.
                _ => argv.push(format!("{}\0", token)),
            }
        }
        Self {
            argv,
            input,
            output,
        }
    }

    /// The NUL-terminated pointer array `exec` takes.
    fn argv_ptr(&self) -> Vec<*const u8> {
        let mut pointers: Vec<*const u8> = self.argv.iter().map(|arg| arg.as_ptr()).collect();
        pointers.push(core::ptr::null());
        pointers
    }
}

/// Replace descriptor `target` with `fd`, then close the original.
fn redirect(fd: usize, target: usize) {
    close(target);
    dup(fd);
    close(fd);
}

/// Run one stage in a forked child; returns the child's pid, or `-1` when the
/// redirection or the program could not be set up (the message is printed here).
fn spawn_stage(stage: &Stage, stdin_fd: Option<usize>, stdout_fd: Option<usize>) -> isize {
    let pid = fork();
    if pid != 0 {
        return pid;
    }
    if let Some(path) = stage.input.as_ref() {
        let fd = open(path, OpenFlags::RDONLY, 0);
        if fd < 0 {
            fprintf(
                2,
                format_args!("sh: redirect: {}\n", path.trim_end_matches('\0')),
            );
            return -1;
        }
        redirect(fd as usize, 0);
    } else if let Some(fd) = stdin_fd {
        redirect(fd, 0);
    }
    if let Some(path) = stage.output.as_ref() {
        let fd = open(
            path,
            OpenFlags::CREATE | OpenFlags::WRONLY | OpenFlags::TRUNC,
            0o666,
        );
        if fd < 0 {
            fprintf(
                2,
                format_args!("sh: redirect: {}\n", path.trim_end_matches('\0')),
            );
            return -1;
        }
        redirect(fd as usize, 1);
    } else if let Some(fd) = stdout_fd {
        redirect(fd, 1);
    }
    // The name to run: `/bin/<name>` first, then the token as it stands.
    let name = stage.argv[0].as_str();
    let display = name.trim_end_matches('\0');
    let mut bin = String::from("/bin/");
    bin.push_str(name);
    let pointers = stage.argv_ptr();
    exec(&bin, pointers.as_slice());
    if errno() == ENOENT {
        exec(name, pointers.as_slice());
    }
    if errno() == ENOENT {
        fprintf(2, format_args!("sh: {}: no such file\n", display));
    } else {
        fprintf(2, format_args!("sh: {}: cannot execute\n", display));
    }
    -1
}

/// Run one command: a builtin, or a pipeline of forked stages.
fn run(command: &str) {
    let segments: Vec<&str> = command.split('|').map(|part| part.trim()).collect();
    let stages: Vec<Stage> = segments.iter().map(|part| Stage::parse(part)).collect();
    if stages.iter().any(|stage| stage.argv.is_empty()) {
        return;
    }
    if stages.len() == 1 && builtin(&stages[0]) {
        return;
    }
    let mut pipes: Vec<[usize; 2]> = Vec::new();
    for _ in 0..stages.len() - 1 {
        let mut fds = [0usize; 2];
        if pipe(&mut fds) < 0 {
            fprintf(2, format_args!("sh: pipe failed\n"));
            return;
        }
        pipes.push(fds);
    }
    let mut children: Vec<isize> = Vec::new();
    for (index, stage) in stages.iter().enumerate() {
        let stdin_fd = if index == 0 {
            None
        } else {
            Some(pipes[index - 1][0])
        };
        let stdout_fd = pipes.get(index).map(|fds| fds[1]);
        let pid = spawn_stage(stage, stdin_fd, stdout_fd);
        if pid != 0 {
            children.push(pid);
        }
    }
    for fds in pipes.iter() {
        close(fds[0]);
        close(fds[1]);
    }
    let mut status = 0;
    for pid in children.iter() {
        waitpid(*pid as usize, &mut status);
    }
}

/// `cd` and `exit`; returns true when the command was one of them.
fn builtin(stage: &Stage) -> bool {
    match stage.argv[0].as_str() {
        "cd\0" => {
            let target = stage.argv.get(1).map_or("/\0", |path| path.as_str());
            if user_lib::chdir(target) < 0 {
                fprintf(
                    2,
                    format_args!("sh: cd: {}\n", target.trim_end_matches('\0')),
                );
            }
            true
        }
        "exit\0" => {
            let status = stage.argv.get(1).map_or(0, |code| atoi(code));
            user_lib::exit(status);
        }
        _ => false,
    }
}

/// Run every command of a script held in memory.
fn run_script(text: &str) -> i32 {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        for command in line.split(';') {
            let command = command.trim();
            if !command.is_empty() {
                run(command);
            }
        }
    }
    0
}

/// Read the whole file at `path`, or `None` when it does not open.
fn read_file(path: &str) -> Option<String> {
    let fd = open(path, OpenFlags::RDONLY, 0);
    if fd < 0 {
        return None;
    }
    let fd = fd as usize;
    let mut text = String::new();
    let mut buffer = [0u8; 512];
    loop {
        let len = read(fd, &mut buffer);
        if len <= 0 {
            break;
        }
        text.push_str(core::str::from_utf8(&buffer[..len as usize]).unwrap_or(""));
    }
    close(fd);
    Some(text)
}

/// Read one line from the console; `None` at end of file.
fn read_line(line: &mut String) -> Option<()> {
    loop {
        match getchar() {
            None => return None,
            Some(b'\n') | Some(b'\r') => {
                println!("");
                return Some(());
            }
            Some(0x7f) | Some(0x08) => {
                if line.pop().is_some() {
                    print!("\u{8} \u{8}");
                }
            }
            Some(byte) => {
                print!("{}", byte as char);
                line.push(byte as char);
            }
        }
    }
}

/// `^C` at the prompt: drop the line, do not die (docs/kernel/userland.md §6).
extern "C" fn ignore_interrupt(_signum: usize) {}

#[unsafe(no_mangle)]
pub fn main(_argc: usize, argv: &[&str]) -> i32 {
    if let Some(path) = argv.get(1) {
        return match read_file(path) {
            Some(text) => run_script(&text),
            None => {
                fprintf(
                    2,
                    format_args!("sh: {}: no such file\n", path.trim_end_matches('\0')),
                );
                1
            }
        };
    }
    signal(SIGINT, ignore_interrupt as *const () as usize);
    let mut cwd = [0u8; 256];
    getcwd(&mut cwd);
    loop {
        print!("{}", PROMPT);
        let mut line = String::new();
        if read_line(&mut line).is_none() {
            println!("");
            return 0;
        }
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        for command in line.split(';') {
            let command = command.trim();
            if !command.is_empty() {
                run(command);
            }
        }
    }
}
