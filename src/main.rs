#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! sigmaos-tests — test suite discovery CLI.
//!
//! Usage:
//!   sigmaos-tests scan [dir] [depth]   # discover test files
//!   sigmaos-tests summary [dir]        # per-runner totals
//!   sigmaos-tests ci [dir]             # CI config check

use distribution_testing_infrastructure as lib;
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(String::as_str).unwrap_or("scan");
    let root = args.get(2).map(Path::new).unwrap_or(Path::new("."));
    let depth = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(6);
    let files = lib::scan(root, depth);
    match cmd {
        "scan" => {
            for f in &files {
                println!(
                    "{:<12} {:<5} {}",
                    f.runner.label(),
                    f.test_count,
                    f.path.display()
                );
            }
            println!(
                "# {} test file(s), {} case(s)",
                files.len(),
                files.iter().map(|f| f.test_count).sum::<usize>()
            );
            ExitCode::SUCCESS
        }
        "summary" => {
            let s = lib::summary(&files);
            for (runner, (files_n, tests_n)) in s {
                println!("{runner:<14} {files_n:>3} file(s) {tests_n:>5} test(s)");
            }
            ExitCode::SUCCESS
        }
        "ci" => {
            let cis = lib::ci_configs(root);
            if cis.is_empty() {
                println!("no CI config found");
                ExitCode::FAILURE
            } else {
                for c in cis {
                    println!("{c}");
                }
                ExitCode::SUCCESS
            }
        }
        _ => {
            eprintln!("usage: sigmaos-tests <scan|summary|ci> [dir] [depth]");
            ExitCode::from(2)
        }
    }
}
