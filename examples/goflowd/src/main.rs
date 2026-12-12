// SPDX-License-Identifier: BSD-2-Clause
use std::process::ExitCode;

use goflowd_config_example::{load, resolve};

fn run(path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let text = std::fs::read_to_string(path)?;
    let config = load(&text)?;
    for pipeline in resolve::pipelines(&config)? {
        let op = pipeline.observation_point;
        println!(
            "observation point {:?}: interfaces {:?}, file {:?}",
            op.name, op.if_name, op.offline_file
        );
        for sel in &pipeline.selections {
            let exporters: Vec<_> = sel
                .exporting_processes
                .iter()
                .map(|e| e.name.as_deref().unwrap_or("?"))
                .collect();
            println!(
                "  selection {:?} -> cache {:?} -> exporting {:?}",
                sel.selection_process.name, sel.cache.name, exporters
            );
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: goflowd-config-example <config.json>");
        return ExitCode::from(2);
    };
    match run(&path) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{path}: {e}");
            ExitCode::FAILURE
        }
    }
}
