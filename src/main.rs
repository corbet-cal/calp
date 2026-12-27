// SPDX-License-Identifier: LGPL-3.0-only WITH LGPL-3.0-linking-exception
// Copyright (C) 2026 Julian Corbet

//! `calp drift <calendar.json> <snapshot|->`: exit 0 no drift, 1 drift, 2 error.
//! `calp show <snapshot|->` prints the calendar-owned objects of a snapshot as a declaration plan.
//! `calp export <snapshot|->` prints them as a `calendar.json` declaration (the way a declaration is first written from a live server).
//! `calp apply [--dry-run] <calendar.json> <snapshot|->` prints the NDJSON that `stalwart-cli apply --stdin` reads (nothing with
//! `--dry-run`); what changes and what is left alone goes to standard error. Exit 0 done or nothing to do, 2 error.

use std::io::Read;
use std::process::ExitCode;

const USAGE: &str = "usage: calp drift <calendar.json> <snapshot|-> | calp apply [--dry-run] <calendar.json> <snapshot|-> | calp show <snapshot|-> | calp export <snapshot|-> | calp --version";

fn read(path: &str) -> Result<String, String> {
    if path == "-" {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).map_err(|e| e.to_string())?;
        Ok(s)
    } else {
        std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))
    }
}

fn run() -> Result<u8, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["--version"] => {
            println!("calp {}", env!("CARGO_PKG_VERSION"));
            Ok(0)
        }
        ["drift", decl, snap] => {
            let (report, code) = calp::drift(&read(decl)?, &read(snap)?)?;
            print!("{report}");
            Ok(code)
        }
        ["show", snap] => {
            let plan = calp::from_snapshot(&read(snap)?)?;
            for (ty, e) in &plan {
                print!("{}", cmlp::plan::file_text(ty, e));
            }
            Ok(0)
        }
        ["export", snap] => {
            print!("{}", calp::export(&read(snap)?)?);
            Ok(0)
        }
        ["apply", rest @ ..] => {
            let (dry, files) = match rest {
                ["--dry-run", files @ ..] => (true, files),
                files => (false, files),
            };
            let [decl, snap] = files else { return Err(USAGE.into()) };
            let applied = calp::apply(&read(decl)?, &read(snap)?)?;
            eprint!("{}", applied.report);
            for l in &applied.left {
                eprintln!("left alone (on the server, not declared): {l}");
            }
            eprintln!(
                "calp apply: {} line(s){}",
                applied.lines.len(),
                if dry { " (dry run: nothing printed)" } else { "" }
            );
            if !dry {
                for l in &applied.lines {
                    println!("{l}");
                }
            }
            Ok(0)
        }
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(c) => ExitCode::from(c),
        Err(e) => {
            eprintln!("calp: {e}");
            ExitCode::from(2)
        }
    }
}
