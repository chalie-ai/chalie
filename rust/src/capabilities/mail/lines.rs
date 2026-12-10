//! The line grammar vCard and iCalendar share — RFC 6350 §3 and RFC 5545 §3.4 are the same
//! text: `NAME;PARAM=value` content lines, folded by a leading space or tab, wrapped in
//! `BEGIN:NAME` / `END:NAME` components. v1 reads both through one library (`vobject` for
//! cards, `icalendar` for events), and the two are the same parser with different component
//! names, so the grammar lives here once.
//!
//! The grammar was probed against vobject 0.9.12 in a throwaway venv, not guessed — v1 pins
//! `vobject>=0.9.7` (`backend/pyproject.toml:58`). Read it at `base.py:794` (name), `:816`
//! (parameter), `:834` (whole line), `:848` (`parseParams`), `:319` (`ContentLine` encoding).
//! The behaviours that were wrong as guesses — values are never trimmed, a bare `;PARAM` is
//! kept, one bad line aborts the stream — are pinned by the tests at the bottom of this file
//! and by the vCard tests in [`super::vcard`].

use serde_json::{Map, Value};

/// Why a stream yields nothing. Both libraries raise out of the parser rather than skipping
/// a bad line, so v1 loses the whole card or event set on one malformed line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineError {
    /// Nothing readable: no component and no content line.
    Empty,
    /// A line that is not `NAME[;PARAM...]VALUE` — a bare word, a space before the `:`, a
    /// parameter run that never ends, an unterminated quote (`base.py:872`).
    UnparseableLine,
    /// A `BEGIN:` with no matching `END:`.
    Unterminated,
    /// An `END:` with no component open in front of it.
    StrayEnd,
    /// A quoted-printable value that is not valid in the charset the line declares. Both
    /// libraries raise from inside the line parser (`base.py:357-362`).
    BadEncoding,
    /// A content line outside any component, where the reader insists on a parent:
    /// `Property "X-FOO" does not have a parent component` (`icalendar`).
    NoParent,
    /// More than one component at the top level, where the reader insists on exactly one:
    /// `Found multiple components where only one is allowed` (`icalendar`).
    MultipleComponents,
}

/// One content line: a lower-cased name, the parameters in file order, and the value with
/// any folding and quoted-printable decoding already applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Property {
    /// Lower-cased property name; a `GROUP.` prefix is read off and dropped, as vobject does.
    pub name: String,
    /// Parameter name in upper case with its value list, in file order. A bare `;PARAM` is
    /// kept with no values, which is how vobject carries `;QUOTED-PRINTABLE`.
    pub params: Vec<(String, Vec<String>)>,
    /// The value, folded and decoded but never trimmed: vobject does not trim it, which is
    /// why `EMAIL: ` indexes one blank e-mail.
    pub value: String,
}

impl Property {
    #[must_use]
    pub fn param(&self, name: &str) -> Option<&[String]> {
        self.params
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, values)| values.as_slice())
    }
}

/// A component: `BEGIN:NAME` to `END:NAME`, with its own content lines and the components
/// nested inside it. iCalendar's `VCALENDAR > VEVENT` is the reason nesting is modelled;
/// v1 walks it with `icalendar.Calendar().walk()` (`caldav_handler.py:233`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Component {
    /// Marker name, upper case: `VCARD`, `VCALENDAR`, `VEVENT`.
    pub name: String,
    pub properties: Vec<Property>,
    pub children: Vec<Component>,
}

impl Component {
    /// The component and everything inside it, parent before children — the order
    /// `icalendar`'s `walk()` yields, which is what v1 iterates.
    #[must_use]
    pub fn walk(&self) -> Vec<&Component> {
        let mut all = vec![self];
        for child in &self.children {
            all.extend(child.walk());
        }
        all
    }

    /// First property of this name on this component, not searching children.
    #[must_use]
    pub fn property(&self, name: &str) -> Option<&Property> {
        let name = name.to_lowercase();
        self.properties.iter().find(|p| p.name == name)
    }

    /// Every property of this name on this component: v1 collects `ATTENDEE` as a list, and
    /// `icalendar` hands one value or a list depending on how many there are
    /// (`caldav_handler.py:272-278`).
    #[must_use]
    pub fn properties(&self, name: &str) -> Vec<&Property> {
        let name = name.to_lowercase();
        self.properties.iter().filter(|p| p.name == name).collect()
    }
}

/// A whole stream: the components in file order, and the content lines that sit outside any
/// component. vobject returns those loose lines as the root object's `contents`, which is
/// what v1 reads for a card (`base.py:1206`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stream {
    pub loose: Vec<Property>,
    pub components: Vec<Component>,
}

/// Read a whole stream the way `vobject` reads one, which is how v1 reads a vCard
/// (`carddav_handler.py:132`): one bad line anywhere costs the text, content lines outside a
/// component belong to the root object and are legal (`base.py:1206`), and whatever follows
/// the first component is simply there for the taking.
pub fn read_stream(text: &str) -> Result<Stream, LineError> {
    scan(text, &VOBJECT)
}

/// Read a whole stream the way `icalendar` reads one, which is how v1 gets at its events
/// (`caldav_handler.py:229` walking `icalendar_instance`). Probed against icalendar 7.3.3;
/// v1 pins `icalendar>=5.0.0` (`backend/pyproject.toml:56`). Four behaviours differ from
/// vobject and all four were wrong as guesses:
///
/// - an unparseable line is skipped *inside* a component but raises outside one
///   (`Content line could not be parsed into parts: 'GARBAGE': Invalid content line`);
/// - a line that parses outside a component still raises, because it has no parent
///   (`Property "X-FOO" does not have a parent component`);
/// - an `END:` naming something other than the component that is open closes it anyway;
/// - exactly one component at the top level: none, or two, is an error.
pub fn read_calendar_stream(text: &str) -> Result<Stream, LineError> {
    scan(text, &ICALENDAR)
}

/// Where the two line readers part company. Everything else — folding, the name and parameter
/// runs, quoted-printable — is shared, because RFC 6350 §3 and RFC 5545 §3.4 are the same
/// grammar and both libraries implement it the same way where they implement it at all.
struct StreamPolicy {
    /// What an unparseable line inside a component costs.
    bad_line: BadLine,
    /// What a content line outside every component costs.
    loose_line: LooseLine,
    /// What an `END:` that names another component costs.
    end_mismatch: EndMismatch,
    /// How many components may sit at the top level.
    top_level: TopLevel,
}

enum BadLine {
    /// Lose the whole stream.
    Fail,
    /// Drop the line, keep the stream. Outside a component a bad line always loses it —
    /// icalendar raises there too, which is why `scan` checks the stack before consulting
    /// this.
    SkipInComponent,
}

enum LooseLine {
    /// Belongs to the root object, which is what `readOne` then returns.
    RootContents,
    /// An error: a property with no component to hang from.
    Reject,
}

enum EndMismatch {
    /// Lose the stream.
    Fail,
    /// Close whatever is open, which is what icalendar's scanner does.
    CloseOpen,
}

enum TopLevel {
    /// Any number, including none.
    Any,
    /// One and only one.
    ExactlyOne,
}

const VOBJECT: StreamPolicy = StreamPolicy {
    bad_line: BadLine::Fail,
    loose_line: LooseLine::RootContents,
    end_mismatch: EndMismatch::Fail,
    top_level: TopLevel::Any,
};

const ICALENDAR: StreamPolicy = StreamPolicy {
    bad_line: BadLine::SkipInComponent,
    loose_line: LooseLine::Reject,
    end_mismatch: EndMismatch::CloseOpen,
    top_level: TopLevel::ExactlyOne,
};

fn scan(text: &str, policy: &StreamPolicy) -> Result<Stream, LineError> {
    let mut loose: Vec<Property> = Vec::new();
    let mut completed: Vec<Component> = Vec::new();
    // A stack, not a flag: `BEGIN:VCALENDAR` holds `VEVENT`s, and a card may hold a `VCALENDAR`.
    let mut stack: Vec<Component> = Vec::new();

    for line in unfold(text) {
        if line.trim().is_empty() {
            continue;
        }
        if let Some(name) = marker(line.trim(), "BEGIN") {
            stack.push(Component {
                name: name.to_uppercase(),
                properties: Vec::new(),
                children: Vec::new(),
            });
            continue;
        }
        if let Some(name) = marker(line.trim(), "END") {
            let wanted = name.to_uppercase();
            let closed = match stack.pop() {
                Some(component) => {
                    if component.name != wanted && matches!(policy.end_mismatch, EndMismatch::Fail)
                    {
                        return Err(LineError::StrayEnd);
                    }
                    component
                }
                None => return Err(LineError::StrayEnd),
            };
            match stack.last_mut() {
                Some(parent) => parent.children.push(closed),
                None => completed.push(closed),
            }
            continue;
        }
        match parse_property(&line) {
            Ok(property) => match stack.last_mut() {
                Some(component) => component.properties.push(property),
                None if matches!(policy.loose_line, LooseLine::RootContents) => {
                    loose.push(property)
                }
                None => return Err(LineError::NoParent),
            },
            Err(error) => {
                if stack.is_empty() || matches!(policy.bad_line, BadLine::Fail) {
                    return Err(error);
                }
            }
        }
    }

    if !stack.is_empty() {
        return Err(LineError::Unterminated);
    }
    match policy.top_level {
        TopLevel::Any if completed.is_empty() && loose.is_empty() => return Err(LineError::Empty),
        TopLevel::Any => {}
        TopLevel::ExactlyOne if completed.len() == 1 => {}
        TopLevel::ExactlyOne if completed.is_empty() => return Err(LineError::Empty),
        TopLevel::ExactlyOne => return Err(LineError::MultipleComponents),
    }
    Ok(Stream {
        loose,
        components: completed,
    })
}

/// `BEGIN:NAME` / `END:NAME`, case-insensitive on the marker word, as vobject's `begin_re`
/// and icalendar's component scanner both are. The component name is returned as written;
/// callers that care about a particular component compare it themselves.
#[must_use]
pub fn marker(line: &str, word: &str) -> Option<String> {
    let (name, rest) = line.split_once(':')?;
    if !name.eq_ignore_ascii_case(word) {
        return None;
    }
    let value = rest.trim();
    if value.is_empty() {
        return None;
    }
    Some(value.to_string())
}

/// RFC 6350 §3.1 / RFC 5545 §3.4 folding: a line starting with one space or tab belongs to
/// the line before it, and the leading whitespace is not content.
pub fn unfold(text: &str) -> Vec<String> {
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

/// One content line: an optional `GROUP.` prefix, a name of `[A-Za-z0-9_-]+` with `_` read
/// as `-` (vobject's Lotus Notes workaround, `base.py:877`), then `;PARAM` runs, then `:`
/// and the value to the end of the line.
pub fn parse_property(line: &str) -> Result<Property, LineError> {
    let chars: Vec<char> = line.chars().collect();
    let mut index = 0_usize;

    let mut name = read_name(&chars, &mut index);
    if matches!(chars.get(index), Some('.')) {
        index += 1;
        name = read_name(&chars, &mut index);
    }
    if name.is_empty() {
        return Err(LineError::UnparseableLine);
    }

    let mut params: Vec<(String, Vec<String>)> = Vec::new();
    while matches!(chars.get(index), Some(';')) {
        index += 1;
        let key = read_name(&chars, &mut index);
        if key.is_empty() {
            return Err(LineError::UnparseableLine);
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
        return Err(LineError::UnparseableLine);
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
fn read_param_values(chars: &[char], mut index: usize) -> Result<(Vec<String>, usize), LineError> {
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
                return Err(LineError::UnparseableLine);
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
        return Err(LineError::UnparseableLine);
    }
}

/// Whether a line is v2.1 quoted-printable, and which charset to read once the `=XX` bytes
/// are back. vobject decides by exact string comparison, so `ENCODING=quoted-printable` in
/// lower case is not quoted-printable to it (`base.py:345-362`).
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
fn decode_quoted_printable(value: &str, charset: Option<&str>) -> Result<String, LineError> {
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

/// The charsets a DAV server realistically declares. Anything else is vobject's
/// `LookupError` and v1 loses the card; a byte string that is not valid in the declared
/// charset is its `UnicodeDecodeError`, same verdict.
fn decode_charset(bytes: &[u8], charset: Option<&str>) -> Result<String, LineError> {
    let name = charset
        .unwrap_or("utf-8")
        .to_ascii_lowercase()
        .replace('-', "_");
    match name.as_str() {
        "utf_8" | "utf8" => String::from_utf8(bytes.to_vec()).map_err(|_| LineError::BadEncoding),
        "iso_8859_1" | "iso8859_1" | "latin_1" | "latin1" | "latin" | "8859_1" => {
            Ok(bytes.iter().map(|byte| char::from(*byte)).collect())
        }
        "us_ascii" | "ascii" if bytes.is_ascii() => {
            Ok(bytes.iter().map(|byte| char::from(*byte)).collect())
        }
        _ => Err(LineError::BadEncoding),
    }
}

fn hex_pair(high: u8, low: u8) -> Option<u8> {
    let high = char::from(high).to_digit(16)?;
    let low = char::from(low).to_digit(16)?;
    Some(u8::try_from(high * 16 + low).unwrap_or_default())
}

/// Split a structured value on unescaped separators — `N:family;given;additional`,
/// `ORG:one;two`, `CATEGORIES:a,b`. A backslash protects the separator and is left in the
/// value, which is what vobject's `Name` does and what v1 then reads back (`n-esc` in the
/// oracle probe keeps `Grech\`).
#[must_use]
pub fn split_structured(value: &str, separator: char) -> Vec<String> {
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
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == separator {
            parts.push(current.clone());
            current.clear();
            continue;
        }
        current.push(ch);
    }
    parts.push(current);
    parts
}

/// A property value with its `\n`, `\N` and commas read as v1 reads them.
#[must_use]
pub fn text_value(property: &Property) -> String {
    property.value.trim().to_string()
}

/// The `{ "value": …, "type": … }` pair v1 builds for e-mail and telephone entries
/// (`carddav_handler.py:322-331`).
#[must_use]
pub fn typed_entry(property: &Property, default_type: &str) -> Map<String, Value> {
    let mut entry = Map::new();
    entry.insert(
        "value".to_string(),
        Value::String(property.value.trim().to_string()),
    );
    let declared = property
        .param("TYPE")
        .and_then(|values| values.first())
        .map(|first| first.to_lowercase())
        .unwrap_or_default();
    entry.insert(
        "type".to_string(),
        Value::String(if declared.is_empty() {
            default_type.to_string()
        } else {
            declared
        }),
    );
    entry
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folded_line_belongs_to_the_property_above_it() {
        let lines = unfold("FN:Broken\r\n  Across Two Lines\r\n");
        assert_eq!(lines, ["FN:Broken Across Two Lines"]);
    }

    #[test]
    fn a_component_keeps_its_children() {
        let stream = read_stream(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:e1\r\nEND:VEVENT\r\n\
             PRODID:-//x//EN\r\nBEGIN:VEVENT\r\nUID:e2\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        )
        .expect("a calendar");
        assert!(stream.loose.is_empty());
        assert_eq!(stream.components.len(), 1);
        let calendar = &stream.components[0];
        assert_eq!(calendar.name, "VCALENDAR");
        assert_eq!(calendar.properties.len(), 2);
        let walked: Vec<&str> = calendar.walk().iter().map(|c| c.name.as_str()).collect();
        assert_eq!(walked, ["VCALENDAR", "VEVENT", "VEVENT"]);
        assert_eq!(
            calendar.walk()[2].property("uid").map(|p| p.value.as_str()),
            Some("e2")
        );
    }

    #[test]
    fn a_child_component_ends_on_its_own_marker() {
        assert_eq!(
            read_stream("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nEND:VCALENDAR\r\n"),
            Err(LineError::StrayEnd)
        );
        assert_eq!(
            read_stream("BEGIN:VCALENDAR\r\nUID:x\r\n"),
            Err(LineError::Unterminated)
        );
        assert_eq!(
            read_stream("BEGIN:VCALENDAR\r\nEND:VCARD\r\n"),
            Err(LineError::StrayEnd)
        );
    }

    #[test]
    fn a_marker_only_counts_as_a_marker() {
        // `BEGINX:VCARD` is a property, not a component.
        let stream = read_stream("BEGINX:VCARD\r\n").expect("a loose line");
        assert_eq!(stream.loose.len(), 1);
        assert_eq!(stream.loose[0].name, "beginx");
        assert_eq!(
            parse_property("END:VEVENT"),
            Ok(Property {
                name: "end".to_string(),
                params: Vec::new(),
                value: "VEVENT".to_string(),
            })
        );
    }

    #[test]
    fn a_parameter_run_ends_the_name_and_not_the_value() {
        let property =
            parse_property("DTSTART;TZID=Europe/Malta:20260101T090000").expect("a dated property");
        assert_eq!(property.name, "dtstart");
        assert_eq!(
            property.params,
            vec![("TZID".to_string(), vec!["Europe/Malta".to_string()])]
        );
        assert_eq!(property.value, "20260101T090000");
    }

    #[test]
    fn a_quoted_parameter_value_protects_every_separator() {
        let property = parse_property("X;P=\"a;b,c\";Q=1:v").expect("a protected value");
        assert_eq!(
            property.params,
            vec![
                ("P".to_string(), vec!["a;b,c".to_string()]),
                ("Q".to_string(), vec!["1".to_string()]),
            ]
        );
    }

    #[test]
    fn escaped_separators_survive_the_split_uneescaped() {
        assert_eq!(
            split_structured("Grech\\;Ann;;", ';'),
            ["Grech\\;Ann", "", ""]
        );
        assert_eq!(
            split_structured("Acme;;Engineering", ';'),
            ["Acme", "", "Engineering"]
        );
    }

    #[test]
    fn icalendar_keeps_the_stream_when_a_line_inside_a_component_is_garbage() {
        let raw =
            "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a@t\nGARBAGE\nF N:x\nEND:VEVENT\nEND:VCALENDAR\n";
        let stream = read_calendar_stream(raw).expect("the event survives");
        assert_eq!(stream.components.len(), 1);
        assert_eq!(
            stream.components[0].walk().len(),
            2,
            "VCALENDAR and its VEVENT"
        );
    }

    #[test]
    fn icalendar_loses_the_stream_when_a_line_outside_a_component_is_garbage() {
        let raw = "GARBAGE\nBEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a@t\nEND:VEVENT\nEND:VCALENDAR\n";
        assert_eq!(read_calendar_stream(raw), Err(LineError::UnparseableLine));
        // Outside a component both readers lose it: vobject raises there too, "At line 1:
        // Failed to parse line: GARBAGE". The divergence is inside a component only, and the
        // test above pins that half.
        assert_eq!(read_stream(raw), Err(LineError::UnparseableLine));
    }

    #[test]
    fn icalendar_loses_the_stream_when_a_property_has_no_parent_component() {
        let raw = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a@t\nEND:VEVENT\nEND:VCALENDAR\nX-FOO:bar\n";
        assert_eq!(read_calendar_stream(raw), Err(LineError::NoParent));
    }

    #[test]
    fn icalendar_closes_an_open_component_on_any_end_but_vobject_does_not() {
        let raw = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a@t\nEND:VTODO\nEND:VCALENDAR\n";
        let closed = read_calendar_stream(raw).expect("the END closes the VEVENT anyway");
        assert_eq!(closed.components[0].children[0].name, "VEVENT");
        assert_eq!(read_stream(raw), Err(LineError::StrayEnd));
    }

    #[test]
    fn a_stray_end_costs_both_readers() {
        let raw = "BEGIN:VCALENDAR\nEND:VEVENT\nEND:VCALENDAR\n";
        assert_eq!(read_calendar_stream(raw), Err(LineError::StrayEnd));
        assert_eq!(read_stream(raw), Err(LineError::StrayEnd));
    }

    #[test]
    fn icalendar_wants_exactly_one_component_at_the_top() {
        let one = "BEGIN:VEVENT\nUID:a@t\nEND:VEVENT\n";
        assert_eq!(
            read_calendar_stream(one)
                .expect("a bare VEVENT is one component")
                .components[0]
                .name,
            "VEVENT"
        );

        let two = format!("{one}{one}");
        assert_eq!(
            read_calendar_stream(&two),
            Err(LineError::MultipleComponents)
        );
        assert_eq!(read_calendar_stream(""), Err(LineError::Empty));
        assert_eq!(
            read_calendar_stream("BEGIN:VCALENDAR\nUID:a@t\n"),
            Err(LineError::Unterminated)
        );

        assert_eq!(
            read_stream(&two)
                .expect("vobject takes the first and ignores the rest")
                .components
                .len(),
            2
        );
    }
}
