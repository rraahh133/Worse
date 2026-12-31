//! Who wears which pet: the setting as text, and the crew that follows it.

use std::collections::{BTreeMap, BTreeSet};

use super::{catalog, run, save, shelf, show, with};
use crate::crew::{self, dress, Kind};

/// By character: "claude" | "codex" | "antigravity" | "other".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Worn {
    /// The pet it wears.
    pub pets: BTreeMap<String, String>,
    /// Those whose default pet is removed.
    pub gone: BTreeSet<String>,
}

pub(super) const WHO: [(&str, Kind); 4] = [
    ("claude", Kind::Claude),
    ("codex", Kind::Codex),
    ("antigravity", Kind::Antigravity),
    ("other", Kind::Other),
];

fn read(value: &str) -> Worn {
    let known = |who: &str| WHO.iter().any(|w| w.0 == who);
    let mut worn = Worn::default();
    for part in value.split(';') {
        if let Some(who) = part.strip_prefix('-').filter(|who| known(who)) {
            worn.gone.insert(who.to_owned());
        } else if let Some((who, pet)) = part.split_once('=') {
            if known(who) && catalog::good_id(pet) {
                worn.pets.insert(who.to_owned(), pet.to_owned());
            }
        }
    }
    worn
}

fn write(worn: &Worn) -> String {
    let pets = worn.pets.iter().map(|(who, pet)| format!("{who}={pet}"));
    let gone = worn.gone.iter().map(|who| format!("-{who}"));
    pets.chain(gone).collect::<Vec<_>>().join(";")
}

/// The setting as it is now: characters whose pet changed are dressed anew.
pub(crate) fn worn(value: &str) {
    let now = read(value);
    let Some((before, folder)) = with(|s| {
        let before = std::mem::replace(&mut s.worn, now.clone());
        (before, s.shelf.clone())
    }) else {
        return;
    };
    if before == now {
        return;
    }
    for (who, kind) in WHO {
        crew::keep(kind, !now.gone.contains(who));
        if before.pets.get(who) == now.pets.get(who) {
            continue;
        }
        let Some(pet) = now.pets.get(who).cloned() else {
            dress(kind, None);
            continue;
        };
        let folder = folder.clone();
        run(
            move || (shelf::outfit(&folder, &pet).ok(), pet),
            move |(outfit, pet)| {
                let still = with(|s| s.worn.pets.get(who) == Some(&pet)).unwrap_or(false);
                if still {
                    dress(kind, outfit);
                    crate::bridge::refresh_crew();
                }
            },
        );
    }
    crate::bridge::refresh_crew();
    show();
}

fn change(edit: impl FnOnce(&mut Worn)) {
    let Some(mut worn) = with(|s| s.worn.clone()) else {
        return;
    };
    let before = write(&worn);
    edit(&mut worn);
    let now = write(&worn);
    if now != before {
        save(&now);
    }
}

/// Puts the pet on this character, or takes it off when it wears it already.
pub(super) fn toggle(pet: &str, who: &str) {
    change(|worn| {
        if worn.pets.get(who).is_some_and(|p| p == pet) {
            worn.pets.remove(who);
        } else {
            worn.pets.insert(who.to_owned(), pet.to_owned());
        }
    });
}

/// Nobody wears this pet any more.
pub(super) fn drop(pet: &str) {
    change(|worn| worn.pets.retain(|_, p| p != pet));
}

/// Removes the default pet of this character, or takes it back.
pub(super) fn keep(who: &str, keep: bool) {
    change(|worn| {
        if keep {
            worn.gone.remove(who);
        } else {
            worn.gone.insert(who.to_owned());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{read, write, Worn};

    #[test]
    fn the_setting_reads_back_and_drops_what_it_does_not_know() {
        let worn = read("codex=blue-cat;claude=otter;nobody=otter;other=../x;;antigravity");
        assert_eq!(write(&worn), "claude=otter;codex=blue-cat");
        assert_eq!(read(""), Worn::default());
        let gone = read("-other;claude=otter;-nobody;-claude");
        assert_eq!(write(&gone), "claude=otter;-claude;-other");
    }
}
