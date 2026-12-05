//! Whether a newer version has been published.
//!
//! The list of releases is read from GitHub. Nothing is sent but the
//! request itself, nothing is downloaded or installed: what comes back is
//! the number of the newest version and the page it is published on.

use std::cmp::Ordering;

/// Where the releases are listed, and the page of one of them.
pub const HOST: &str = "api.github.com";
pub const LIST: &str = "/repos/devplayvas/playvas-clear/releases?per_page=30";
pub const PAGE: &str = "https://github.com/devplayvas/playvas-clear/releases/tag/";
/// The answer is a list of a few dozen releases; anything much larger is not it.
#[cfg(windows)]
const MAX_ANSWER: usize = 4 * 1024 * 1024;

/// A version number as in `0.3.0` or `v0.1.0-beta.2`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    numbers: [u64; 3],
    pre: Vec<String>,
}

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let text = text.strip_prefix('v').unwrap_or(text);
        let (core, pre) = match text.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (text, None),
        };
        let mut numbers = [0u64; 3];
        let mut parts = core.split('.');
        for number in &mut numbers {
            let part = parts.next()?;
            if part.is_empty() || part.len() > 9 || !part.bytes().all(|byte| byte.is_ascii_digit()) || (part.len() > 1 && part.starts_with('0')) {
                return None;
            }
            *number = part.parse().ok()?;
        }
        if parts.next().is_some() {
            return None;
        }
        let pre = match pre {
            Some(pre) => {
                let pre: Vec<String> = pre.split('.').map(str::to_string).collect();
                // As semantic versioning has it: no leading zeros in numbers.
                let leading_zero = |part: &String| part.len() > 1 && part.starts_with('0') && part.bytes().all(|byte| byte.is_ascii_digit());
                if pre.iter().any(|part| part.is_empty() || part.len() > 20 || !part.bytes().all(|byte| byte.is_ascii_alphanumeric()) || leading_zero(part)) {
                    return None;
                }
                pre
            }
            None => Vec::new(),
        };
        Some(Version { numbers, pre })
    }
}

impl Ord for Version {
    /// As semantic versioning orders them: a test version comes before the
    /// version it leads to.
    fn cmp(&self, other: &Self) -> Ordering {
        self.numbers.cmp(&other.numbers).then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => {
                for (left, right) in self.pre.iter().zip(&other.pre) {
                    let order = match (left.parse::<u64>(), right.parse::<u64>()) {
                        (Ok(left), Ok(right)) => left.cmp(&right),
                        (Ok(_), Err(_)) => Ordering::Less,
                        (Err(_), Ok(_)) => Ordering::Greater,
                        (Err(_), Err(_)) => left.cmp(right),
                    };
                    if order != Ordering::Equal {
                        return order;
                    }
                }
                self.pre.len().cmp(&other.pre.len())
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A published version newer than this one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Newer {
    /// As shown: `0.3.1`, `0.4.0-beta.1`.
    pub version: String,
    /// The tag of its release, to open its page with.
    pub tag: String,
}

/// Whether a tag can be put in the address of a release page as it is.
pub fn is_plain_tag(tag: &str) -> bool {
    !tag.is_empty() && tag.len() <= 40 && tag.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-') && Version::parse(tag).is_some()
}

/// The page of a release, or `None` for a tag that is not a plain version.
pub fn page_of(tag: &str) -> Option<String> {
    is_plain_tag(tag).then(|| format!("{PAGE}{tag}"))
}

/// The newest published version above `current` in a list of releases as
/// GitHub gives it. Drafts and tags that are not version numbers are left out.
pub fn newer_in(current: &str, answer: &str) -> Option<Newer> {
    let current = Version::parse(current)?;
    let releases: Vec<serde_json::Value> = serde_json::from_str(answer).ok()?;
    releases
        .iter()
        .filter(|release| release.get("draft").and_then(|draft| draft.as_bool()) == Some(false))
        .filter_map(|release| release.get("tag_name")?.as_str())
        .filter(|tag| is_plain_tag(tag))
        .filter_map(|tag| Some((Version::parse(tag)?, tag)))
        .filter(|(version, _)| *version > current)
        .max_by(|left, right| left.0.cmp(&right.0))
        .map(|(_, tag)| Newer { version: tag.strip_prefix('v').unwrap_or(tag).to_string(), tag: tag.to_string() })
}

/// Asks GitHub for the list of releases; `None` when there is no answer.
#[cfg(windows)]
pub fn fetch(agent: &str) -> Option<String> {
    use windows::Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_MAX_HTTP_AUTOMATIC_REDIRECTS, WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
        WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
    };
    use std::time::{Duration, Instant};
    /// The whole answer, however slowly it comes, is waited for this long at most.
    const ALL_IN: Duration = Duration::from_secs(30);
    let started = Instant::now();
    use windows::core::{HSTRING, PCWSTR};

    /// Closes a handle when it goes out of use.
    struct Handle(*mut core::ffi::c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: the handle came from WinHTTP and is closed once.
                let _ = unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }
    fn open(handle: *mut core::ffi::c_void) -> Option<Handle> {
        (!handle.is_null()).then_some(Handle(handle))
    }

    // SAFETY: every handle is closed by `Handle` in the reverse order of
    // opening; buffers passed in outlive the calls that use them.
    unsafe {
        let session = open(WinHttpOpen(&HSTRING::from(agent), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 15_000).ok()?;
        let connection = open(WinHttpConnect(session.0, &HSTRING::from(HOST), 443, 0))?;
        let request = open(WinHttpOpenRequest(connection.0, &HSTRING::from("GET"), &HSTRING::from(LIST), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        // The headers of the answer are waited for apart from the timeouts
        // above (90 seconds unless set), and each redirect starts the wait anew.
        WinHttpSetOption(Some(request.0), WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT, Some(&15_000u32.to_ne_bytes())).ok()?;
        WinHttpSetOption(Some(request.0), WINHTTP_OPTION_MAX_HTTP_AUTOMATIC_REDIRECTS, Some(&3u32.to_ne_bytes())).ok()?;
        let headers: Vec<u16> = "Accept: application/vnd.github+json\r\n".encode_utf16().collect();
        WinHttpAddRequestHeaders(request.0, &headers, WINHTTP_ADDREQ_FLAG_ADD).ok()?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;
        let mut status = 0u32;
        let mut length = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut status as *mut u32 as *mut core::ffi::c_void), &mut length, std::ptr::null_mut()).ok()?;
        if status != 200 {
            return None;
        }
        let mut answer = Vec::new();
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            let mut read = 0u32;
            WinHttpReadData(request.0, chunk.as_mut_ptr() as *mut core::ffi::c_void, chunk.len() as u32, &mut read).ok()?;
            if read == 0 {
                break;
            }
            answer.extend_from_slice(chunk.get(..read as usize)?);
            if answer.len() > MAX_ANSWER || started.elapsed() > ALL_IN {
                return None;
            }
        }
        String::from_utf8(answer).ok()
    }
}

#[cfg(not(windows))]
pub fn fetch(_: &str) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn orders_versions_with_test_versions_before_the_version_they_lead_to() {
        assert!(v("0.1.0-beta.1") < v("0.1.0-beta.2"));
        assert!(v("0.1.0-beta.2") < v("0.1.0"));
        assert!(v("0.1.0") < v("0.1.1"));
        assert!(v("0.2.0") < v("0.10.0"));
        assert!(v("1.0.0-beta.10") > v("1.0.0-beta.9"));
        assert!(v("1.0.0-alpha") < v("1.0.0-alpha.1"));
        assert!(v("1.0.0-1") < v("1.0.0-alpha"));
        assert_eq!(v("v0.3.0"), v("0.3.0"));
        assert_eq!(v("0.0.0-0.alpha0"), v("0.0.0-0.alpha0"));
    }

    #[test]
    fn refuses_what_is_not_a_version_number() {
        for text in ["", "v", "1", "1.2", "1.2.3.4", "1.2.x", "1.2.3-", "1.2.3-a..b", "1.2.3-a b", "1.2.3/../x", "１.2.3", "1.2.3-ß", "1234567890.0.0", "000.3.0", "0.03.0", "1.0.0-01"] {
            assert_eq!(Version::parse(text), None, "{text}");
        }
    }

    #[test]
    fn a_release_page_only_for_a_plain_tag() {
        assert_eq!(page_of("v0.3.1").as_deref(), Some("https://github.com/devplayvas/playvas-clear/releases/tag/v0.3.1"));
        assert_eq!(page_of("v0.1.0-beta.2").as_deref(), Some("https://github.com/devplayvas/playvas-clear/releases/tag/v0.1.0-beta.2"));
        for tag in ["", "v0.3.1/../../evil", "v0.3.1?x=1", "v0.3.1#a", "../v0.3.1", "v0.3.1 ", "latest", "https://evil.example/v1.0.0"] {
            assert_eq!(page_of(tag), None, "{tag}");
        }
    }

    #[test]
    fn finds_the_newest_published_version_above_this_one() {
        let answer = r#"[
            {"tag_name": "v0.2.0", "draft": false, "prerelease": true},
            {"tag_name": "v0.9.0", "draft": true, "prerelease": false},
            {"tag_name": "v0.3.1", "draft": false, "prerelease": true},
            {"tag_name": "v0.3.1-beta.1", "draft": false, "prerelease": true},
            {"tag_name": "nightly", "draft": false},
            {"tag_name": "v0.4.0/../x", "draft": false},
            {"tag_name": 5, "draft": false},
            {"draft": false}
        ]"#;
        assert_eq!(newer_in("0.3.0", answer), Some(Newer { version: "0.3.1".into(), tag: "v0.3.1".into() }));
        assert_eq!(newer_in("0.3.1", answer), None);
        assert_eq!(newer_in("0.3.1-beta.1", answer).map(|newer| newer.tag), Some("v0.3.1".into()));
    }

    #[test]
    fn a_release_without_the_draft_mark_or_an_answer_that_is_not_a_list_gives_nothing() {
        assert_eq!(newer_in("0.1.0", r#"[{"tag_name": "v9.0.0"}]"#), None);
        assert_eq!(newer_in("0.1.0", r#"{"message": "API rate limit exceeded"}"#), None);
        assert_eq!(newer_in("0.1.0", "not json"), None);
        assert_eq!(newer_in("0.1.0", "[]"), None);
        assert_eq!(newer_in("broken", r#"[{"tag_name": "v9.0.0", "draft": false}]"#), None);
    }

    /// Asks GitHub for real; run on purpose, with a connection:
    /// `pnpm test:win -p playvas-clear-core --lib -- update --ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn the_real_list_of_releases_has_the_published_versions() {
        let answer = fetch("PlayvasClear-test").expect("an answer from GitHub");
        let newer = newer_in("0.0.1", &answer).expect("a published version");
        println!("newest published: {newer:?}");
        assert!(Version::parse(&newer.version).unwrap() >= v("0.2.0"));
        assert_eq!(newer_in("999.0.0", &answer), None);
    }
}
