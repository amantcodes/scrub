//! Local, regex-based PII redaction. No network calls, no ML model --
//! deliberately conservative pattern matching for the categories that are
//! most dangerous to leak into a prompt or a public paste: emails, live API
//! keys/tokens, JWTs, and internal-network IPv4 addresses.

use regex::Regex;
use std::sync::OnceLock;

struct Rule {
    name: &'static str,
    re: fn() -> &'static Regex,
    replacement: &'static str,
}

macro_rules! lazy_regex {
    ($fn_name:ident, $pat:expr) => {
        fn $fn_name() -> &'static Regex {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| Regex::new($pat).unwrap())
        }
    };
}

// --- Email addresses ---------------------------------------------------
lazy_regex!(email_re, r"(?i)[a-z0-9._%+\-]+@[a-z0-9.\-]+\.[a-z]{2,}");

// --- JWTs: header.payload.signature, each segment base64url ------------
lazy_regex!(
    jwt_re,
    r"\beyJ[A-Za-z0-9_-]{2,}\.[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]{5,}\b"
);

// --- Common cloud/service API key prefixes ------------------------------
// Each of these prefixes is specific enough to real providers' formats
// that false positives on ordinary text are rare.
lazy_regex!(
    api_key_re,
    concat!(
        r"\b(",
        r"sk-[A-Za-z0-9]{20,}",            // OpenAI-style secret keys
        r"|sk-ant-[A-Za-z0-9\-]{20,}",     // Anthropic API keys
        r"|AKIA[0-9A-Z]{16}",              // AWS access key id
        r"|ASIA[0-9A-Z]{16}",              // AWS temporary access key id
        r"|ghp_[A-Za-z0-9]{36}",           // GitHub personal access token
        r"|gho_[A-Za-z0-9]{36}",           // GitHub OAuth token
        r"|github_pat_[A-Za-z0-9_]{22,}",  // GitHub fine-grained PAT
        r"|xox[baprs]-[A-Za-z0-9\-]{10,}", // Slack tokens
        r"|AIza[0-9A-Za-z_\-]{35}",        // Google API key
        r"|glpat-[A-Za-z0-9\-_]{20,}",     // GitLab PAT
        r"|npm_[A-Za-z0-9]{36}",           // npm token
        r"|SG\.[A-Za-z0-9_\-]{20,}\.[A-Za-z0-9_\-]{20,}", // SendGrid
        r"|pk_(live|test)_[A-Za-z0-9]{20,}", // Stripe publishable key
        r"|sk_(live|test)_[A-Za-z0-9]{20,}", // Stripe secret key
        r")\b"
    )
);

// --- IPv4 addresses in RFC1918 / link-local / loopback private ranges ---
lazy_regex!(
    ipv4_re,
    concat!(
        r"\b(",
        r"127\.\d{1,3}\.\d{1,3}\.\d{1,3}",              // loopback
        r"|10\.\d{1,3}\.\d{1,3}\.\d{1,3}",              // 10.0.0.0/8
        r"|192\.168\.\d{1,3}\.\d{1,3}",                 // 192.168.0.0/16
        r"|172\.(1[6-9]|2\d|3[0-1])\.\d{1,3}\.\d{1,3}", // 172.16.0.0/12
        r"|169\.254\.\d{1,3}\.\d{1,3}",                 // link-local
        r")\b"
    )
);

fn rules() -> &'static [Rule] {
    static RULES: OnceLock<Vec<Rule>> = OnceLock::new();
    RULES.get_or_init(|| {
        vec![
            Rule {
                name: "jwt",
                re: jwt_re,
                replacement: "[REDACTED_JWT]",
            },
            Rule {
                name: "api_key",
                re: api_key_re,
                replacement: "[REDACTED_API_KEY]",
            },
            Rule {
                name: "email",
                re: email_re,
                replacement: "[REDACTED_EMAIL]",
            },
            Rule {
                name: "internal_ipv4",
                re: ipv4_re,
                replacement: "[REDACTED_IP]",
            },
        ]
    })
}

pub struct PiiReport {
    pub counts: Vec<(&'static str, usize)>,
}

impl PiiReport {
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn total(&self) -> usize {
        self.counts.iter().map(|(_, n)| n).sum()
    }
}

/// Redacts PII from `text`. JWTs and API keys are matched before emails/IPs
/// so that, e.g., a base64 JWT segment never gets partially matched by a
/// looser rule first.
pub fn scrub_pii(text: &str) -> (String, PiiReport) {
    let mut current = text.to_string();
    let mut counts = Vec::new();

    for rule in rules() {
        let re = (rule.re)();
        let mut n = 0usize;
        let replaced = re.replace_all(&current, |_: &regex::Captures| {
            n += 1;
            rule.replacement
        });
        current = replaced.into_owned();
        counts.push((rule.name, n));
    }

    (current, PiiReport { counts })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_email() {
        let (out, report) = scrub_pii("contact me at jane.doe@example.com please");
        assert_eq!(out, "contact me at [REDACTED_EMAIL] please");
        assert_eq!(report.total(), 1);
    }

    #[test]
    fn redacts_openai_style_key() {
        let key = "sk-abcdefghijklmnopqrstuvwxyz012345";
        let text = format!("export OPENAI_API_KEY={}", key);
        let (out, report) = scrub_pii(&text);
        assert!(out.contains("[REDACTED_API_KEY]"));
        assert!(!out.contains(key));
        assert_eq!(report.total(), 1);
    }

    #[test]
    fn redacts_aws_key() {
        let (out, _) = scrub_pii("AKIAIOSFODNN7EXAMPLE is my key");
        assert_eq!(out, "[REDACTED_API_KEY] is my key");
    }

    #[test]
    fn redacts_jwt() {
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dQw4w9WgXcQdQw4w9WgXcQ";
        let text = format!("Authorization: Bearer {}", jwt);
        let (out, report) = scrub_pii(&text);
        assert!(out.contains("[REDACTED_JWT]"));
        assert!(!out.contains(jwt));
        assert_eq!(report.total(), 1);
    }

    #[test]
    fn redacts_internal_ip_but_not_public_looking_context() {
        let (out, report) = scrub_pii("connect to 192.168.1.10 on the vpn");
        assert_eq!(out, "connect to [REDACTED_IP] on the vpn");
        assert_eq!(report.total(), 1);
    }

    #[test]
    fn leaves_clean_text_alone() {
        let text = "This document has no secrets in it at all.";
        let (out, report) = scrub_pii(text);
        assert_eq!(out, text);
        assert_eq!(report.total(), 0);
    }
}
