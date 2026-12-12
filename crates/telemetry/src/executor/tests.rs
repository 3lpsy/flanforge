use std::{sync::mpsc, time::Duration};

use super::*;

#[test]
fn runtime_cleanup_does_not_wait_for_a_stalled_blocking_task() {
    let executor = Executor::new().unwrap_or_else(|error| unreachable!("fixture: {error:?}"));
    let (entered, running) = mpsc::sync_channel(1);
    let (release, released) = mpsc::channel();
    let (finished, completion) = mpsc::sync_channel(1);
    executor.block_on(async {
        let _task = tokio::task::spawn_blocking(move || {
            let _ = entered.send(());
            let _ = released.recv();
            let _ = finished.send(());
        });
    });
    running
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or_else(|error| unreachable!("fixture: {error:?}"));
    let (disposed, disposal) = mpsc::sync_channel(1);
    let cleanup = std::thread::spawn(move || {
        drop(executor);
        let _ = disposed.send(());
    });
    let bounded = disposal.recv_timeout(Duration::from_millis(250));
    let _ = release.send(());
    completion
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or_else(|error| unreachable!("fixture: {error:?}"));
    cleanup
        .join()
        .unwrap_or_else(|_| unreachable!("fixture: the thread panicked"));
    bounded.unwrap_or_else(|error| {
        unreachable!("runtime cleanup joined a still-running blocking task: {error:?}")
    });
}

fn fixture<T, E: std::fmt::Debug>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|error| unreachable!("fixture: {error:?}"))
}

#[test]
fn pooled_http_connection_closed_between_exports_is_replaced() {
    use std::io::{Read, Write};
    use std::net::{Shutdown, TcpListener};

    let listener = fixture(TcpListener::bind("127.0.0.1:0"));
    fixture(listener.set_nonblocking(true));
    let endpoint = format!("http://{}/", fixture(listener.local_addr()));
    let (close, closing) = mpsc::channel();
    let (closed, closure) = mpsc::channel();
    let server = std::thread::spawn(move || {
        for index in 0..2 {
            let deadline = std::time::Instant::now() + Duration::from_secs(3);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        if std::time::Instant::now() >= deadline {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    Err(error) => unreachable!("{error}"),
                }
            };
            fixture(stream.set_read_timeout(Some(Duration::from_secs(2))));
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                fixture(stream.read_exact(&mut byte));
                request.push(byte[0]);
            }
            fixture(stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n"));
            if index == 0 {
                fixture(closing.recv_timeout(Duration::from_secs(2)));
                fixture(stream.shutdown(Shutdown::Both));
                fixture(closed.send(()));
            }
        }
    });
    let executor = fixture(Executor::new());
    let client = fixture(
        reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build(),
    );
    let send = || async {
        client
            .post(&endpoint)
            .body(Vec::new())
            .send()
            .await?
            .bytes()
            .await
    };
    let first = executor
        .block_on(send())
        .unwrap_or_else(|| unreachable!("fixture: no runtime"));
    fixture(first);
    fixture(close.send(()));
    fixture(closure.recv_timeout(Duration::from_secs(2)));
    std::thread::sleep(Duration::from_millis(100));
    let second = executor
        .block_on(send())
        .unwrap_or_else(|| unreachable!("fixture: no runtime"));
    fixture(server.join().map_err(|_| "the server thread panicked"));
    second.unwrap_or_else(|error| {
        unreachable!("an idle connection closed by the collector must be replaced: {error:?}")
    });
}
