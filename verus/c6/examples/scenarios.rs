//! Runs the verified scenario proofs as plain Rust. The scenarios assert
//! internally, so this binary panics if the model ever violates C6.

use spider_task_fsm_c6::run_all_scenarios;

fn main() {
    let all_passed = run_all_scenarios();
    println!("C6 scenarios: {}", if all_passed { "all passed" } else { "FAILED" });
    assert!(all_passed);
}
