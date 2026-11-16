//! Presentation-only carried form state for language and theme switches.
//!
//! The state is a typed allowlist over a submitted urlencoded form. It never edits,
//! saves or publishes a business draft, and it never retains credentials or secrets.

/// Form fields that may be re-rendered after a preference change.
const CARRIED_FIELDS: &[&str] = &[
    "value",
    "formats",
    "change",
    "expected_head",
    "revision",
    "revision_id",
    "preview_id",
    "approval_id",
    "reschedules_publication_id",
    "urgent",
    "local_date",
    "local_time",
    "time_zone",
    "scheduled_local",
    "zone",
    "viewport",
    "actor",
    "action",
    "subject",
    "from",
    "until",
    "limit",
];

const MAX_CARRIED_PAIRS: usize = 64;
const MAX_CARRIED_VALUE_BYTES: usize = 8 * 1024;

/// Safe raw form values preserved across a presentation preference change.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct CarriedFormState {
    pairs: Vec<(&'static str, String)>,
}

impl std::fmt::Debug for CarriedFormState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CarriedFormState")
            .field("fields", &self.pairs.len())
            .finish()
    }
}

impl CarriedFormState {
    /// Extract only allowlisted fields from an urlencoded form body.
    ///
    /// Values keep their raw whitespace; an empty value stays distinct from an absent
    /// field. Unknown, secret, credential and malformed fields are dropped.
    #[must_use]
    pub fn from_form_body(body: &[u8]) -> Self {
        let Ok(raw) = std::str::from_utf8(body) else {
            return Self::default();
        };
        let mut pairs = Vec::new();
        for pair in raw.split('&') {
            if pairs.len() >= MAX_CARRIED_PAIRS {
                break;
            }
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let Some(name) = decode(key).and_then(|key| {
                CARRIED_FIELDS
                    .iter()
                    .copied()
                    .find(|allowed| *allowed == key)
            }) else {
                continue;
            };
            let Some(value) = decode(value) else {
                continue;
            };
            if value.len() > MAX_CARRIED_VALUE_BYTES {
                continue;
            }
            pairs.push((name, value));
        }
        Self { pairs }
    }

    /// First submitted value for an allowlisted field.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        self.pairs
            .iter()
            .find(|(field, _)| *field == name)
            .map(|(_, value)| value.as_str())
    }

    /// Every submitted value for an allowlisted field, in submission order.
    #[must_use]
    pub fn all(&self, name: &str) -> Vec<&str> {
        self.pairs
            .iter()
            .filter(|(field, _)| *field == name)
            .map(|(_, value)| value.as_str())
            .collect()
    }

    /// Carried `(field, value)` pairs in submission order.
    pub fn fields(&self) -> impl Iterator<Item = (&str, &str)> {
        self.pairs
            .iter()
            .map(|(field, value)| (*field, value.as_str()))
    }
}

fn decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut idx = 0;
    while idx < bytes.len() {
        match bytes[idx] {
            b'+' => {
                out.push(b' ');
                idx += 1;
            }
            b'%' => {
                let decoded = bytes
                    .get(idx + 1)
                    .copied()
                    .and_then(hex)
                    .zip(bytes.get(idx + 2).copied().and_then(hex));
                if let Some((hi, lo)) = decoded {
                    out.push((hi << 4) | lo);
                    idx += 3;
                } else {
                    out.push(b'%');
                    idx += 1;
                }
            }
            byte => {
                out.push(byte);
                idx += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

const fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}
