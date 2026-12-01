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
use user_lib::console::{Input, fprintf, read_byte};
use user_lib::parse::atoi;
use user_lib::signal::{SIGINT, SigAction, sigaction};
use user_lib::{OpenFlags, close, dup2, errno, exec, fork, getcwd, open, pipe, read, waitpid};

const ENOENT: i32 = 2;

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
    dup2(fd, target);
    if fd != target {
        close(fd);
    }
}

/// Return the child's pid to the parent. In the child, exec the stage or exit.
fn spawn_stage(stage: &Stage, index: usize, pipes: &[[usize; 2]]) -> isize {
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
            user_lib::exit(1);
        }
        redirect(fd as usize, 0);
    } else if index > 0 {
        dup2(pipes[index - 1][0], 0);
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
            user_lib::exit(1);
        }
        redirect(fd as usize, 1);
    } else if let Some([_, fd]) = pipes.get(index) {
        dup2(*fd, 1);
    }
    for &[read_end, write_end] in pipes {
        close(read_end);
        close(write_end);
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
        user_lib::exit(127);
    }
    fprintf(2, format_args!("sh: {}: cannot execute\n", display));
    user_lib::exit(126);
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
        let pid = spawn_stage(stage, index, &pipes);
        if pid > 0 {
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
/// On `EINTR` (`^C`), discards the partial line, prints a newline and returns
/// an empty line so the caller re-prompts.
fn read_line(line: &mut String) -> Option<()> {
    loop {
        match read_byte() {
            Input::Eof => return None,
            Input::Interrupted => {
                line.clear();
                println!("");
                return Some(());
            }
            Input::Byte(b'\n') | Input::Byte(b'\r') => return Some(()),
            Input::Byte(0x7f) | Input::Byte(0x08) => {
                line.pop();
            }
            Input::Byte(byte) => line.push(byte as char),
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
    let action = SigAction::new(ignore_interrupt as *const () as usize);
    sigaction(SIGINT, Some(&action), None);
    let mut cwd = alloc::vec![0u8; 4096];
    loop {
        let len = getcwd(&mut cwd);
        let dir = if len > 0 {
            core::str::from_utf8(&cwd[..len as usize - 1]).unwrap_or("?")
        } else {
            "?"
        };
        print!("{} $ ", dir);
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
