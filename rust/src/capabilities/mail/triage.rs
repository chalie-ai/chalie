//! Email triage — v1 `mail_capability/email_triage.py` (74): sort a message into one
//! of three buckets by comparing its embedding against three anchor texts. The anchors
//! are fixed English, embedded once and cached; the model itself is the seam the search
//! router is already waiting on (`tools::search::Embedder`), so this file is the
//! algorithm and the cache, not a model client.

use std::sync::{Arc, Mutex};

use serde_json::{Map, Value};

use crate::agent::params::truthy;
use crate::capabilities::ports::EmailTriage;
use crate::tools::search::Embedder;

/// v1 `_TRIAGE_ANCHORS` (`email_triage.py:16-31`). The order is v1's dict order and it
/// is load-bearing: the winner is picked with a strict `>` from a `best_sim` of `-1.0`
/// (`:66-71`), so on equal scores the earliest anchor takes the message.
const ANCHORS: [(&str, &str); 3] = [
    (
        NOISE,
        "automated notification, marketing newsletter, system alert, promotional offer, \
         subscription digest, no-reply bulk email",
    ),
    (
        ACTIONABLE,
        "action required, please reply, deadline approaching, invoice payment due, \
         approval needed, confirm attendance, follow-up request",
    ),
    (
        INFORMATIONAL,
        "general information, status update, FYI announcement, meeting notes shared, \
         project update summary, weekly report",
    ),
];

/// v1 `"noise"` (`email_triage.py:17`), also the short-circuit for an unsubscribable
/// message (`:59-60`).
pub const NOISE: &str = "noise";

/// v1 `"actionable"` (`:21`).
pub const ACTIONABLE: &str = "actionable";

/// v1 `"informational"` (`:25`) — and v1's default when no anchor scores above `-1.0`
/// (`:66`), which includes the case of a message with nothing to compare.
pub const INFORMATIONAL: &str = "informational";

/// v1 `_build_email_text` (`:47-55`): subject, then `from <sender>`, joined by spaces;
/// a message with neither is embedded as the words `email message`.
#[must_use]
pub fn email_text(item: &Map<String, Value>) -> String {
    let mut parts: Vec<String> = Vec::new();
    let subject = text_of(item, "subject");
    if !subject.is_empty() {
        parts.push(subject);
    }
    // v1 `:51` — `item.get("from_name") or item.get("from_addr", "")`, so a display
    // name that is empty, zero or null falls through to the address.
    let mut sender = text_of(item, "from_name");
    if sender.is_empty() {
        sender = text_of(item, "from_addr");
    }
    if !sender.is_empty() {
        parts.push(format!("from {sender}"));
    }
    if parts.is_empty() {
        return "email message".to_string();
    }
    parts.join(" ")
}

fn text_of(item: &Map<String, Value>, key: &str) -> String {
    match item.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(value) if truthy(value) => value.to_string(),
        _ => String::new(),
    }
}

/// v1 `np.dot(email_emb, anchor_emb)` (`:69`): a bare dot product, no normalisation
/// step, because the model's vectors are already unit length. Lengths disagreeing is
/// not checked — v1's numpy would raise, here the shorter side simply ends.
fn dot(left: &[f32], right: &[f32]) -> f64 {
    left.iter()
        .zip(right)
        .map(|(a, b)| f64::from(*a) * f64::from(*b))
        .sum()
}

/// v1 `classify_email` (`:58-74`) with the anchor cache of `:32`/`:34`. The cache holds
/// embeddings rather than text and fills on first use; a failed embedding leaves it
/// empty, which is what v1's propagating exception does to `_anchor_cache`, so the next
/// call tries the model again.
pub struct AnchorTriage {
    embedder: Arc<dyn Embedder>,
    anchors: Mutex<Vec<(&'static str, Vec<f32>)>>,
}

impl AnchorTriage {
    #[must_use]
    pub fn new(embedder: Arc<dyn Embedder>) -> Self {
        Self {
            embedder,
            anchors: Mutex::new(Vec::new()),
        }
    }

    /// v1 `_get_anchor_embeddings` (`:34-44`) folded into the comparison it feeds.
    fn classify_by_similarity(&self, embedding: &[f32]) -> Option<String> {
        let mut guard = self.anchors.lock().ok()?;
        if guard.is_empty() {
            let mut filled = Vec::with_capacity(ANCHORS.len());
            for (category, text) in ANCHORS {
                filled.push((category, self.embedder.generate_embedding(text).ok()?));
            }
            *guard = filled;
        }
        let mut best_category = INFORMATIONAL;
        let mut best_score = -1.0_f64;
        for (category, anchor) in guard.iter() {
            let score = dot(embedding, anchor);
            if score > best_score {
                best_score = score;
                best_category = category;
            }
        }
        Some(best_category.to_string())
    }
}

impl EmailTriage for AnchorTriage {
    /// The `None` arm is the embedding model being unavailable: v1 has no such arm —
    /// the failure escapes `classify_email` — so the seam reports "no opinion" and the
    /// caller decides what an untriaged message is worth.
    fn classify(&self, item: &Map<String, Value>) -> Option<String> {
        if item.get("has_unsubscribe").is_some_and(truthy) {
            return Some(NOISE.to_string());
        }
        let embedding = self.embedder.generate_embedding(&email_text(item)).ok()?;
        self.classify_by_similarity(&embedding)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use serde_json::json;

    use crate::tools::base::ToolError;

    use super::*;

    /// One-hot on anchor vocabulary: any text mentioning `marketing`, `invoice` or
    /// `FYI` gets that category's axis, anything else the zero vector.
    struct OneHot {
        calls: AtomicUsize,
    }

    impl OneHot {
        fn new() -> Self {
            Self {
                calls: AtomicUsize::new(0),
            }
        }
    }

    impl Embedder for OneHot {
        fn generate_embedding(&self, query: &str) -> Result<Vec<f32>, ToolError> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            let lowered = query.to_lowercase();
            let axis = if lowered.contains("marketing") {
                0
            } else if lowered.contains("invoice") {
                1
            } else if lowered.contains("fyi") {
                2
            } else {
                return Ok(vec![0.0; 3]);
            };
            let mut vector = vec![0.0; 3];
            vector[axis] = 1.0;
            Ok(vector)
        }
    }

    struct Unavailable;

    impl Embedder for Unavailable {
        fn generate_embedding(&self, _query: &str) -> Result<Vec<f32>, ToolError> {
            Err(ToolError::lookup("no embedding model in v2 yet"))
        }
    }

    fn triage(embedder: Arc<dyn Embedder>) -> AnchorTriage {
        AnchorTriage::new(embedder)
    }

    #[test]
    fn an_unsubscribable_message_is_noise_before_any_model_call() {
        let service = triage(Arc::new(Unavailable));
        let item = Map::from_iter([(
            "has_unsubscribe".to_string(),
            json!({"list": "https://lists.example.org"}),
        )]);
        assert_eq!(service.classify(&item).as_deref(), Some(NOISE));
    }

    #[test]
    fn a_falsy_unsubscribe_flag_does_not_short_circuit() {
        let service = triage(Arc::new(OneHot::new()));
        for flag in [json!(false), json!(0), json!(""), json!(null)] {
            let item = Map::from_iter([
                ("has_unsubscribe".to_string(), flag),
                ("subject".to_string(), json!("Invoice for the rack")),
            ]);
            assert_eq!(service.classify(&item).as_deref(), Some(ACTIONABLE));
        }
    }

    #[test]
    fn the_closest_anchor_wins() {
        let service = triage(Arc::new(OneHot::new()));
        let mut item = Map::new();
        item.insert("subject".to_string(), json!("Invoice payment due Friday"));
        assert_eq!(service.classify(&item).as_deref(), Some(ACTIONABLE));
    }

    #[test]
    fn an_equal_score_goes_to_the_earliest_anchor() {
        let service = triage(Arc::new(OneHot::new()));
        let mut item = Map::new();
        item.insert("subject".to_string(), json!("hello"));
        assert_eq!(service.classify(&item).as_deref(), Some(NOISE));
    }

    #[test]
    fn the_anchors_are_embedded_once_and_reused() {
        let embedder = Arc::new(OneHot::new());
        let service = triage(Arc::clone(&embedder) as Arc<dyn Embedder>);
        let mut item = Map::new();
        item.insert("subject".to_string(), json!("Invoice one"));
        service.classify(&item);
        item.insert("subject".to_string(), json!("Invoice two"));
        service.classify(&item);
        // Three anchors, then one message per call.
        assert_eq!(embedder.calls.load(Ordering::Relaxed), 5);
    }

    #[test]
    fn no_model_means_no_opinion() {
        let service = triage(Arc::new(Unavailable));
        assert!(service.classify(&Map::new()).is_none());
    }

    #[test]
    fn the_embedded_text_is_subject_then_sender() {
        let mut item = Map::new();
        item.insert("subject".to_string(), json!("Quarterly report"));
        item.insert("from_name".to_string(), json!("Accounts"));
        item.insert("from_addr".to_string(), json!("billing@example.org"));
        assert_eq!(email_text(&item), "Quarterly report from Accounts");

        item.remove("from_name");
        assert_eq!(
            email_text(&item),
            "Quarterly report from billing@example.org"
        );

        item.insert("from_name".to_string(), json!(""));
        assert_eq!(
            email_text(&item),
            "Quarterly report from billing@example.org"
        );

        item.remove("subject");
        assert_eq!(email_text(&item), "from billing@example.org");

        assert_eq!(email_text(&Map::new()), "email message");
    }

    #[test]
    fn the_three_categories_are_the_v1_names() {
        let keys: HashMap<&str, ()> = ANCHORS.iter().map(|(name, _)| (*name, ())).collect();
        assert_eq!(keys.len(), 3);
        for name in [NOISE, ACTIONABLE, INFORMATIONAL] {
            assert!(keys.contains_key(name), "{name} has no anchor");
        }
    }
}
