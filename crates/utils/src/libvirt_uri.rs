/// Returns whether a libvirt connection URI is one flanforge will drive.
///
/// Accepts the local socket and the authenticated remote transports. `tcp`
/// carries libvirt's root-equivalent API in clear text, so it is admitted only
/// when the operator opts in. A query string is always refused: it is where
/// `no_verify` disables TLS peer checking. `test:///default` is libvirt's
/// in-process mock: it reaches no hypervisor, so a check can start the daemon
/// anywhere.
#[must_use]
pub fn is_supported_libvirt_uri(uri: &str, is_insecure_allowed: bool) -> bool {
    if uri == "test:///default" {
        return true;
    }
    if uri.is_empty()
        || uri.len() > 255
        || uri.contains(['?', '#', ' '])
        || !uri.bytes().all(|byte| byte.is_ascii_graphic())
    {
        return false;
    }
    let Some((scheme, rest)) = uri.split_once("://") else {
        return false;
    };
    let transport = match scheme {
        "qemu" => "unix",
        _ => match scheme.strip_prefix("qemu+") {
            Some(transport) => transport,
            None => return false,
        },
    };
    let Some((authority, path)) = rest.split_once('/') else {
        return false;
    };
    if !matches!(path, "system" | "session") {
        return false;
    }
    match transport {
        "unix" => authority.is_empty(),
        "tcp" if !is_insecure_allowed => false,
        "ssh" | "tls" | "tcp" => is_libvirt_authority(authority),
        _ => false,
    }
}

/// `[user@]host[:port]`, where the host is a name or literal address.
fn is_libvirt_authority(authority: &str) -> bool {
    let host = match authority.split_once('@') {
        Some((user, host)) => {
            if user.is_empty()
                || !user
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
            {
                return false;
            }
            host
        }
        None => authority,
    };
    let host = match host.rsplit_once(':') {
        Some((host, port)) => {
            if port.is_empty()
                || !port.bytes().all(|byte| byte.is_ascii_digit())
                || port.parse::<u16>().is_err()
            {
                return false;
            }
            host
        }
        None => host,
    };
    !host.is_empty()
        && host.len() <= 253
        && !host.starts_with('.')
        && !host.ends_with('.')
        && !host.contains("..")
        && host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.'))
}
