//! Email address helpers — v1 `backend/utils/email_utils.py` (28), the `Email`
//! staticmethod set. `mail_capability/providers.py:7` is its only importer at v1 tip,
//! so it lives with the mail package rather than in a shared utils tree.
//!
//! v1 checks the shape with a compiled regex (`email_utils.py:5-9`). v2 has no `regex`
//! crate in the graph and one address check does not justify adding one, so the same
//! language is written out: an `atext` local part, one `@`, then two or more labels of
//! 1..=63 characters, each alphanumeric at both ends with `-` allowed inside.

/// v1 `_EMAIL_RE` local-part class (`email_utils.py:5-8`): the RFC 5322 `atext`
/// alphabet on top of ASCII alphanumerics.
const LOCAL_EXTRA: &str = "!.#$%&'*+/=?^_`{|}~-";

/// v1's domain-label cap (`:7`): `[a-zA-Z0-9-]{0,61}` between two alphanumerics, so
/// 63 characters at most.
const LABEL_MAX: usize = 63;

/// v1 `Email` (`email_utils.py:12`), a namespace of statics rather than a value.
#[derive(Debug, Clone, Copy)]
pub struct Email;

impl Email {
    /// v1 `Email.validate` (`:14-15`): strip, then a whole-string match. v1 anchors
    /// with `^…$`, so a stray space, a second `@`, a single-label domain or a hyphen
    /// at either end of a label all fail.
    #[must_use]
    pub fn validate(address: &str) -> bool {
        let Some((local, domain)) = address.trim().split_once('@') else {
            return false;
        };
        Self::local_ok(local) && Self::domain_ok(domain)
    }

    /// v1 `Email.get_domain` (`:17-18`): the text after the **last** `@`, stripped and
    /// lower-cased. With no `@` in the address it hands back the address itself — the
    /// caller's problem, and the reason `discover_provider` (`providers.py:112`) tests
    /// for the `@` before calling.
    #[must_use]
    pub fn domain(address: &str) -> String {
        let tail = address.rsplit_once('@').map_or(address, |(_, tail)| tail);
        tail.trim().to_lowercase()
    }

    /// v1 `Email.get_local` (`:20-21`): the text before the last `@`, stripped but not
    /// lower-cased.
    #[must_use]
    pub fn local(address: &str) -> String {
        let head = address.rsplit_once('@').map_or(address, |(head, _)| head);
        head.trim().to_string()
    }

    /// v1 `Email.normalize` (`:23-24`): strip and lower-case, no shape check.
    #[must_use]
    pub fn normalize(address: &str) -> String {
        address.trim().to_lowercase()
    }

    fn local_ok(local: &str) -> bool {
        !local.is_empty()
            && local
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || LOCAL_EXTRA.contains(ch))
    }

    fn domain_ok(domain: &str) -> bool {
        let mut labels = 0_usize;
        for label in domain.split('.') {
            labels += 1;
            if !Self::label_ok(label) {
                return false;
            }
        }
        labels >= 2
    }

    fn label_ok(label: &str) -> bool {
        let bytes = label.as_bytes();
        !bytes.is_empty()
            && bytes.len() <= LABEL_MAX
            && bytes
                .first()
                .is_some_and(|byte| byte.is_ascii_alphanumeric())
            && bytes
                .last()
                .is_some_and(|byte| byte.is_ascii_alphanumeric())
            && bytes
                .iter()
                .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shapes_v1s_expression_accepts() {
        assert!(Email::validate("dylan@grck.lan"));
        assert!(Email::validate("a.b+c%e'f!g~h@sub.mail.me.com"));
        assert!(Email::validate("  padded@icloud.com  "));
        assert!(Email::validate("x@123.456"));
        assert!(Email::validate("x@a-b.com"));
        let longest = format!("dylan@{}.com", "a".repeat(LABEL_MAX));
        assert!(Email::validate(&longest));
    }

    #[test]
    fn the_shapes_v1s_expression_rejects() {
        for address in [
            "no-at-sign",
            "@icloud.com",
            "dylan@",
            "dylan@icloud",
            "dy lan@icloud.com",
            "dy(lan@icloud.com",
            "dylan@@icloud.com",
            "a@b@c.com",
            "dylan@-icloud.com",
            "dylan@icloud-.com",
            "dylan@icloud..com",
            "dylan@icloud.com.",
        ] {
            assert!(!Email::validate(address), "{address} should not validate");
        }
        let over = format!("dylan@{}.com", "a".repeat(LABEL_MAX + 1));
        assert!(!Email::validate(&over));
    }

    #[test]
    fn the_split_wins_on_the_last_at_sign() {
        assert_eq!(Email::domain("a@first@C.COM "), "c.com");
        assert_eq!(Email::local("a@b@c.com"), "a@b");
    }

    #[test]
    fn an_address_with_no_at_sign_comes_back_unchanged() {
        assert_eq!(Email::domain("no-at"), "no-at");
        assert_eq!(Email::local("no-at"), "no-at");
        assert_eq!(Email::domain("a@"), "");
    }

    #[test]
    fn only_normalize_lower_cases() {
        assert_eq!(Email::normalize("  A@B.COM "), "a@b.com");
        assert_eq!(Email::local("  A@B.COM  "), "A");
    }
}
