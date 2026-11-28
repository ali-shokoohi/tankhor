//! Tankhor CLI composition entry point (`openapi` offline export and `serve` HTTP runtime).

use std::io;
use std::process::ExitCode;

use app::config::AppConfig;
use app::migrate::migrate_from_env;
use app::openapi::write_openapi_json;
use app::provision_admin::provision_from_env;
use app::seed_foundation::seed_foundation_from_env;
use app::serve::run_from_env;

mod operator_approval;

#[cfg(all(unix, feature = "dev-fakes"))]
mod restore_receiver;

#[allow(clippy::too_many_lines)]
fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(command) = args.next() else {
        eprintln!("usage: app <openapi|serve|worker|provision-admin|migrate|seed-foundation>");
        return ExitCode::from(2);
    };

    if command == "restore-authorize-enrollment" {
        return operator_approval::run(args);
    }
    #[cfg(all(unix, feature = "dev-fakes"))]
    if command == "restore-apply-stdio" && args.next().is_none() {
        return restore_receiver::run();
    }
    if !AppConfig::command_requires_runtime_config(&command) {
        if args.next().is_some() {
            eprintln!("unexpected arguments after `openapi`");
            return ExitCode::from(2);
        }
        return match write_openapi_json(io::stdout().lock()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("{err}");
                ExitCode::FAILURE
            }
        };
    }

    app::telemetry::init();

    if command == "migrate" {
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(err) => {
                eprintln!("failed to initialize async runtime: {err}");
                return ExitCode::FAILURE;
            }
        };
        return match runtime.block_on(migrate_from_env(args.collect::<Vec<_>>())) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("{err}");
                ExitCode::FAILURE
            }
        };
    }

    if command == "seed-foundation" {
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(err) => {
                eprintln!("failed to initialize async runtime: {err}");
                return ExitCode::FAILURE;
            }
        };
        return match runtime.block_on(seed_foundation_from_env(args.collect::<Vec<_>>())) {
            Ok(_) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("{err}");
                ExitCode::FAILURE
            }
        };
    }

    if command == "provision-admin" {
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(err) => {
                eprintln!("failed to initialize async runtime: {err}");
                return ExitCode::FAILURE;
            }
        };
        return match runtime.block_on(provision_from_env(args.collect::<Vec<_>>())) {
            Ok(_) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("{err}");
                ExitCode::FAILURE
            }
        };
    }

    if command == "worker" {
        if args.next().is_some() {
            eprintln!("unexpected arguments after `worker`");
            return ExitCode::from(2);
        }
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(err) => {
                eprintln!("failed to initialize async runtime: {err}");
                return ExitCode::FAILURE;
            }
        };
        return match runtime.block_on(app::worker::run_from_env()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("{err}");
                ExitCode::FAILURE
            }
        };
    }

    if command == "serve" {
        if args.next().is_some() {
            eprintln!("unexpected arguments after `serve`");
            return ExitCode::from(2);
        }
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(err) => {
                eprintln!("failed to initialize async runtime: {err}");
                return ExitCode::FAILURE;
            }
        };
        return match runtime.block_on(run_from_env()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("{err}");
                ExitCode::FAILURE
            }
        };
    }

    eprintln!("unsupported command `{command}`");
    ExitCode::from(2)
}
