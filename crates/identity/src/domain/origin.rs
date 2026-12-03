//! Closed vocabulary for an identity handoff. No variant can carry a URL or authority.

use kernel::error::{DomainError, ErrorCode};
use time::OffsetDateTime;

use crate::ports::{BindingDigest, OperationKey, OriginClaims, OriginDisposition};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ItemRef([u8; 16]);

impl ItemRef {
    #[must_use]
    pub const fn new(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

impl std::fmt::Debug for ItemRef {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ItemRef([redacted])")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountSection {
    Account,
    Preferences,
    Privacy,
    Phone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TryOnTarget {
    ExistingPhoto(ItemRef),
    PendingPhoto(ItemRef),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SavedItem {
    Model(ItemRef),
    Style(ItemRef),
    Assembly(ItemRef),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PriorSelection {
    SafeExit,
    Account(AccountSection),
    TryOn {
        style: ItemRef,
        garment: ItemRef,
        target: TryOnTarget,
    },
    Garment(ItemRef),
    Photo(ItemRef),
    Saved(SavedItem),
    Lobby(Option<ItemRef>),
    Sample(ItemRef),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intent {
    Account(AccountSection),
    TryOn {
        style: ItemRef,
        garment: ItemRef,
        target: TryOnTarget,
        paid: bool,
    },
    SetAside(ItemRef),
    PermanentPhoto(ItemRef),
    Saved(SavedItem),
    Ring {
        model: ItemRef,
        styles: Vec<ItemRef>,
    },
    Sample {
        sample: ItemRef,
        assembly: ItemRef,
        styles: Vec<ItemRef>,
        images: Vec<ItemRef>,
    },
    CreateProject,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Navigate,
    Review,
    SaveOnce,
    RequirePhotoConsent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    previous: PriorSelection,
    intent: Intent,
}

impl Origin {
    #[must_use]
    pub const fn new(previous: PriorSelection, intent: Intent) -> Self {
        Self { previous, intent }
    }

    #[must_use]
    pub const fn cancel(&self) -> &PriorSelection {
        &self.previous
    }

    #[must_use]
    pub const fn intent(&self) -> &Intent {
        &self.intent
    }

    #[must_use]
    pub const fn resume(&self) -> (&Intent, Effect) {
        let effect = match self.intent {
            Intent::Account(_) | Intent::Saved(_) => Effect::Navigate,
            Intent::SetAside(_) => Effect::SaveOnce,
            Intent::PermanentPhoto(_) => Effect::RequirePhotoConsent,
            Intent::TryOn { .. }
            | Intent::Ring { .. }
            | Intent::Sample { .. }
            | Intent::CreateProject => Effect::Review,
        };
        (&self.intent, effect)
    }

    /// Versioned internal storage format, never sent to the browser.
    ///
    /// # Errors
    /// Refuses a list exceeding the encoding limit.
    pub fn encode(&self) -> Result<Vec<u8>, DomainError> {
        let mut output = vec![1];
        self.previous.encode(&mut output);
        self.intent.encode(&mut output)?;
        Ok(output)
    }

    /// # Errors
    /// Refuses unknown versions, tags, or noncanonical/truncated data.
    pub fn decode(mut input: &[u8]) -> Result<Self, DomainError> {
        if byte(&mut input)? != 1 {
            return Err(invalid());
        }
        let previous = PriorSelection::decode(&mut input)?;
        let intent = Intent::decode(&mut input)?;
        if !input.is_empty() {
            return Err(invalid());
        }
        Ok(Self::new(previous, intent))
    }
}

pub struct OriginGuard;

impl OriginGuard {
    /// Validate claims authenticated by the crypto port against server-owned flow state.
    ///
    /// # Errors
    /// Refuses invalid, expired, mismatched or already taken references.
    pub fn fresh(
        claims: Option<OriginClaims>,
        origin: OperationKey,
        browser_and_flow: BindingDigest,
        disposition: Option<OriginDisposition>,
        now: OffsetDateTime,
    ) -> Result<OriginClaims, DomainError> {
        claims
            .filter(|claims| {
                claims.origin == origin
                    && claims.browser == browser_and_flow
                    && now < claims.expires_at
                    && disposition.is_none()
            })
            .ok_or_else(|| DomainError::unauthorised(ErrorCode::AuthenticationRequired))
    }
}

impl PriorSelection {
    fn encode(&self, output: &mut Vec<u8>) {
        match *self {
            Self::SafeExit => output.push(0),
            Self::Account(section) => output.extend([1, section.tag()]),
            Self::TryOn {
                style,
                garment,
                target,
            } => {
                output.push(2);
                encode_try_on(output, style, garment, target);
            }
            Self::Garment(item) => tagged_item(output, 3, item),
            Self::Photo(item) => tagged_item(output, 4, item),
            Self::Saved(item) => {
                output.push(5);
                item.encode(output);
            }
            Self::Lobby(None) => output.push(6),
            Self::Lobby(Some(model)) => tagged_item(output, 7, model),
            Self::Sample(item) => tagged_item(output, 8, item),
        }
    }

    fn decode(input: &mut &[u8]) -> Result<Self, DomainError> {
        Ok(match byte(input)? {
            0 => Self::SafeExit,
            1 => Self::Account(AccountSection::decode(input)?),
            2 => {
                let (style, garment, target) = decode_try_on(input)?;
                Self::TryOn {
                    style,
                    garment,
                    target,
                }
            }
            3 => Self::Garment(item(input)?),
            4 => Self::Photo(item(input)?),
            5 => Self::Saved(SavedItem::decode(input)?),
            6 => Self::Lobby(None),
            7 => Self::Lobby(Some(item(input)?)),
            8 => Self::Sample(item(input)?),
            _ => return Err(invalid()),
        })
    }
}

impl Intent {
    fn encode(&self, output: &mut Vec<u8>) -> Result<(), DomainError> {
        match self {
            Self::Account(section) => output.extend([0, section.tag()]),
            Self::TryOn {
                style,
                garment,
                target,
                paid,
            } => {
                output.extend([1, u8::from(*paid)]);
                encode_try_on(output, *style, *garment, *target);
            }
            Self::SetAside(item) => tagged_item(output, 2, *item),
            Self::PermanentPhoto(item) => tagged_item(output, 3, *item),
            Self::Saved(item) => {
                output.push(4);
                item.encode(output);
            }
            Self::Ring { model, styles } => {
                tagged_item(output, 5, *model);
                encode_items(output, styles)?;
            }
            Self::Sample {
                sample,
                assembly,
                styles,
                images,
            } => {
                tagged_item(output, 6, *sample);
                output.extend(assembly.0);
                encode_items(output, styles)?;
                encode_items(output, images)?;
            }
            Self::CreateProject => output.push(7),
        }
        Ok(())
    }

    fn decode(input: &mut &[u8]) -> Result<Self, DomainError> {
        Ok(match byte(input)? {
            0 => Self::Account(AccountSection::decode(input)?),
            1 => {
                let paid = match byte(input)? {
                    0 => false,
                    1 => true,
                    _ => return Err(invalid()),
                };
                let (style, garment, target) = decode_try_on(input)?;
                Self::TryOn {
                    style,
                    garment,
                    target,
                    paid,
                }
            }
            2 => Self::SetAside(item(input)?),
            3 => Self::PermanentPhoto(item(input)?),
            4 => Self::Saved(SavedItem::decode(input)?),
            5 => Self::Ring {
                model: item(input)?,
                styles: items(input)?,
            },
            6 => Self::Sample {
                sample: item(input)?,
                assembly: item(input)?,
                styles: items(input)?,
                images: items(input)?,
            },
            7 => Self::CreateProject,
            _ => return Err(invalid()),
        })
    }
}

impl AccountSection {
    const fn tag(self) -> u8 {
        match self {
            Self::Account => 0,
            Self::Preferences => 1,
            Self::Privacy => 2,
            Self::Phone => 3,
        }
    }

    fn decode(input: &mut &[u8]) -> Result<Self, DomainError> {
        match byte(input)? {
            0 => Ok(Self::Account),
            1 => Ok(Self::Preferences),
            2 => Ok(Self::Privacy),
            3 => Ok(Self::Phone),
            _ => Err(invalid()),
        }
    }
}

impl SavedItem {
    fn encode(self, output: &mut Vec<u8>) {
        match self {
            Self::Model(id) => tagged_item(output, 0, id),
            Self::Style(id) => tagged_item(output, 1, id),
            Self::Assembly(id) => tagged_item(output, 2, id),
        }
    }

    fn decode(input: &mut &[u8]) -> Result<Self, DomainError> {
        match byte(input)? {
            0 => item(input).map(Self::Model),
            1 => item(input).map(Self::Style),
            2 => item(input).map(Self::Assembly),
            _ => Err(invalid()),
        }
    }
}

fn encode_try_on(output: &mut Vec<u8>, style: ItemRef, garment: ItemRef, target: TryOnTarget) {
    output.extend(style.0);
    output.extend(garment.0);
    match target {
        TryOnTarget::ExistingPhoto(photo) => tagged_item(output, 0, photo),
        TryOnTarget::PendingPhoto(photo) => tagged_item(output, 1, photo),
    }
}

fn decode_try_on(input: &mut &[u8]) -> Result<(ItemRef, ItemRef, TryOnTarget), DomainError> {
    let style = item(input)?;
    let garment = item(input)?;
    let target = match byte(input)? {
        0 => TryOnTarget::ExistingPhoto(item(input)?),
        1 => TryOnTarget::PendingPhoto(item(input)?),
        _ => return Err(invalid()),
    };
    Ok((style, garment, target))
}

fn tagged_item(output: &mut Vec<u8>, tag: u8, item: ItemRef) {
    output.push(tag);
    output.extend(item.0);
}

fn encode_items(output: &mut Vec<u8>, list: &[ItemRef]) -> Result<(), DomainError> {
    output.push(u8::try_from(list.len()).map_err(|_| invalid())?);
    for id in list {
        output.extend(id.0);
    }
    Ok(())
}

fn items(input: &mut &[u8]) -> Result<Vec<ItemRef>, DomainError> {
    let count = byte(input)?;
    (0..count).map(|_| item(input)).collect()
}

fn item(input: &mut &[u8]) -> Result<ItemRef, DomainError> {
    take(input).map(ItemRef::new)
}
fn byte(input: &mut &[u8]) -> Result<u8, DomainError> {
    take(input).map(|[byte]| byte)
}

fn take<const SIZE: usize>(input: &mut &[u8]) -> Result<[u8; SIZE], DomainError> {
    let (value, rest) = input.split_first_chunk::<SIZE>().ok_or_else(invalid)?;
    *input = rest;
    Ok(*value)
}

fn invalid() -> DomainError {
    DomainError::validation(ErrorCode::InvalidValue)
}
