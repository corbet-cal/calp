// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 Julian Corbet

//! `calp drift <calendar.json> <snapshot|->`: exit 0 no drift, 1 drift, 2 error.
//! `calp show <snapshot|->` prints the calendar-owned objects of a snapshot as a declaration plan.

use std::io::Read;
use std::process::ExitCode;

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
        _ => Err("usage: calp drift <calendar.json> <snapshot|-> | calp show <snapshot|-> | calp --version".into()),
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
