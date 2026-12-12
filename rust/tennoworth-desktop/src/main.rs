#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// The harness answers anyone holding its token on this machine; it must never
// reach a build that ships.
#[cfg(all(feature = "dev-harness", not(debug_assertions)))]
compile_error!("the dev-harness feature is for dev builds only");

mod commands;
mod contracts;
mod game_events;
mod gamescope;
mod overlay;
mod persistence;
mod poison;
mod services;
mod shell;
mod vision;

fn main() {
    // Before anything can spawn a thread: capability sets are per thread and
    // new threads inherit them, so this is the only point that covers all.
    game_acquisition::capability::restrict_ptrace_at_startup();
    shell::logging::init();
    shell::run(commands::auth::publish_access_changes);
}
