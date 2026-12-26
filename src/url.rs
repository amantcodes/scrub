//! Strips known tracking/identity query parameters from URLs found in text,
//! while leaving functional query parameters (search terms, pagination,
//! video timestamps, IDs the destination actually needs) intact.

use regex::Regex;
use std::sync::OnceLock;

/// Query-parameter names (exact, case-insensitive) known to carry
/// cross-platform tracking identity rather than page-functional state.
const TRACKING_PARAMS: &[&str] = &[
    // Google/Universal Analytics + Google Ads
    "utm_source",
    "utm_medium",
    "utm_campaign",
    "utm_term",
    "utm_content",
    "utm_id",
    "utm_name",
    "utm_reader",
    "utm_social",
    "utm_social-type",
    "gclid",
    "gclsrc",
    "gbraid",
    "wbraid",
    "dclid",
    // Facebook / Meta
    "fbclid",
    "fb_action_ids",
    "fb_action_types",
    "fb_source",
    "fb_ref",
    // Microsoft / Bing / LinkedIn
    "msclkid",
    "li_fat_id",
    // TikTok
    "ttclid",
    // Twitter/X
    "twclid",
    "s",
    "t",
    // YouTube share tracking (the video-id `v` param is NOT touched)
    "si",
    "feature",
    "app",
    // Reddit / share tokens
    "share_id",
    "context",
    "utm_name_",
    "rdt",
    // Instagram
    "igshid",
    "igsh",
    // Mailchimp
    "mc_cid",
    "mc_eid",
    // HubSpot
    "_hsenc",
    "_hsmi",
    "hsCtaTracking",
    // Marketo / Vero / other ESPs
    "vero_id",
    "vero_conv",
    "mkt_tok",
    // Yandex
    "yclid",
    // Generic affiliate/referral
    "ref",
    "ref_src",
    "ref_url",
    "referrer",
    "spm",
    "scm",
    // Snapchat
    "sc_uid",
    // Pinterest
    "epik",
];

fn tracking_param_set() -> &'static std::collections::HashSet<&'static str> {
    static SET: OnceLock<std::collections::HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| TRACKING_PARAMS.iter().copied().collect())
}

fn url_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"https?://[^\s<>\[\]\)\(\}\{\x22\x27]+").unwrap())
}

/// Special-case: on youtu.be / youtube.com short-share links, `si=` is a
/// per-share tracking token, but on youtube.com watch links `t=` is a real
/// timestamp and must be preserved. Handled implicitly since `t`/`s` are
/// only stripped when equal to short single-letter Twitter/X share tokens
/// -- see NOTE below for the precise policy.
fn split_query(url: &str) -> (&str, Option<&str>, Option<&str>) {
    let (base, fragment) = match url.find('#') {
        Some(i) => (&url[..i], Some(&url[i + 1..])),
        None => (url, None),
    };
    match base.find('?') {
        Some(i) => (&base[..i], Some(&base[i + 1..]), fragment),
        None => (base, None, fragment),
    }
}

fn is_youtube_host(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    h == "youtu.be" || h.ends_with("youtube.com")
}

fn host_of(url_no_query: &str) -> &str {
    let after_scheme = url_no_query.splitn(2, "://").nth(1).unwrap_or(url_no_query);
    let host_and_path = after_scheme.splitn(2, '/').next().unwrap_or(after_scheme);
    host_and_path
}

/// Strips tracking parameters from a single URL string (no surrounding
/// text). Returns the cleaned URL and how many parameters were removed.
pub fn clean_single_url(url: &str) -> (String, usize) {
    let (path_part, query, fragment) = split_query(url);
    let host = host_of(path_part);
    let is_yt = is_youtube_host(host);
    let tracking = tracking_param_set();

    let mut removed = 0usize;
    let kept: Vec<String> = match query {
        None => Vec::new(),
        Some(q) if q.is_empty() => Vec::new(),
        Some(q) => q
            .split('&')
            .filter(|pair| !pair.is_empty())
            .filter_map(|pair| {
                let key = pair.split('=').next().unwrap_or("");
                let key_lower = key.to_ascii_lowercase();

                // `t` and `s` are real, functional params on YouTube
                // (timestamp) and short-link redirect targets, so never
                // strip them there even though they're tracking noise
                // elsewhere (e.g. Twitter/X share links).
                let is_yt_functional = is_yt && (key_lower == "t" || key_lower == "s");

                if !is_yt_functional && tracking.contains(key_lower.as_str()) {
                    removed += 1;
                    None
                } else {
                    Some(pair.to_string())
                }
            })
            .collect(),
    };

    let mut cleaned = path_part.to_string();
    if !kept.is_empty() {
        cleaned.push('?');
        cleaned.push_str(&kept.join("&"));
    }
    if let Some(f) = fragment {
        cleaned.push('#');
        cleaned.push_str(f);
    }
    (cleaned, removed)
}

/// Finds every URL in `text` and strips tracking parameters from each,
/// returning the rewritten text and the total number of parameters removed.
pub fn clean_urls_in_text(text: &str) -> (String, usize) {
    let re = url_regex();
    let mut total_removed = 0usize;
    let mut out = String::with_capacity(text.len());
    let mut last = 0usize;

    for m in re.find_iter(text) {
        out.push_str(&text[last..m.start()]);
        let (cleaned, removed) = clean_single_url(m.as_str());
        total_removed += removed;
        out.push_str(&cleaned);
        last = m.end();
    }
    out.push_str(&text[last..]);
    (out, total_removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_utm_params() {
        let url = "https://example.com/article?utm_source=newsletter&utm_medium=email&id=42";
        let (cleaned, removed) = clean_single_url(url);
        assert_eq!(cleaned, "https://example.com/article?id=42");
        assert_eq!(removed, 2);
    }

    #[test]
    fn strips_fbclid() {
        let url = "https://shop.example.com/product?fbclid=abc123&sku=99";
        let (cleaned, removed) = clean_single_url(url);
        assert_eq!(cleaned, "https://shop.example.com/product?sku=99");
        assert_eq!(removed, 1);
    }

    #[test]
    fn drops_query_entirely_when_all_tracking() {
        let url = "https://x.com/status/1?utm_source=x&fbclid=y";
        let (cleaned, removed) = clean_single_url(url);
        assert_eq!(cleaned, "https://x.com/status/1");
        assert_eq!(removed, 2);
    }

    #[test]
    fn preserves_youtube_timestamp() {
        let url = "https://youtu.be/dQw4w9WgXcQ?si=abcdefg&t=42";
        let (cleaned, removed) = clean_single_url(url);
        assert_eq!(cleaned, "https://youtu.be/dQw4w9WgXcQ?t=42");
        assert_eq!(removed, 1);
    }

    #[test]
    fn leaves_functional_search_query_alone() {
        let url = "https://example.com/search?q=rust+cli&page=2";
        let (cleaned, removed) = clean_single_url(url);
        assert_eq!(cleaned, url);
        assert_eq!(removed, 0);
    }

    #[test]
    fn cleans_url_embedded_in_text() {
        let text = "check this out https://example.com?utm_source=x nice right";
        let (out, removed) = clean_urls_in_text(text);
        assert_eq!(out, "check this out https://example.com nice right");
        assert_eq!(removed, 1);
    }
}
