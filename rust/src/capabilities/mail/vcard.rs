//! vCard reading — v1 `mail_capability/carddav_handler.py`: `parse_vcard` (`:117-146`) and
//! the four field helpers that read a parsed card (`:275-330`). v1 hands the text to
//! `vobject.readOne` and then walks `card.contents`; there is no vobject in Rust and nothing
//! in the dependency graph parses vCard, so the language v1 actually depends on is written
//! out here: folded lines, `NAME;PARAM=value:value`, v2.1 quoted-printable, and the `N` and
//! `ORG` splitting vobject does underneath.
//!
//! The grammar is not guessed: it was probed against vobject itself (0.9.12 in a throwaway
//! venv; v1 pins `vobject>=0.9.7`, `backend/pyproject.toml:58`) and read at the source —
//! `base.py:794` name pattern, `:816` parameters, `:834` whole line, `:848` `parseParams`,
//! `:319` `ContentLine.__init__` for the encoding, `:1285` `readOne` for what a stream
//! returns. Three points are still unmodelled and recorded in `rust/plan/agent-style-forks.md`:
//! a second `=` inside one parameter run, nested components other than `VCARD`, and the
//! group prefix when `GROUP.` is not followed by a second name.

use serde_json::{Map, Value};

/// v1 `_vcard_text`/`parse_vcard` look properties up by these names. vobject keys
/// `contents` in lower case (`carddav_handler.py:277`), so this reader does the same.
const KEY_UID: &str = "uid";
const KEY_FN: &str = "fn";
const KEY_NAME: &str = "n";
const KEY_NICKNAME: &str = "nickname";
const KEY_EMAIL: &str = "email";
const KEY_TEL: &str = "tel";
const KEY_ORG: &str = "org";
const KEY_TITLE: &str = "title";

/// v1 `_vcard_typed_list` falls back to this when a property carries no `TYPE`
/// (`carddav_handler.py:317`).
pub const TYPE_OTHER: &str = "other";

/// Why a text yields no card. v1 turns every one of these into a `None` and a debug line
/// (`carddav_handler.py:135-138`), so the variants exist only to make that log honest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VCardError {
    /// Nothing readable in the text: `readOne` returns no object at all.
    NoVCard,
    /// A line that is not `NAME[;PARAM...]VALUE` — a bare word, a space before the `:`, a
    /// parameter run that never ends. vobject raises `ParseError` out of the line parser
    /// (`base.py:872`), so one bad line costs the whole card, not just the line.
    UnparseableLine,
    /// A card that opens and never closes.
    Unterminated,
    /// `END:VCARD` with no card open in front of it.
    StrayEnd,
    /// A quoted-printable value that is not valid in the charset the line declares. vobject
    /// raises from inside `ContentLine.__init__` (`base.py:357-362`), so v1 loses the card.
    BadEncoding,
}

/// One property line: v1 sees these as vobject's `obj` — a `value` and a `params` map
/// (`carddav_handler.py:22`, `:308-315`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Property {
    /// Lower-cased property name.
    pub name: String,
    /// Parameter name in upper case, each with its value list: `TYPE=HOME,VOICE` is one
    /// parameter holding two values, which is how vobject hands it to v1.
    pub params: Vec<(String, Vec<String>)>,
    /// The value with any quoted-printable decoding applied and any folding already
    /// removed. Not trimmed: v1 trims at the point of use.
    pub value: String,
}

impl Property {
    fn param(&self, name: &str) -> Option<&[String]> {
        self.params
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, values)| values.as_slice())
    }

    /// v1 `_vcard_typed_list` reads `params["TYPE"]`, taking the first entry of a list or
    /// the whole of a string, lower-cased (`:310-315`).
    fn type_of(&self) -> String {
        self.param("TYPE")
            .and_then(|values| values.first())
            .map(|first| first.to_lowercase())
            .unwrap_or_default()
    }
}

/// A parsed card: the properties in file order, as vobject's `contents` keeps them per name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VCard {
    properties: Vec<Property>,
}

impl VCard {
    #[must_use]
    pub fn properties(&self, name: &str) -> Vec<&Property> {
        self.properties
            .iter()
            .filter(|property| property.name == name)
            .collect()
    }

    /// v1 `_vcard_text` (`carddav_handler.py:275-282`): the first property of that name,
    /// its value stringified and stripped, empty when there is none.
    #[must_use]
    pub fn text(&self, name: &str) -> String {
        self.properties(name)
            .into_iter()
            .next()
            .map_or_else(String::new, |property| property.value.trim().to_string())
    }

    /// v1 `_vcard_name` (`:285-295`): vobject parses `N` into a `Name` with `.given` and
    /// `.family`. `N` is `family;given;additional;prefix;suffix`, so those are entries 0
    /// and 1; a semicolon preceded by a backslash is content, not a separator. vobject
    /// leaves the backslash in the part, and so does this.
    #[must_use]
    pub fn structured_name(&self) -> (String, String) {
        let Some(property) = self.properties(KEY_NAME).into_iter().next() else {
            return (String::new(), String::new());
        };
        let parts = split_structured(&property.value);
        let family = parts.first().map(String::as_str).unwrap_or("").trim();
        let given = parts.get(1).map(String::as_str).unwrap_or("").trim();
        (given.to_string(), family.to_string())
    }

    /// v1 `_vcard_org` (`:319-328`): vobject hands `ORG` over as a list, and v1 joins the
    /// truthy entries with single spaces. An escaped semicolon (`~` in RFC 6350) is kept.
    #[must_use]
    pub fn org(&self) -> String {
        let Some(property) = self.properties(KEY_ORG).into_iter().next() else {
            return String::new();
        };
        property
            .value
            .split(';')
            .filter(|part| !part.is_empty())
            .collect::<Vec<&str>>()
            .join(" ")
            .trim()
            .to_string()
    }

    /// v1 `_vcard_typed_list` (`:298-317`): one entry per property with a value, each
    /// `{value, type}`, `type` defaulting to `other`. v1 tests the raw value for truthiness
    /// and strips afterwards, so a property whose value is only spaces still produces an
    /// entry — with an empty value.
    #[must_use]
    pub fn typed_list(&self, name: &str) -> Vec<Map<String, Value>> {
        self.properties(name)
            .into_iter()
            .filter(|property| !property.value.is_empty())
            .map(|property| {
                let mut entry = Map::new();
                entry.insert(
                    "value".to_string(),
                    Value::String(property.value.trim().to_string()),
                );
                let type_name = property.type_of();
                entry.insert(
                    "type".to_string(),
                    Value::String(if type_name.is_empty() {
                        TYPE_OTHER.to_string()
                    } else {
                        type_name
                    }),
                );
                entry
            })
            .collect()
    }
}

/// v1 `CarddavHandler.parse_vcard` (`carddav_handler.py:117-146`): text in, contact profile
/// out, `None` for anything unparseable or without a usable identity. The `None` rule is
/// `:139-140` — no `FN` and no e-mail at all.
#[must_use]
pub fn parse_vcard(vcard_data: &str) -> Option<Map<String, Value>> {
    let card = read_one(vcard_data).ok()?;
    contact_profile(&card)
}

/// The profile shape v1 hands to `index_contact_profile` and stores under
/// `contact:<fn>`: the nine keys of `carddav_handler.py:141-146`, in that order.
#[must_use]
pub fn contact_profile(card: &VCard) -> Option<Map<String, Value>> {
    let uid = card.text(KEY_UID);
    let full_name = card.text(KEY_FN);
    let (given_name, family_name) = card.structured_name();
    let nickname = card.text(KEY_NICKNAME);
    let emails = card.typed_list(KEY_EMAIL);
    let phones = card.typed_list(KEY_TEL);
    let org = card.org();
    let title = card.text(KEY_TITLE);

    if full_name.is_empty() && emails.is_empty() {
        return None;
    }

    let mut contact = Map::new();
    contact.insert("uid".to_string(), Value::String(uid));
    contact.insert("fn".to_string(), Value::String(full_name));
    contact.insert("given_name".to_string(), Value::String(given_name));
    contact.insert("family_name".to_string(), Value::String(family_name));
    contact.insert("nickname".to_string(), Value::String(nickname));
    contact.insert(
        "emails".to_string(),
        Value::Array(emails.into_iter().map(Value::Object).collect()),
    );
    contact.insert(
        "phones".to_string(),
        Value::Array(phones.into_iter().map(Value::Object).collect()),
    );
    contact.insert("org".to_string(), Value::String(org));
    contact.insert("title".to_string(), Value::String(title));
    Some(contact)
}

/// v1's `vobject.readOne` (`carddav_handler.py:132`): the first object in the stream, or
/// nothing. `readOne` reads to the end of that object and never looks at what follows, so a
/// second card in the same text is not refused, it is simply not seen (`base.py:1290`).
pub fn read_one(vcard_data: &str) -> Result<VCard, VCardError> {
    let lines = unfold(vcard_data);
    let mut depth = 0_usize;
    let mut properties: Vec<Property> = Vec::new();
    let mut loose: Vec<Property> = Vec::new();

    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        if is_marker(line.trim(), "BEGIN", "VCARD") {
            depth += 1;
            continue;
        }
        if is_marker(line.trim(), "END", "VCARD") {
            if depth == 0 {
                return Err(VCardError::StrayEnd);
            }
            depth -= 1;
            if depth == 0 {
                break;
            }
            continue;
        }
        if depth == 0 {
            // A line sitting before the card is a content line of the object `readOne`
            // returns, with the card nested under a key v1 never reads. So the loose line
            // wins: `FN:Junk` above a `FN:Real` indexes as Junk.
            loose.push(parse_property(&line)?);
        } else if depth == 1 {
            properties.push(parse_property(&line)?);
        }
    }

    if depth > 0 {
        return Err(VCardError::Unterminated);
    }
    if !loose.is_empty() {
        return Ok(VCard { properties: loose });
    }
    if properties.is_empty() {
        return Err(VCardError::NoVCard);
    }
    Ok(VCard { properties })
}

fn is_marker(line: &str, key: &str, value: &str) -> bool {
    let Some((name, rest)) = line.split_once(':') else {
        return false;
    };
    name.eq_ignore_ascii_case(key) && rest.trim().eq_ignore_ascii_case(value)
}

/// RFC 6350 §3.1 line folding: a line continuing with one space or tab belongs to the one
/// before it. vobject unfolds the same way before v1 ever sees a property.
fn unfold(text: &str) -> Vec<String> {
    let normalised = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = Vec::new();
    for line in normalised.lines() {
        let mut chars = line.chars();
        let first = chars.next();
        if matches!(first, Some(' ') | Some('\t')) && !lines.is_empty() {
            lines
                .last_mut()
                .expect("a line to fold on to")
                .extend(chars);
        } else {
            lines.push(line.to_string());
        }
    }
    lines
}

/// One content line, grammar at `base.py:834`: an optional `GROUP.` prefix, a name of
/// `[A-Za-z0-9_-]+` with `_` read as `-` (vobject's Lotus Notes workaround, `base.py:877`),
/// then `;PARAM` runs, then `:` and the value to end of line. The value is taken as it
/// stands — vobject does not trim it, which is why `EMAIL: ` still indexes one blank e-mail.
fn parse_property(line: &str) -> Result<Property, VCardError> {
    let chars: Vec<char> = line.chars().collect();
    let mut index = 0_usize;

    let mut name = read_name(&chars, &mut index);
    if matches!(chars.get(index), Some('.')) {
        index += 1;
        name = read_name(&chars, &mut index);
    }
    if name.is_empty() {
        return Err(VCardError::UnparseableLine);
    }

    let mut params: Vec<(String, Vec<String>)> = Vec::new();
    while matches!(chars.get(index), Some(';')) {
        index += 1;
        let key = read_name(&chars, &mut index);
        if key.is_empty() {
            return Err(VCardError::UnparseableLine);
        }
        if matches!(chars.get(index), Some('=')) {
            index += 1;
            let (values, next) = read_param_values(&chars, index)?;
            params.push((key.to_uppercase(), values));
            index = next;
        } else {
            // A bare `;PARAM` keeps no value: vobject parks it in `singletonparams`, where a
            // lone `QUOTED-PRINTABLE` still switches the encoding on (`base.py:350-352`).
            params.push((key.to_uppercase(), Vec::new()));
        }
    }
    if !matches!(chars.get(index), Some(':')) {
        return Err(VCardError::UnparseableLine);
    }
    let value: String = chars[index + 1..].iter().collect();

    let value = match decoding(&params) {
        Decoding::Plain => value,
        Decoding::QuotedPrintable { charset } => {
            decode_quoted_printable(&value, charset.as_deref())?
        }
    };

    Ok(Property {
        name: name.to_lowercase(),
        params,
        value,
    })
}

/// A property name run: `[A-Za-z0-9_-]+`, underscores read as dashes. Empty means the line
/// does not start as a property at all.
fn read_name(chars: &[char], index: &mut usize) -> String {
    let mut name = String::new();
    while *index < chars.len() {
        let ch = chars[*index];
        if !(ch.is_ascii_alphanumeric() || ch == '-' || ch == '_') {
            break;
        }
        name.push(if ch == '_' { '-' } else { ch });
        *index += 1;
    }
    name
}

/// The `=value(,value)*` run after a parameter name, ending on `;` or `:`. Quoted values may
/// hold `;`, `,` and `:`; an unquoted one stops on `"`, `;`, `:`, `,` or `=` (`base.py:816`).
/// An explicit `=` with nothing after it is one empty value, not no value — `TYPE=` gives
/// v1 `['']`, which it then reads as no type at all.
fn read_param_values(chars: &[char], mut index: usize) -> Result<(Vec<String>, usize), VCardError> {
    let mut values: Vec<String> = Vec::new();
    loop {
        let mut value = String::new();
        if matches!(chars.get(index), Some('"')) {
            index += 1;
            while index < chars.len() && chars[index] != '"' {
                value.push(chars[index]);
                index += 1;
            }
            if index >= chars.len() {
                return Err(VCardError::UnparseableLine);
            }
            index += 1;
        } else {
            while index < chars.len() {
                let ch = chars[index];
                if matches!(ch, '"' | ';' | ':' | ',' | '=') {
                    break;
                }
                value.push(ch);
                index += 1;
            }
        }
        values.push(value);
        if matches!(chars.get(index), Some(',')) {
            index += 1;
            continue;
        }
        if matches!(chars.get(index), Some(';') | Some(':')) {
            return Ok((values, index));
        }
        return Err(VCardError::UnparseableLine);
    }
}

/// Whether a line is v2.1 quoted-printable, and which charset to read once the `=XX` bytes
/// are back. vobject decides this by exact string comparison, so `ENCODING=quoted-printable`
/// in lower case is not quoted-printable to it (`base.py:345-362`).
enum Decoding {
    Plain,
    QuotedPrintable { charset: Option<String> },
}

fn decoding(params: &[(String, Vec<String>)]) -> Decoding {
    let declared = charset_param(params);
    for (key, values) in params {
        if key == "ENCODING" {
            if values.iter().any(|value| value == "QUOTED-PRINTABLE") {
                // vobject drops `QUOTED-PRINTABLE` out of ENCODING and decodes in what is
                // left, falling back to CHARSET and then to UTF-8 (`base.py:345-362`).
                return Decoding::QuotedPrintable {
                    charset: values
                        .iter()
                        .find(|value| *value != "QUOTED-PRINTABLE")
                        .cloned()
                        .or(declared),
                };
            }
        } else if key == "QUOTED-PRINTABLE" && values.is_empty() {
            return Decoding::QuotedPrintable { charset: declared };
        }
    }
    Decoding::Plain
}

/// The charset a line declares, which only matters once something has said the value is
/// quoted-printable.
fn charset_param(params: &[(String, Vec<String>)]) -> Option<String> {
    params
        .iter()
        .find(|(name, _)| name == "CHARSET")
        .and_then(|(_, values)| values.first())
        .cloned()
}

/// v2.1 `ENCODING=QUOTED-PRINTABLE`: Python's `quoted-printable` codec, then a decode in the
/// declared charset (`base.py:357-362`). `=XX` becomes a byte, a line-ending `=` disappears,
/// an `=` before anything else stays an `=`, and `_` is only ever an underscore — vobject's
/// codec does not read the MIME header convention.
fn decode_quoted_printable(value: &str, charset: Option<&str>) -> Result<String, VCardError> {
    let bytes: Vec<u8> = value.bytes().collect();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0_usize;
    while index < bytes.len() {
        let ch = bytes[index];
        if ch != b'=' {
            out.push(ch);
            index += 1;
            continue;
        }
        let decoded = match bytes.get(index + 1..index + 3) {
            Some([high, low]) => hex_pair(*high, *low),
            _ => None,
        };
        if let Some(byte) = decoded {
            out.push(byte);
            index += 3;
            continue;
        }
        out.push(b'=');
        index += 1;
    }
    decode_charset(&out, charset)
}

/// The charsets a CardDAV server realistically declares. Anything else is vobject's
/// `LookupError` and v1 loses the card; a byte string that is not valid in the declared
/// charset is its `UnicodeDecodeError`, same verdict.
fn decode_charset(bytes: &[u8], charset: Option<&str>) -> Result<String, VCardError> {
    let name = charset
        .unwrap_or("utf-8")
        .to_ascii_lowercase()
        .replace('-', "_");
    match name.as_str() {
        "utf_8" | "utf8" => String::from_utf8(bytes.to_vec()).map_err(|_| VCardError::BadEncoding),
        "iso_8859_1" | "iso8859_1" | "latin_1" | "latin1" | "latin" | "8859_1" => {
            Ok(bytes.iter().map(|byte| char::from(*byte)).collect())
        }
        "us_ascii" | "ascii" if bytes.is_ascii() => {
            Ok(bytes.iter().map(|byte| char::from(*byte)).collect())
        }
        _ => Err(VCardError::BadEncoding),
    }
}

fn hex_pair(high: u8, low: u8) -> Option<u8> {
    let high = char::from(high).to_digit(16)?;
    let low = char::from(low).to_digit(16)?;
    Some(u8::try_from(high * 16 + low).unwrap_or_default())
}

/// Split a structured value on unescaped semicolons.
fn split_structured(value: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut escaped = false;
    for ch in value.chars() {
        if escaped {
            current.push('\\');
            current.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' => escaped = true,
            ';' => {
                parts.push(current.clone());
                current.clear();
            }
            other => current.push(other),
        }
    }
    parts.push(current);
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(body: &str) -> String {
        format!("BEGIN:VCARD\r\nVERSION:3.0\r\n{body}END:VCARD\r\n")
    }

    #[test]
    fn the_identity_fields_come_through_as_v1_reads_them() {
        let raw = card(
            "UID:0e8b-1\r\nFN:Dylan Grech\r\nN:Grech;Dylan;;\r\n\
             NICKNAME:Dyl\r\nTITLE:Engineer\r\nORG:Acme;Engineering\r\n",
        );
        let profile = parse_vcard(&raw).expect("a usable card");
        assert_eq!(profile["uid"], "0e8b-1");
        assert_eq!(profile["fn"], "Dylan Grech");
        assert_eq!(profile["given_name"], "Dylan");
        assert_eq!(profile["family_name"], "Grech");
        assert_eq!(profile["nickname"], "Dyl");
        assert_eq!(profile["title"], "Engineer");
        assert_eq!(profile["org"], "Acme Engineering");
    }

    #[test]
    fn typed_emails_and_phones_carry_v1s_type_or_other() {
        let raw = card(
            "FN:Ann\r\nEMAIL;TYPE=WORK:ann@work.example\r\n\
             EMAIL;TYPE=HOME,VOICE:ann@home.example\r\nEMAIL:ann@bare.example\r\n\
             TEL;TYPE=CELL:+35699999999\r\nTEL:+35670000000\r\n",
        );
        let profile = parse_vcard(&raw).expect("a usable card");
        let emails = profile["emails"].as_array().expect("an array");
        assert_eq!(emails.len(), 3);
        let types: Vec<&str> = emails
            .iter()
            .map(|email| email["type"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(types, ["work", "home", TYPE_OTHER]);
        assert_eq!(emails[0]["value"], "ann@work.example");

        let phones = profile["phones"].as_array().expect("an array");
        assert_eq!(phones[0]["value"], "+35699999999");
        assert_eq!(phones[0]["type"], "cell");
        assert_eq!(phones[1]["type"], TYPE_OTHER);
    }

    #[test]
    fn a_quoted_type_value_is_one_value_and_keeps_its_comma() {
        // vCard 2.1 quotes multi-value parameters and vobject then reads the comma as part of
        // the first value, so v1 hands on `home,voice` rather than `home`.
        let raw = card("FN:Ann\r\nTEL;TYPE=\"HOME,VOICE\":+35699999999\r\n");
        let profile = parse_vcard(&raw).expect("a usable card");
        assert_eq!(profile["phones"][0]["type"], "home,voice");
    }

    #[test]
    fn an_empty_type_value_reads_as_no_type() {
        let raw = card("FN:Ann\r\nEMAIL;TYPE=:ann@example.org\r\n");
        let profile = parse_vcard(&raw).expect("a usable card");
        assert_eq!(profile["emails"][0]["type"], TYPE_OTHER);
    }

    #[test]
    fn a_card_needs_a_name_or_an_email_to_be_worth_indexing() {
        assert!(parse_vcard(&card("UID:just-an-id\r\nTITLE:Engineer\r\n")).is_none());
        let named = parse_vcard(&card("FN:Nameless Corp\r\n")).expect("FN is enough");
        assert_eq!(named["fn"], "Nameless Corp");
        assert!(named["emails"].as_array().expect("an array").is_empty());

        let emailed = parse_vcard(&card("EMAIL:dylangrech92@gmail.com\r\n")).expect("an email");
        assert_eq!(emailed["fn"], "");
        assert_eq!(emailed["emails"][0]["value"], "dylangrech92@gmail.com");
    }

    #[test]
    fn a_folded_line_belongs_to_the_property_above_it() {
        let raw = card("FN:Very Long Name That Was Broken\r\n  Across Two Lines\r\n");
        let profile = parse_vcard(&raw).expect("a usable card");
        // One space is part of the fold, the next one is content.
        assert_eq!(
            profile["fn"],
            "Very Long Name That Was Broken Across Two Lines"
        );
    }

    #[test]
    fn quoted_printable_values_are_decoded() {
        let raw = card("FN;ENCODING=QUOTED-PRINTABLE:Andr=C3=A9\r\n");
        let profile = parse_vcard(&raw).expect("a usable card");
        assert_eq!(profile["fn"], "André");

        let folded = card("FN;ENCODING=QUOTED-PRINTABLE:Andr=C3=\r\n A9\r\n");
        assert_eq!(
            parse_vcard(&folded).expect("a qp value folded mid-pair")["fn"],
            "André"
        );

        let latin = card("FN;CHARSET=ISO-8859-1;ENCODING=QUOTED-PRINTABLE:Caf=E9\r\n");
        assert_eq!(parse_vcard(&latin).expect("latin-1 qp")["fn"], "Café");
    }

    #[test]
    fn a_quoted_printable_byte_the_charset_refuses_costs_the_card() {
        // vobject's decode raises `UnicodeDecodeError` inside the parser, so v1 indexes
        // nothing: a v2.1 latin-1 card with no CHARSET is a lost contact, not a mojibake one.
        assert!(parse_vcard(&card("FN;ENCODING=QUOTED-PRINTABLE:Caf=E9\r\n")).is_none());
        assert!(
            parse_vcard(&card(
                "FN;CHARSET=BOGUS;ENCODING=QUOTED-PRINTABLE:Caf=E9\r\n"
            ))
            .is_none()
        );
    }

    #[test]
    fn an_equals_that_is_not_a_hex_pair_is_just_an_equals() {
        let raw = card("FN;ENCODING=QUOTED-PRINTABLE:x=yy_y\r\n");
        assert_eq!(parse_vcard(&raw).expect("a usable card")["fn"], "x=yy_y");
    }

    #[test]
    fn a_value_of_only_spaces_still_produces_an_entry() {
        let raw = card("FN:Ann\r\nEMAIL: \r\n");
        let profile = parse_vcard(&raw).expect("a usable card");
        let emails = profile["emails"].as_array().expect("an array");
        assert_eq!(emails.len(), 1);
        assert_eq!(emails[0]["value"], "");
    }

    #[test]
    fn a_second_card_in_the_same_text_is_never_read() {
        let two = format!("{}{}", card("FN:Ann\r\n"), card("FN:Bob\r\n"));
        let profile = parse_vcard(&two).expect("the first card is still a card");
        assert_eq!(profile["fn"], "Ann");
    }

    #[test]
    fn a_card_that_never_closes_or_never_opens_is_not_a_card() {
        assert_eq!(
            read_one("BEGIN:VCARD\r\nFN:Ann\r\n"),
            Err(VCardError::Unterminated)
        );
        assert_eq!(
            read_one("FN:Ann\r\nEND:VCARD\r\n"),
            Err(VCardError::StrayEnd)
        );
        assert_eq!(read_one("\r\n"), Err(VCardError::NoVCard));
        assert_eq!(read_one(""), Err(VCardError::NoVCard));
    }

    #[test]
    fn one_bad_line_costs_the_whole_card() {
        // vobject raises `ParseError` out of the line parser, v1 catches it and indexes
        // nothing — a card truncated by a half-written PROPFIND response is a lost contact.
        assert!(parse_vcard(&card("FN:Ann\r\nGARBAGE\r\n")).is_none());
        assert!(parse_vcard(&card("FN :Ann\r\n")).is_none());
        assert!(parse_vcard(&card("FN:Ann\r\nTEL;TYPE=\"HOME\r\n")).is_none());
        assert!(parse_vcard(&card("FN:Ann\r\nX.FOO\r\n")).is_none());
    }

    #[test]
    fn a_group_prefix_is_not_part_of_the_property_name() {
        let profile = parse_vcard(&card("HOME.FN:Ann\r\n")).expect("a grouped FN is an FN");
        assert_eq!(profile["fn"], "Ann");
    }

    #[test]
    fn a_bare_parameter_is_dropped_but_the_line_survives() {
        let profile = parse_vcard(&card("FN;X:Ann\r\n")).expect("a bare param is no error");
        assert_eq!(profile["fn"], "Ann");
    }

    #[test]
    fn line_endings_and_surrounding_blank_lines_are_tolerated() {
        let raw =
            "\nBEGIN:VCARD\nVERSION:4.0\nFN:Ann\nEMAIL;TYPE=home:ann@icloud.com\nEND:VCARD\n\n";
        let profile = parse_vcard(raw).expect("a usable card");
        assert_eq!(profile["fn"], "Ann");
        assert_eq!(profile["emails"][0]["type"], "home");
    }

    #[test]
    fn an_escaped_semicolon_in_a_name_does_not_split_it() {
        let raw = card("FN:Ann O\\;Reilly\r\nN:O\\;Reilly;Ann;;\r\n");
        let profile = parse_vcard(&raw).expect("a usable card");
        assert_eq!(profile["family_name"], "O\\;Reilly");
        assert_eq!(profile["given_name"], "Ann");
    }

    #[test]
    fn a_loose_line_before_the_card_outranks_the_card_it_sits_on() {
        // vobject hands back the root object, whose contents are the loose lines, with the
        // card nested under a key v1 never reads.
        let raw = "FN:Junk\r\nBEGIN:VCARD\r\nVERSION:3.0\r\nFN:Real\r\nEND:VCARD\r\n";
        let profile = parse_vcard(raw).expect("a usable card");
        assert_eq!(profile["fn"], "Junk");

        let alone = parse_vcard("FN:Ann\r\n").expect("a bare property list is still contents");
        assert_eq!(alone["fn"], "Ann");
    }

    #[test]
    fn the_profile_is_the_shape_index_contact_profile_reads() {
        let raw = card("FN:Ann\r\nEMAIL:ann@example.org\r\n");
        let profile = parse_vcard(&raw).expect("a usable card");
        assert_eq!(
            profile["fn"].as_str().expect("a string"),
            "Ann",
            "the key the contact index keys on"
        );
        for key in [
            "uid",
            "fn",
            "given_name",
            "family_name",
            "nickname",
            "emails",
            "phones",
            "org",
            "title",
        ] {
            assert!(profile.contains_key(key), "{key} missing");
        }
    }
}
