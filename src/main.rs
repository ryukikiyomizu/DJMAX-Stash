#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use clap::Parser;
use djmax_stash::cli::{
    build_config_from_cli, run_cli_command, run_selftest, setup_help_text, AppCli,
};
use djmax_stash::core::demo::{default_demo_objects, spawn_mock_server};
use djmax_stash::gui::run_gui;

/// When built with `windows_subsystem = "windows"` so double-clicking `DJMAX-Stash.exe` never
/// flashes a console window, re-attach to the parent terminal if invoked with CLI arguments!
#[cfg(windows)]
fn attach_parent_console_if_cli() {
    if std::env::args_os().len() > 1 {
        unsafe {
            use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
            use windows_sys::Win32::System::Console::{
                AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_OUTPUT_HANDLE,
            };
            let h = GetStdHandle(STD_OUTPUT_HANDLE);
            if h.is_null() || h == INVALID_HANDLE_VALUE {
                let _ = AttachConsole(ATTACH_PARENT_PROCESS);
            }
        }
    }
}

fn main() {
    #[cfg(windows)]
    attach_parent_console_if_cli();

    let cli = AppCli::parse();

    if cli.setup_help {
        println!("{}", setup_help_text());
        std::process::exit(0);
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .worker_threads(4)
        .build()
        .expect("Failed to initialize Tokio runtime");

    let mut cfg = build_config_from_cli(&cli);

    // If `--demo` was requested and nothing is listening on 127.0.0.1:8787 yet, spin up our built-in mock Worker!
    if cli.demo {
        rt.block_on(async {
            if tokio::net::TcpStream::connect("127.0.0.1:8787")
                .await
                .is_err()
            {
                if let Ok(srv) =
                    spawn_mock_server("127.0.0.1:8787", "dev-token", "djmax/", default_demo_objects())
                        .await
                {
                    cfg.api_url = srv.url;
                    cfg.token = srv.token;
                } else if let Ok(srv) =
                    spawn_mock_server("127.0.0.1:0", "dev-token", "djmax/", default_demo_objects())
                        .await
                {
                    cfg.api_url = srv.url;
                    cfg.token = srv.token;
                }
            }
        });
    }

    if cli.selftest {
        let code = rt.block_on(run_selftest(&cfg));
        std::process::exit(code);
    }

    if let Some(ref cmd) = cli.command {
        let code = rt.block_on(run_cli_command(&cli, cmd));
        std::process::exit(code);
    }

    let code = run_gui(rt.handle().clone(), cfg, !cli.no_autoconnect);
    std::process::exit(code);
}
