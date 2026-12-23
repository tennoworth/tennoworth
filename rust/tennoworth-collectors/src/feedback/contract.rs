//! What a report may contain, as docs/feedback-inbox.md states it.

use base64::Engine as _;
use serde::Deserialize;

pub const CONTRACT_VERSION: u32 = 1;
/// GitHub's own limit on an issue body, so a report can still become an issue.
pub const MAX_TEXT_BYTES: usize = 64 * 1024;
/// Enough for a readable picture of the app window; the client shrinks more.
pub const MAX_PICTURE_BYTES: usize = 3 * 512 * 1024;
const MAX_PICTURE_SIDE: u32 = 8192;
const MAX_LABEL_CHARS: usize = 64;
const MAX_SLUG_BYTES: usize = 96;

#[derive(Debug, PartialEq, Eq)]
pub struct Invalid(pub &'static str);

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Wrong,
    Broke,
    Confusing,
    Idea,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Wrong, Kind::Broke, Kind::Confusing, Kind::Idea];

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Wrong => "wrong",
            Kind::Broke => "broke",
            Kind::Confusing => "confusing",
            Kind::Idea => "idea",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }

    /// The words the player picked from.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Wrong => "wrong number",
            Kind::Broke => "something broke",
            Kind::Confusing => "confusing",
            Kind::Idea => "idea",
        }
    }
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Surface {
    Desktop,
    Website,
}

impl Surface {
    pub fn as_str(self) -> &'static str {
        match self {
            Surface::Desktop => "desktop",
            Surface::Website => "website",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub v: u32,
    /// Random, made once per report: sending it again replaces the report.
    #[serde(rename = "ref")]
    pub reference: String,
    pub kind: Kind,
    pub surface: Surface,
    pub version: String,
    #[serde(default)]
    pub os: Option<String>,
    /// The warframe.market id of the item the report is about.
    #[serde(default)]
    pub item: Option<String>,
    pub text: String,
    /// A Discord name, only when the player wants a reply.
    #[serde(default)]
    pub contact: Option<String>,
    /// A base64 PNG.
    #[serde(default)]
    pub picture: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidReport {
    pub reference: String,
    pub kind: Kind,
    pub surface: &'static str,
    pub version: String,
    pub os: Option<String>,
    pub item: Option<String>,
    pub text: String,
    pub contact: Option<String>,
    pub picture: Option<Vec<u8>>,
}

pub fn validate(report: Report) -> Result<ValidReport, Invalid> {
    if report.v != CONTRACT_VERSION {
        return Err(Invalid("version"));
    }
    if report.reference.len() != 64
        || !report
            .reference
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err(Invalid("ref"));
    }
    Ok(ValidReport {
        reference: report.reference,
        kind: report.kind,
        surface: report.surface.as_str(),
        version: label(&report.version)?.ok_or(Invalid("app version"))?,
        os: optional_label(report.os)?,
        item: report.item.map(slug).transpose()?,
        text: text(&report.text)?,
        contact: optional_label(report.contact)?,
        picture: report.picture.as_deref().map(picture).transpose()?,
    })
}

pub fn text(raw: &str) -> Result<String, Invalid> {
    if raw.len() > MAX_TEXT_BYTES {
        return Err(Invalid("text length"));
    }
    let cleaned: String = raw
        .chars()
        .filter(|c| matches!(c, '\n' | '\t') || !unprintable(*c))
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        return Err(Invalid("text"));
    }
    Ok(cleaned.to_string())
}

/// One short line; `None` when nothing readable is left.
pub fn label(raw: &str) -> Result<Option<String>, Invalid> {
    if raw.chars().count() > MAX_LABEL_CHARS {
        return Err(Invalid("label length"));
    }
    let cleaned: String = raw.chars().filter(|c| !unprintable(*c)).collect();
    let cleaned = cleaned.trim();
    Ok((!cleaned.is_empty()).then(|| cleaned.to_string()))
}

fn optional_label(raw: Option<String>) -> Result<Option<String>, Invalid> {
    raw.map_or(Ok(None), |raw| label(&raw))
}

pub fn slug(raw: String) -> Result<String, Invalid> {
    let ok = (1..=MAX_SLUG_BYTES).contains(&raw.len())
        && raw
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_');
    if ok {
        Ok(raw)
    } else {
        Err(Invalid("item"))
    }
}

fn unprintable(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}' | '\u{061c}'
        )
}

fn picture(raw: &str) -> Result<Vec<u8>, Invalid> {
    if raw.len() > MAX_PICTURE_BYTES.div_ceil(3) * 4 {
        return Err(Invalid("picture size"));
    }
    let png = base64::engine::general_purpose::STANDARD
        .decode(raw)
        .map_err(|_| Invalid("picture"))?;
    if is_png(&png) {
        Ok(png)
    } else {
        Err(Invalid("picture"))
    }
}

fn is_png(png: &[u8]) -> bool {
    const START: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR";
    const END: &[u8] = b"\x00\x00\x00\x00IEND\xaeB`\x82";
    let side = |at: usize| {
        png.get(at..at + 4)
            .and_then(|bytes| bytes.try_into().ok())
            .map_or(0, u32::from_be_bytes)
    };
    png.starts_with(START)
        && png.ends_with(END)
        && [16, 20]
            .into_iter()
            .all(|at| (1..=MAX_PICTURE_SIDE).contains(&side(at)))
}
