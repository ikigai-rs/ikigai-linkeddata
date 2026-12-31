//! How many bytes the entities of an RDF/XML document come to once each reference to one is
//! written out, bounded before the parse. An entity is declared in the DOCTYPE and may refer to
//! those before it, so its text is not its size.

use ikigai_core::{Error, Result};
use std::collections::HashMap;

/// What one entity stands for, taking every declaration of its name together.
#[derive(Clone, Copy, Default)]
struct Entity {
    bytes: usize,
    /// Whether its text, references written out, may have a `&`, and a `;`: with both it may
    /// spell one more reference, which an attribute's reader writes out as well.
    ampersand: bool,
    semicolon: bool,
}

/// Refuse RDF/XML whose entities, each reference written out, come to more than `max` bytes. A
/// declaration is read wherever it is written, a comment too, and a name declared twice is the
/// longer of the two, so this counts too much rather than too little. One pass, no recursion.
pub(crate) fn check_entities(text: &str, max: usize, arg: &str) -> Result<()> {
    let mut entities: HashMap<&str, Entity> = HashMap::new();
    let mut total = 0usize;
    for declaration in text.split("<!ENTITY").skip(1) {
        let Some((name, value)) = declared(declaration) else {
            continue;
        };
        let entity = written_out(value, &entities);
        total = total.saturating_add(entity.bytes);
        if total > max || (entity.ampersand && entity.semicolon) {
            return Err(too_much(max, arg));
        }
        let known = entities.entry(name).or_default();
        known.bytes = known.bytes.max(entity.bytes);
        known.ampersand |= entity.ampersand;
        known.semicolon |= entity.semicolon;
    }
    if !entities.is_empty() && total.saturating_add(written_out(text, &entities).bytes) > max {
        return Err(too_much(max, arg));
    }
    Ok(())
}

/// The name and the quoted value after `<!ENTITY`, as oxrdfxml reads them.
fn declared(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_start();
    let text = text.strip_prefix('%').unwrap_or(text).trim_start();
    let (name, rest) = text.split_once(|c: char| c.is_ascii_whitespace())?;
    let rest = rest.trim_start();
    let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let (value, _) = rest[1..].split_once(quote)?;
    Some((name, value))
}

/// What `text` comes to with its references written out once.
fn written_out(text: &str, entities: &HashMap<&str, Entity>) -> Entity {
    let mut parts = text.split('&');
    let first = parts.next().unwrap_or("");
    let mut all = Entity {
        bytes: text.len(),
        ampersand: false,
        semicolon: first.contains(';'),
    };
    for part in parts {
        let Some((name, rest)) = part.split_once(';') else {
            continue;
        };
        all.semicolon |= rest.contains(';');
        if name == "amp" {
            all.ampersand = true;
        } else if let Some(number) = name.strip_prefix('#') {
            let code = match number.strip_prefix('x') {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => number.parse(),
            };
            all.ampersand |= code == Ok(u32::from('&'));
            all.semicolon |= code == Ok(u32::from(';'));
        } else if let Some(entity) = entities.get(name) {
            all.bytes = all.bytes.saturating_add(entity.bytes);
            all.ampersand |= entity.ampersand;
            all.semicolon |= entity.semicolon;
        }
    }
    all
}

fn too_much(max: usize, arg: &str) -> Error {
    Error::OverBudget {
        detail: format!(
            "the entities of `{arg}` may come to more than {max} bytes once every reference to \
             one is written out, the most allowed here. Shorten the entities its DOCTYPE \
             declares and keep `&amp;` and `;` out of them, or write the names out"
        ),
    }
}
