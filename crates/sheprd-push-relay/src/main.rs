//! `sheprd-push-relay`: see the library.

use sheprd_push_relay::{Options, Result, serve};
use std::process::ExitCode;

fn main() -> ExitCode {
    let options = match Options::parse(std::env::args_os().skip(1)) {
        Ok(Some(options)) => options,
        Ok(None) => {
            println!("{}", sheprd_push_relay::USAGE);
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("{error}\n\n{}", sheprd_push_relay::USAGE);
            return ExitCode::from(2);
        }
    };
    tracing_subscriber::fmt().with_target(false).init();
    let check = options.check;
    match run(options) {
        Ok(()) if check => {
            tracing::info!("the relay can start with these secrets");
            ExitCode::SUCCESS
        }
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if check => {
            let error = chain(&error);
            tracing::error!(%error, "the relay cannot start with these secrets");
            ExitCode::FAILURE
        }
        Err(error) => {
            let error = chain(&error);
            tracing::error!(%error, "the relay stopped");
            ExitCode::FAILURE
        }
    }
}

/// `error` and each of its causes, so the operator sees why: which app in a
/// list, then what is wrong with it.
fn chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

fn run(options: Options) -> Result<()> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(sheprd_push_relay::Error::Runtime)?
        .block_on(serve(options))
}
