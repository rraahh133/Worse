//! The default pets, one for each kind of agent, as rows of the page.

use slint::{Model, VecModel};

use super::shelf::Pet;
use super::wear::{Worn, WHO};
use crate::ui::DefaultPet;

/// `before`: the rows shown now; their pictures are used again.
pub(super) fn rows(before: &VecModel<DefaultPet>, worn: &Worn, pets: &[Pet]) -> Vec<DefaultPet> {
    let name = |id: &String| {
        let pet = pets.iter().find(|p| p.id == *id);
        pet.map_or(id, |p| &p.display_name).as_str().into()
    };
    WHO.iter()
        .enumerate()
        .map(|(i, (who, kind))| DefaultPet {
            who: (*who).into(),
            face: before
                .row_data(i)
                .map_or_else(|| crate::crew::portrait(*kind), |row| row.face),
            gone: worn.gone.contains(*who),
            instead: worn.pets.get(*who).map(name).unwrap_or_default(),
        })
        .collect()
}
