use kernel::error::{DomainError, ErrorCode};

use crate::ports::PhoneNumber;

/// Normalises Iranian mobile input from a human-facing form.
///
/// # Errors
/// Rejects invalid lengths, prefixes, digits and embedded characters.
pub fn normalize_phone(input: &str) -> Result<PhoneNumber, DomainError> {
    let invalid = || DomainError::validation(ErrorCode::InvalidValue);
    // The longest accepted value occupies 25 bytes (12 Persian digits and '+').
    if input.len() > 25 {
        return Err(invalid());
    }
    let ascii = input
        .chars()
        .map(|character| match character {
            '0'..='9' | '+' => Ok(character),
            '۰'..='۹' => {
                char::from_u32('0' as u32 + character as u32 - '۰' as u32).ok_or_else(invalid)
            }
            _ => Err(invalid()),
        })
        .collect::<Result<String, _>>()?;
    if let Some(national) = ascii.strip_prefix('0') {
        PhoneNumber::from_canonical(&format!("+98{national}"))
    } else {
        PhoneNumber::from_canonical(&ascii)
    }
}
