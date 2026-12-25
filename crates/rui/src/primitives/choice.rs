use std::collections::HashSet;
/// An option's ID, not its label or index, identifies the same item after reordering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub disabled: bool,
}

impl Choice {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            disabled: false,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

pub fn validate_choices(label: &str, items: &[Choice]) -> Result<(), String> {
    let mut keys = HashSet::with_capacity(items.len());
    for item in items {
        if !keys.insert(&item.id) {
            return Err(format!("Rui: duplicate choice ID {:?} in {label}", item.id));
        }
    }
    Ok(())
}

pub fn next_enabled(items: &[Choice], start: usize, forward: bool) -> Option<usize> {
    let len = items.len();
    if start >= len {
        return None;
    }
    (1..=len)
        .map(|step| (start + if forward { step } else { len - step }) % len)
        .find(|&index| !items[index].disabled)
}

/// Controlled selection requests. Toggle never selects a disabled or unknown
/// entry; single selection does not emit when re-activating the chosen item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    Single(Option<String>),
    Multiple(std::collections::BTreeSet<String>),
}

impl Selection {
    pub fn contains(&self, id: &str) -> bool {
        match self {
            Self::Single(selected) => selected.as_deref() == Some(id),
            Self::Multiple(ids) => ids.contains(id),
        }
    }

    pub fn toggle(&self, items: &[Choice], id: &str) -> Option<Self> {
        let mut matches = items.iter().filter(|item| item.id == id);
        if matches.next()?.disabled || matches.next().is_some() {
            return None;
        }
        match self {
            Self::Single(_) if self.contains(id) => None,
            Self::Single(_) => Some(Self::Single(Some(id.to_owned()))),
            Self::Multiple(ids) => {
                let mut next = ids.clone();
                if !next.remove(id) {
                    next.insert(id.to_owned());
                }
                Some(Self::Multiple(next))
            }
        }
    }
}

impl Selection {
    /// Inclusive range in current display order. The caller owns the anchor
    /// and decides whether a rejected request changes its keyboard cursor.
    pub fn range(
        &self,
        items: &[Choice],
        anchor: &str,
        target: &str,
        additive: bool,
    ) -> Option<Self> {
        let Self::Multiple(old) = self else {
            return None;
        };
        validate_choices("range", items).ok()?;
        let locate = |key: &str| items.iter().position(|c| c.id == key && !c.disabled);
        let (a, b) = (locate(anchor)?, locate(target)?);
        let mut next = if additive {
            old.clone()
        } else {
            Default::default()
        };
        next.extend(
            items[a.min(b)..=a.max(b)]
                .iter()
                .filter(|c| !c.disabled)
                .map(|c| c.id.clone()),
        );
        (&next != old).then_some(Self::Multiple(next))
    }
}
