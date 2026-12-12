#[must_use]
pub fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub(super) fn runner_script(
    runner_path: &str,
    server_url: &str,
    uuid: &str,
    label: &str,
    handle: &str,
    log_path: &str,
) -> String {
    runner_script_with_token_template(
        runner_path,
        server_url,
        uuid,
        label,
        handle,
        log_path,
        super::paths::TOKEN_TEMPLATE,
    )
}

/// The runner's own output goes to `log_path`, which outlives only a failed
/// runner: the daemon reads there why one exited before it took its job.
#[must_use]
pub fn runner_script_with_token_template(
    runner_path: &str,
    server_url: &str,
    uuid: &str,
    label: &str,
    handle: &str,
    log_path: &str,
    token_template: &str,
) -> String {
    let quoted_token_template = shell_quote(token_template);
    let log = shell_quote(log_path);
    let command = format!(
        "{} one-job --url {} --uuid {} --token-url \"file://$token_path\" --label {} --handle {} --wait > {log} 2>&1",
        shell_quote(runner_path),
        shell_quote(server_url),
        shell_quote(uuid),
        shell_quote(label),
        shell_quote(handle),
    );
    // The account's login shell runs this, zsh on Tart, which reserves `status`.
    format!(
        "umask 077; token_path=$(/usr/bin/mktemp {quoted_token_template}) || exit 1; /bin/chmod 0600 \"$token_path\" || {{ /bin/rm -f \"$token_path\"; exit 1; }}; cleanup() {{ /bin/rm -f \"$token_path\"; }}; IFS= read -r token || {{ cleanup; exit 1; }}; /usr/bin/printf %s \"$token\" > \"$token_path\" || {{ cleanup; exit 1; }}; unset token; {command} & runner_pid=$!; on_signal() {{ /bin/kill \"$runner_pid\" 2>/dev/null; wait \"$runner_pid\"; cleanup; /bin/rm -f {log}; exit 1; }}; trap on_signal HUP INT TERM; wait \"$runner_pid\"; runner_exit=$?; cleanup; [ \"$runner_exit\" -ne 0 ] || /bin/rm -f {log}; exit \"$runner_exit\""
    )
}
