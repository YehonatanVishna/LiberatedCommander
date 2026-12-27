// SPDX-License-Identifier: GPL-3.0-or-later
//! Headless CLI for determinism hash traces, golden oracles, and AI-vs-AI soaks.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

use std::process::ExitCode;

use lc_math::xxhash64;
use lc_sim::{SimCommand, World};

fn scripted_commands_for_tick(tick: u64) -> Vec<SimCommand> {
    let mut out = Vec::new();
    if tick % 7 == 0 {
        out.push(SimCommand::GrantCredits {
            player: (tick % 3) as u32,
            amount: 50,
        });
    }
    if tick % 13 == 0 {
        out.push(SimCommand::SpendCredits {
            player: (tick % 4) as u32,
            cost: 80,
        });
    }
    if tick % 97 == 0 {
        out.push(SimCommand::SpendCredits {
            player: 99,
            cost: 1,
        });
    }
    out
}

/// Produces canonical hash trace lines every 100 ticks plus a FINAL line.
pub fn hash_trace(ticks: u64, seed: u64) -> String {
    let mut world = World::new(seed, 4, 1_000);
    let mut out = String::new();
    for t in 0..ticks {
        for cmd in scripted_commands_for_tick(t) {
            let _ = world.enqueue_command(cmd);
        }
        world.step_tick();
        if world.tick() % 100 == 0 {
            out.push_str(&format!("{}\t{:016X}\n", world.tick(), world.hash_state()));
        }
    }
    out.push_str(&format!("FINAL\t{:016X}\n", world.hash_state()));
    out
}

fn parse_u64(s: Option<&String>, name: &str) -> Result<u64, String> {
    match s {
        Some(v) => v.parse::<u64>().map_err(|_| format!("invalid {name}: {v}")),
        None => Err(format!("missing argument {name}")),
    }
}

fn run_cli(args: &[String]) -> Result<String, String> {
    let sub = args.first().map(String::as_str).unwrap_or("help");
    match sub {
        "hash-trace" => {
            let ticks = if args.len() >= 2 {
                parse_u64(args.get(1), "ticks")?
            } else {
                20_000
            };
            let seed = if args.len() >= 3 {
                parse_u64(args.get(2), "seed")?
            } else {
                42
            };
            Ok(hash_trace(ticks, seed))
        }
        "self-check" => {
            let h = xxhash64(0, b"");
            if h != 0xEF46_DB37_51D8_E999 {
                return Err(format!("xxhash64 self-check failed: {h:016X}"));
            }
            Ok(format!(
                "lc-soak self-check OK (xxhash64 empty = {h:016X})\n"
            ))
        }
        _ => Ok("usage: lc-soak hash-trace [ticks] [seed] | self-check\n".to_string()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run_cli(&args) {
        Ok(out) => {
            print!("{out}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("lc-soak error: {err}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_trace_is_deterministic_and_tick_dependent() {
        let a = hash_trace(5_000, 42);
        let b = hash_trace(5_000, 42);
        assert_eq!(a, b);
        let c = hash_trace(5_000, 43);
        assert_ne!(a, c);
        let lines = a.lines().count();
        assert_eq!(lines, 50 + 1); // 50 checkpoints + FINAL line
        assert!(run_cli(&["self-check".to_string()]).is_ok());
        assert!(run_cli(&["hash-trace".to_string(), "notanumber".to_string()]).is_err());
    }
}
