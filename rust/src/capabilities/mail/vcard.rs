//! vCard reading — v1 `mail_capability/carddav_handler.py`: `parse_vcard` (`:117-146`) and
//! the four field helpers that read a parsed card (`:275-330`). v1 hands the text to
//! `vobject.readOne` and then walks `card.contents`; there is no vobject in Rust and nothing
//! in the dependency graph parses vCard. The line grammar those calls depend on — folded
//! lines, `NAME;PARAM=value`, v2.1 quoted-printable — is vCard's and iCalendar's alike, so it
//! lives once in [`super::lines`]. What is only a card stays here: which object `readOne`
//! hands back, and what `FN`, `N`, `ORG`, `EMAIL` and `TEL` mean.
//!
//! The grammar is not guessed: it was probed against vobject itself (0.9.12 in a throwaway
//! venv; v1 pins `vobject>=0.9.7`, `backend/pyproject.toml:58`) and read at the source —
//! `base.py:794` name pattern, `:816` parameters, `:834` whole line, `:848` `parseParams`,
//! `:319` `ContentLine.__init__` for the encoding, `:1285` `readOne` for what a stream
//! returns. Three points are still unmodelled and recorded in `rust/plan/agent-style-forks.md`:
//! a second `=` inside one parameter run, nested components other than `VCARD`, and the
//! group prefix when `GROUP.` is not followed by a second name.

use super::lines::{
    LineError, Property, marker, parse_property, split_structured, text_value, typed_entry, unfold,
};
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

/// The properties of the object `readOne` returned, in file order — v1 walks
/// `card.contents`, which vobject keeps in that order (`carddav_handler.py:133`).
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
            .map_or_else(String::new, text_value)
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
        let parts = split_structured(&property.value, ';');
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
            .map(|property| typed_entry(property, TYPE_OTHER))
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
///
/// The line grammar itself is [`super::lines`], which vCard and iCalendar share. What is
/// vCard-specific here is the object selection: only `BEGIN:VCARD` / `END:VCARD` open and
/// close the object, the loose lines in front of a card outrank the card under them, and the
/// reader stops at the end of the first object. [`super::lines::read_stream`] instead reads
/// every component in the stream, which is what a CalDAV event set needs.
pub fn read_one(vcard_data: &str) -> Result<VCard, LineError> {
    let mut depth = 0_usize;
    let mut properties: Vec<Property> = Vec::new();
    let mut loose: Vec<Property> = Vec::new();

    for line in unfold(vcard_data) {
        if line.trim().is_empty() {
            continue;
        }
        if card_marker(line.trim(), "BEGIN") {
            depth += 1;
            continue;
        }
        if card_marker(line.trim(), "END") {
            if depth == 0 {
                return Err(LineError::StrayEnd);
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
        } else {
            properties.push(parse_property(&line)?);
        }
    }

    if depth > 0 {
        return Err(LineError::Unterminated);
    }
    if !loose.is_empty() {
        return Ok(VCard { properties: loose });
    }
    if properties.is_empty() {
        return Err(LineError::Empty);
    }
    Ok(VCard { properties })
}

/// `BEGIN:VCARD` / `END:VCARD`: the marker word is case-insensitive in [`super::lines`] and
/// the component name is too here, which is what vobject's `begin_re` does.
fn card_marker(line: &str, word: &str) -> bool {
    marker(line, word).is_some_and(|name| name.eq_ignore_ascii_case("VCARD"))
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
            Err(LineError::Unterminated)
        );
        assert_eq!(
            read_one("FN:Ann\r\nEND:VCARD\r\n"),
            Err(LineError::StrayEnd)
        );
        assert_eq!(read_one("\r\n"), Err(LineError::Empty));
        assert_eq!(read_one(""), Err(LineError::Empty));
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
