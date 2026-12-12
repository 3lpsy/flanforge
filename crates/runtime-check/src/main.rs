//! A forge-ci bundle and image harness for the exact `flanforged` executable. It never builds the
//! daemon: it starts the candidate against libvirt's in-process mock and reports each case.

mod cases;
mod daemon;
mod request;
mod run;

#[cfg(test)]
mod tests;

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> std::process::ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let outcome = match arguments.as_slice() {
        [option, path] if option == "--request" => match request::Request::read(path.as_ref()) {
            Ok(request) => run::check(&request).await,
            Err(error) => Err(error),
        },
        _ => Err("usage: flanforge-runtime-check --request PATH".into()),
    };
    match outcome {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("runtime check failed: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
