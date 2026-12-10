//! A reader for the XML a DAV server answers with, written out rather than pulled in: D25 ruled
//! the substrate in-house because `Cargo.lock` (400 packages) parses no vCard, no iCalendar and
//! no XML, and `roxmltree` would have served nothing else (`plan/turn-loop-waves.md:290`).
//!
//! The behaviour was probed against Python's `xml.etree.ElementTree`, which is what v1's `caldav`
//! library reads multistatus bodies with, not guessed. Six behaviours that a shortcut would get
//! wrong, each pinned by a test below: an undeclared prefix is an error rather than a literal
//! name; an unknown named entity is an error, while `&#65;` and `&#x41;` both read as `A`; a
//! comment is not text, so `<R><!-- hi --></R>` has no text at all; text is never trimmed, so
//! `<R>  hi  </R>` is two spaces each side; the default namespace does not touch attributes; and
//! anything after the root element — a second root, or trailing words — loses the document.
//!
//! What is deliberately not modelled: a DOCTYPE's internal subset, an external entity, and the
//! `xml:` prefix, which `ElementTree` resolves to its own namespace and this reader leaves as
//! declared, and a `xmlns:` declaration repeated on one element. DAV answers contain none of them.

/// Why a body yields no document. The wording is what a DAV handler puts in front of a
/// user, so each case says what went wrong rather than naming the enum.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum XmlError {
    /// Nothing readable in the body at all.
    Empty,
    /// A `<` where a name should start, or a name character that is not one.
    BadToken,
    /// A tag that never closes, or a document ending inside a tag.
    UnexpectedEnd,
    /// An `</name>` that does not name the element open in front of it.
    MismatchedEnd,
    /// A prefix used before any `xmlns:prefix` declares it (`unbound prefix`).
    UnboundPrefix,
    /// A named entity outside the five XML defines (`undefined entity`).
    UndefinedEntity,
    /// The same attribute twice on one element.
    DuplicateAttribute,
    /// A second root element, or text after the root.
    JunkAfterRoot,
    /// A `&#…;` outside the range a character can hold.
    BadCharacter,
}

impl std::fmt::Display for XmlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let reason = match self {
            XmlError::Empty => "no document in the body",
            XmlError::BadToken => "a tag that does not parse",
            XmlError::UnexpectedEnd => "a tag left open at the end of the body",
            XmlError::MismatchedEnd => "a closing tag that does not match",
            XmlError::UnboundPrefix => "a prefix used before it was declared",
            XmlError::UndefinedEntity => "an entity XML does not define",
            XmlError::DuplicateAttribute => "the same attribute twice on one element",
            XmlError::JunkAfterRoot => "content after the root element",
            XmlError::BadCharacter => "a character reference out of range",
        };
        write!(f, "{reason}")
    }
}

impl std::error::Error for XmlError {}

/// One element: its local name, the namespace its prefix (or the default) resolves to, its
/// attributes, the text sitting directly inside it, and the elements nested in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub name: String,
    pub namespace: Option<String>,
    /// Attribute values already entity-decoded. An unprefixed attribute carries no namespace
    /// even inside a default namespace — XML says so and `ElementTree` obeys.
    pub attributes: Vec<Attribute>,
    /// The text runs directly inside this element, concatenated, in order. `ElementTree` keeps
    /// the run before the first child in `.text` and the rest in `.tail`; v1 only ever reads the
    /// text of a leaf, where the two are the same thing.
    pub text: String,
    pub children: Vec<Node>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attribute {
    pub name: String,
    pub namespace: Option<String>,
    pub value: String,
}

impl Node {
    /// The first child with this name in this namespace. Pass `None` for an element that is in
    /// no namespace.
    #[must_use]
    pub fn child(&self, name: &str, namespace: Option<&str>) -> Option<&Node> {
        self.children
            .iter()
            .find(|child| child.matches(name, namespace))
    }

    /// Every child with this name in this namespace, in document order — `multistatus` bodies are
    /// read by iterating `response` this way.
    #[must_use]
    pub fn children(&self, name: &str, namespace: Option<&str>) -> Vec<&Node> {
        self.children
            .iter()
            .filter(|child| child.matches(name, namespace))
            .collect()
    }

    /// The text of the named child, or `None` when that child is absent. A child present but
    /// empty gives `Some("")`, which is how v1 tells an empty `<D:href>` from a missing one.
    #[must_use]
    pub fn text_of(&self, name: &str, namespace: Option<&str>) -> Option<&str> {
        self.child(name, namespace).map(|child| child.text.as_str())
    }

    #[must_use]
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|attribute| attribute.name == name)
            .map(|attribute| attribute.value.as_str())
    }

    #[must_use]
    pub fn matches(&self, name: &str, namespace: Option<&str>) -> bool {
        self.name == name && self.namespace.as_deref() == namespace
    }

    /// This element and everything under it, parent before children.
    #[must_use]
    pub fn walk(&self) -> Vec<&Node> {
        let mut all = vec![self];
        for child in &self.children {
            all.extend(child.walk());
        }
        all
    }
}

/// Read one document. Whitespace, comments and processing instructions may sit outside the root;
/// anything else there loses the whole body.
pub fn read_document(text: &str) -> Result<Node, XmlError> {
    let mut reader = Reader::new(text);
    reader.skim()?;
    if reader.at_end() {
        return Err(XmlError::Empty);
    }
    let root = reader.element()?;
    reader.skim()?;
    if !reader.at_end() {
        return Err(XmlError::JunkAfterRoot);
    }
    Ok(root)
}

/// A prefix in scope, and the URI it resolves to. `xmlns` itself is the empty prefix: it names
/// the default namespace for everything unprefixed inside it.
type Scope = Vec<(String, String)>;

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    /// One scope per open element, each already carrying everything its parents declared, so a
    /// child reads the prefixes its parents declared — what XML says and what a `multistatus`
    /// body depends on, since the namespace sits on the outermost element.
    scopes: Vec<Scope>,
}

impl<'a> Reader<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            bytes: text.as_bytes(),
            at: 0,
            scopes: Vec::new(),
        }
    }

    fn at_end(&self) -> bool {
        self.at >= self.bytes.len()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn starts(&self, prefix: &str) -> bool {
        self.bytes[self.at..].starts_with(prefix.as_bytes())
    }

    fn skip(&mut self, count: usize) {
        self.at += count;
    }

    /// Step over whitespace, comments and processing instructions, and over the prolog and
    /// document-type declarations that may open a body.
    fn skim(&mut self) -> Result<(), XmlError> {
        loop {
            while self.peek().is_some_and(|byte| byte.is_ascii_whitespace()) {
                self.skip(1);
            }
            if self.starts("<!--") {
                self.skip(4);
                self.close_at("-->")?;
                continue;
            }
            if self.starts("<?") {
                self.skip(2);
                self.close_at("?>")?;
                continue;
            }
            if self.starts("<!") {
                self.skip(2);
                self.close_at(">")?;
                continue;
            }
            return Ok(());
        }
    }

    fn close_at(&mut self, marker: &str) -> Result<(), XmlError> {
        let end = find(self.bytes, self.at, marker.as_bytes()).ok_or(XmlError::UnexpectedEnd)?;
        self.at = end + marker.len();
        Ok(())
    }

    /// One element, from its `<` to its `>` or `/>`, with everything nested inside it read the
    /// same way. Namespace declarations are collected into a scope for the element's own
    /// children, then dropped on the way out.
    fn element(&mut self) -> Result<Node, XmlError> {
        if self.peek() != Some(b'<') {
            return Err(XmlError::BadToken);
        }
        self.skip(1);
        let name = self.name()?;
        let mut declared: Scope = Vec::new();
        let mut pending: Vec<(String, String, String)> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        let mut attributes: Vec<Attribute> = Vec::new();
        let mut self_closing = false;
        loop {
            while self.peek().is_some_and(|byte| byte.is_ascii_whitespace()) {
                self.skip(1);
            }
            if self.starts("/>") {
                self.skip(2);
                self_closing = true;
                break;
            }
            if self.peek() == Some(b'>') {
                self.skip(1);
                break;
            }
            let attribute_name = self.name()?;
            while self.peek().is_some_and(|byte| byte.is_ascii_whitespace()) {
                self.skip(1);
            }
            if self.peek() != Some(b'=') {
                return Err(XmlError::BadToken);
            }
            self.skip(1);
            while self.peek().is_some_and(|byte| byte.is_ascii_whitespace()) {
                self.skip(1);
            }
            let quote = self.peek().ok_or(XmlError::UnexpectedEnd)?;
            if quote != b'"' && quote != b'\'' {
                return Err(XmlError::BadToken);
            }
            self.skip(1);
            let value = self.text_until(&[quote])?;
            self.skip(1);
            if seen.contains(&attribute_name) {
                return Err(XmlError::DuplicateAttribute);
            }
            seen.push(attribute_name.clone());
            let (prefix, local) = split_name(&attribute_name);
            if prefix == "xmlns" {
                declared.push((local.to_string(), value.value));
                continue;
            }
            if prefix.is_empty() && local == "xmlns" {
                declared.push((String::new(), value.value));
                continue;
            }
            pending.push((prefix.to_string(), local.to_string(), value.value));
        }

        // XML gives every declaration on an element scope over the whole element, including the
        // attributes written before it, so the names are resolved only once the tag is closed.
        let mut scope = self.scopes.last().cloned().unwrap_or_default();
        scope.extend(declared);
        self.scopes.push(scope.clone());
        let (prefix, local) = split_name(&name);
        let namespace = resolve(prefix, &scope)?;
        for (prefix, local, value) in pending {
            // An unprefixed attribute carries no namespace even inside a default namespace: XML
            // 1.0 §6.2 says so and `ElementTree` obeys, which is why `<R xmlns="DAV:" k="v"/>`
            // reads `k` with no URI while `R` itself has one.
            attributes.push(Attribute {
                name: local,
                namespace: if prefix.is_empty() {
                    None
                } else {
                    resolve(&prefix, &scope)?
                },
                value,
            });
        }
        let mut node = Node {
            name: local.to_string(),
            namespace,
            attributes,
            text: String::new(),
            children: Vec::new(),
        };
        if self_closing {
            self.scopes.pop();
            return Ok(node);
        }
        loop {
            if self.at_end() {
                return Err(XmlError::UnexpectedEnd);
            }
            if self.starts("</") {
                self.skip(2);
                let closed = self.name()?;
                while self.peek().is_some_and(|byte| byte.is_ascii_whitespace()) {
                    self.skip(1);
                }
                if self.peek() != Some(b'>') {
                    return Err(XmlError::BadToken);
                }
                self.skip(1);
                if closed != name {
                    return Err(XmlError::MismatchedEnd);
                }
                self.scopes.pop();
                return Ok(node);
            }
            if self.starts("<!--") {
                self.skip(4);
                self.close_at("-->")?;
                continue;
            }
            if self.starts("<![CDATA[") {
                self.skip(9);
                let end = find(self.bytes, self.at, b"]]>").ok_or(XmlError::UnexpectedEnd)?;
                node.text.push_str(self.slice(self.at, end));
                self.at = end + 3;
                continue;
            }
            if self.starts("<?") {
                self.skip(2);
                self.close_at("?>")?;
                continue;
            }
            if self.peek() == Some(b'<') {
                node.children.push(self.element()?);
                continue;
            }
            node.text.push_str(&self.text_until(b"<")?.value);
        }
    }

    /// An element or attribute name: XML name characters, and nothing else.
    fn name(&mut self) -> Result<String, XmlError> {
        let start = self.at;
        loop {
            let Some(byte) = self.peek() else {
                return Err(XmlError::UnexpectedEnd);
            };
            if byte.is_ascii_alphanumeric()
                || matches!(byte, b'.' | b'-' | b'_' | b':')
                || byte >= 0x80
            {
                self.skip(1);
                continue;
            }
            break;
        }
        if start == self.at {
            return Err(XmlError::BadToken);
        }
        Ok(self.slice(start, self.at).to_string())
    }

    /// Text up to one of the given bytes, with the character references read. A `<` or `&` that
    /// starts a reference and does not finish one is the error XML gives, not a literal.
    fn text_until(&mut self, stops: &[u8]) -> Result<Decoded, XmlError> {
        let mut out = String::new();
        loop {
            let Some(byte) = self.peek() else {
                return Err(XmlError::UnexpectedEnd);
            };
            if stops.contains(&byte) {
                return Ok(Decoded { value: out });
            }
            if byte != b'&' {
                // A whole run of plain text is cut and appended in one go, which is also what
                // keeps a multi-byte character intact: the scan only ever breaks on an ASCII
                // `&` or one of the stop bytes.
                let run = self.at;
                while self
                    .peek()
                    .is_some_and(|byte| byte != b'&' && !stops.contains(&byte))
                {
                    self.skip(1);
                }
                out.push_str(self.slice(run, self.at));
                continue;
            }
            let start = self.at;
            self.skip(1);
            if self.peek() == Some(b'#') {
                self.skip(1);
                let hex = self.peek() == Some(b'x');
                if hex {
                    self.skip(1);
                }
                let digits_start = self.at;
                while self.peek().is_some_and(|digit| {
                    if hex {
                        digit.is_ascii_hexdigit()
                    } else {
                        digit.is_ascii_digit()
                    }
                }) {
                    self.skip(1);
                }
                if digits_start == self.at || self.peek() != Some(b';') {
                    self.at = start;
                    return Err(XmlError::UndefinedEntity);
                }
                self.skip(1);
                let digits = std::str::from_utf8(&self.bytes[digits_start..self.at - 1])
                    .map_err(|_| XmlError::BadCharacter)?;
                let code = if hex {
                    i64::from_str_radix(digits, 16).ok()
                } else {
                    digits.parse::<i64>().ok()
                }
                .ok_or(XmlError::BadCharacter)?;
                let Some(ch) =
                    char::from_u32(u32::try_from(code).map_err(|_| XmlError::BadCharacter)?)
                else {
                    return Err(XmlError::BadCharacter);
                };
                out.push(ch);
                continue;
            }
            let word_start = self.at;
            while self.peek().is_some_and(|word| word.is_ascii_alphabetic()) {
                self.skip(1);
            }
            if self.peek() != Some(b';') {
                self.at = start;
                return Err(XmlError::UndefinedEntity);
            }
            let word = self.slice(word_start, self.at);
            self.skip(1);
            out.push_str(match word {
                "amp" => "&",
                "lt" => "<",
                "gt" => ">",
                "quot" => "\"",
                "apos" => "'",
                _ => return Err(XmlError::UndefinedEntity),
            });
        }
    }

    fn slice(&self, from: usize, to: usize) -> &'a str {
        // Every call site cuts on ASCII delimiters, so both indices sit on a character boundary.
        std::str::from_utf8(&self.bytes[from..to]).unwrap_or("")
    }
}

struct Decoded {
    value: String,
}

/// The scope stack an element's prefixes resolve against: the element's own declarations first,
/// then whatever its parents declared.
fn resolve(prefix: &str, scope: &Scope) -> Result<Option<String>, XmlError> {
    if prefix.is_empty() {
        return Ok(scope
            .iter()
            .rev()
            .find(|(held, _)| held.is_empty())
            .map(|(_, uri)| uri.clone()));
    }
    if prefix == "xml" {
        return Ok(None);
    }
    scope
        .iter()
        .rev()
        .find(|(held, _)| held == prefix)
        .map(|(_, uri)| Some(uri.clone()))
        .ok_or(XmlError::UnboundPrefix)
}

fn split_name(name: &str) -> (&str, &str) {
    match name.split_once(':') {
        Some((prefix, local)) => (prefix, local),
        None => ("", name),
    }
}

fn find(haystack: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    let end = haystack.len().checked_sub(needle.len())?;
    (from..=end).find(|start| haystack[*start..].starts_with(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAV: &str = "DAV:";

    #[test]
    fn a_default_namespace_covers_every_unprefixed_name() {
        let root = read_document(r#"<R xmlns="DAV:"><href>/a</href></R>"#).expect("parses");
        assert_eq!(root.name, "R");
        assert_eq!(root.namespace.as_deref(), Some(DAV));
        assert_eq!(root.children("href", Some(DAV)).len(), 1);
        assert_eq!(root.text_of("href", Some(DAV)), Some("/a"));
    }

    #[test]
    fn a_prefix_resolves_to_the_uri_it_was_declared_with() {
        let root = read_document(r#"<D:response xmlns:D="DAV:"><D:href>/a</D:href></D:response>"#)
            .expect("parses");
        assert_eq!(root.name, "response");
        assert_eq!(root.namespace.as_deref(), Some(DAV));
        assert_eq!(root.text_of("href", Some(DAV)), Some("/a"));
        assert_eq!(root.child("href", None), None);
    }

    #[test]
    fn a_prefix_used_before_it_is_declared_loses_the_body() {
        assert_eq!(
            read_document(r"<D:response><D:href>/a</D:href></D:response>"),
            Err(XmlError::UnboundPrefix)
        );
    }

    #[test]
    fn a_namespace_redeclared_lower_down_scopes_only_its_subtree() {
        let root =
            read_document(r#"<R xmlns="DAV:"><S xmlns="urn:x"><T/></S></R>"#).expect("parses");
        assert_eq!(root.namespace.as_deref(), Some(DAV));
        let inner = root.child("S", Some("urn:x")).expect("scoped");
        assert_eq!(
            inner.child("T", Some("urn:x")).map(|t| t.name.as_str()),
            Some("T")
        );
        assert!(root.child("S", Some(DAV)).is_none());
    }

    #[test]
    fn the_default_namespace_does_not_touch_attributes() {
        let root = read_document(r#"<R xmlns="DAV:" xmlns:p="urn:p" p:k="v" plain="w"/>"#)
            .expect("parses");
        assert_eq!(root.attribute("k"), Some("v"));
        assert_eq!(root.attributes[0].namespace.as_deref(), Some("urn:p"));
        assert_eq!(root.attribute("plain"), Some("w"));
        assert_eq!(root.attributes[1].namespace, None);
        assert_eq!(root.namespace.as_deref(), Some(DAV));
    }

    #[test]
    fn a_declaration_written_after_an_attribute_still_covers_it() {
        let root = read_document(r#"<R p:k="v" xmlns:p="urn:p"/>"#).expect("parses");
        assert_eq!(root.attributes[0].namespace.as_deref(), Some("urn:p"));
    }

    #[test]
    fn an_inner_element_reads_the_namespace_its_parent_declared() {
        let root = read_document(r#"<D:multistatus xmlns:D="DAV:"><D:response><D:href>/a</D:href></D:response></D:multistatus>"#)
            .expect("parses");
        let response = root.child("response", Some(DAV)).expect("scoped");
        assert_eq!(response.text_of("href", Some(DAV)), Some("/a"));
    }

    #[test]
    fn a_redeclared_prefix_wins_inside_its_own_element() {
        let root =
            read_document(r#"<R xmlns:p="urn:one"><S xmlns:p="urn:two" p:a="1"/><T p:b="2"/></R>"#)
                .expect("parses");
        // Probed against `ElementTree`: it keys the attributes `{urn:two}a` and `{urn:one}b`
        // while both elements stay in no namespace at all — an `xmlns:p` declaration binds a
        // prefix, it never moves the element carrying it.
        assert_eq!(root.child("S", Some("urn:two")).map(|_| ()), None);
        let s_node = root.child("S", None).expect("unprefixed stays bare");
        assert_eq!(s_node.attributes[0].namespace.as_deref(), Some("urn:two"));
        let t_node = root.child("T", None).expect("outer default");
        assert_eq!(t_node.attributes[0].namespace.as_deref(), Some("urn:one"));
    }

    #[test]
    fn an_unknown_entity_loses_the_body_and_a_numeric_one_reads() {
        assert_eq!(
            read_document("<R>&fudge;</R>"),
            Err(XmlError::UndefinedEntity)
        );
        let root = read_document("<R>&#65;&#x41;&amp;&lt;&gt;&quot;&apos;</R>").expect("parses");
        assert_eq!(root.text, "AA&<>\"'");
    }

    #[test]
    fn a_character_reference_out_of_range_loses_the_body() {
        assert_eq!(
            read_document("<R>&#xD800;</R>"),
            Err(XmlError::BadCharacter)
        );
    }

    #[test]
    fn cdata_is_text_and_a_comment_is_not() {
        assert_eq!(
            read_document("<R><![CDATA[a<b]]></R>")
                .expect("parses")
                .text,
            "a<b"
        );
        let root = read_document("<R><!-- hi --><a/></R>").expect("parses");
        assert_eq!(root.text, "");
        assert_eq!(root.children("a", None).len(), 1);
    }

    #[test]
    fn text_is_never_trimmed() {
        assert_eq!(
            read_document("<R>  hi  </R>").expect("parses").text,
            "  hi  "
        );
    }

    #[test]
    fn a_prolog_and_a_type_declaration_are_skipped() {
        let root = read_document(r#"<?xml version="1.0" encoding="utf-8"?><!DOCTYPE R><R/>"#)
            .expect("parses");
        assert_eq!(root.name, "R");
    }

    #[test]
    fn a_self_closing_tag_is_a_leaf() {
        let root = read_document("<R><a/></R>").expect("parses");
        assert_eq!(root.children("a", None).len(), 1);
        assert!(root.children("a", None)[0].children.is_empty());
    }

    #[test]
    fn attribute_values_are_entity_decoded() {
        let root = read_document(r#"<R a="x&amp;y"/>"#).expect("parses");
        assert_eq!(root.attribute("a"), Some("x&y"));
    }

    #[test]
    fn anything_after_the_root_loses_the_body() {
        assert_eq!(read_document("<R/><S/>"), Err(XmlError::JunkAfterRoot));
        assert_eq!(read_document("<R/>trailing"), Err(XmlError::JunkAfterRoot));
        read_document("<R/>  <!-- fine -->  ").expect("parses");
    }

    #[test]
    fn a_mismatched_close_and_a_bare_angle_bracket_lose_the_body() {
        assert_eq!(read_document("<R></S>"), Err(XmlError::MismatchedEnd));
        assert_eq!(read_document("<R>a<b</R>"), Err(XmlError::BadToken));
        assert_eq!(read_document("<R>"), Err(XmlError::UnexpectedEnd));
        assert_eq!(read_document("   "), Err(XmlError::Empty));
    }

    #[test]
    fn the_same_attribute_twice_loses_the_body() {
        assert_eq!(
            read_document(r#"<R a="1" a="2"/>"#),
            Err(XmlError::DuplicateAttribute)
        );
    }

    #[test]
    fn a_multistatus_body_reads_the_way_v1_reads_it() {
        let body = r#"<?xml version="1.0" encoding="utf-8"?>
<D:multistatus xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
  <D:response>
    <D:href>/cal/home/1.ics</D:href>
    <D:propstat><D:prop><D:getetag>"abc"</D:getetag></D:prop></D:propstat>
    <C:calendar-data>BEGIN:VEVENT&#13;END:VEVENT</C:calendar-data>
  </D:response>
</D:multistatus>"#;
        let root = read_document(body).expect("parses");
        assert_eq!(root.name, "multistatus");
        let responses = root.children("response", Some(DAV));
        assert_eq!(responses.len(), 1);
        let response = responses[0];
        assert_eq!(response.text_of("href", Some(DAV)), Some("/cal/home/1.ics"));
        let etag = response
            .child("propstat", Some(DAV))
            .and_then(|stat| stat.child("prop", Some(DAV)))
            .and_then(|prop| prop.text_of("getetag", Some(DAV)));
        assert_eq!(etag, Some("\"abc\""));
        assert_eq!(
            response.text_of("calendar-data", Some("urn:ietf:params:xml:ns:caldav")),
            Some("BEGIN:VEVENT\rEND:VEVENT")
        );
    }

    #[test]
    fn walk_visits_every_element_parent_first() {
        let root = read_document("<R><A><B/></A><C/></R>").expect("parses");
        let names: Vec<&str> = root.walk().iter().map(|node| node.name.as_str()).collect();
        assert_eq!(names, ["R", "A", "B", "C"]);
    }
}
