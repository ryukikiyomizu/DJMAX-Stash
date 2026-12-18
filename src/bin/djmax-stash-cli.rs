use clap::Parser;
use djmax_stash::cli::{
    build_config_from_cli, run_cli_command, run_selftest, setup_help_text, AppCli,
};
use djmax_stash::core::demo::{default_demo_objects, spawn_mock_server};

fn main() {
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

    // No subcommand given to CLI binary: print help
    let _ = AppCli::parse_from(["djmax-stash-cli", "--help"]);
}
