/// Returns whether an allowlist pattern matches a value in full.
///
/// `*` matches any run of characters including `/`, `?` matches exactly one,
/// and every other byte is literal. There are no character classes, no
/// alternation and no partial matches: a pattern authorises what it spells out
/// and nothing adjacent to it. Iterative with a single backtrack point, so a
/// pattern of repeated wildcards cannot cost exponential time.
#[must_use]
pub fn is_glob_match(pattern: &str, value: &str) -> bool {
    let (pattern, value) = (pattern.as_bytes(), value.as_bytes());
    let (mut p, mut v) = (0, 0);
    // Where to resume if the current `*` turns out to have consumed too little.
    let (mut star, mut resume) = (None, 0);
    while v < value.len() {
        match pattern.get(p) {
            Some(b'*') => {
                star = Some(p);
                resume = v;
                p += 1;
            }
            Some(&byte) if byte == b'?' || byte == value[v] => {
                p += 1;
                v += 1;
            }
            _ => match star {
                Some(index) => {
                    p = index + 1;
                    resume += 1;
                    v = resume;
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|&byte| byte == b'*')
}
