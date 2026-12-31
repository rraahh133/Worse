//! The pets on this computer: `<HARNESS_HOME>/pets/<id>/` with `pet.json` and `spritesheet.webp`, the same two files
//! Codex uses. A sheet is 8 columns of 192x208 cells and 9 rows, or 11 in the second version.

use std::path::{Path, PathBuf};

use image::{ImageFormat, ImageReader, Limits, RgbaImage};
use serde::{Deserialize, Serialize};

use super::catalog::{good_id, Offer};
use crate::crew::Outfit;

pub(super) const CELL: (u32, u32) = (192, 208);
pub(super) const WIDTH: u32 = 1536;
pub(super) const HEIGHTS: [u32; 2] = [1872, 2288];
const SHEET: &str = "spritesheet.webp";
const CARD: &str = "pet.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Pet {
    pub id: String,
    pub display_name: String,
    #[serde(default)]
    pub owner_name: String,
}

/// Decodes a WebP picture that is at most `w` by `h`.
pub(super) fn decode(bytes: &[u8], w: u32, h: u32) -> Result<RgbaImage, String> {
    let mut reader = ImageReader::with_format(std::io::Cursor::new(bytes), ImageFormat::WebP);
    let mut limits = Limits::default();
    limits.max_image_width = Some(w);
    limits.max_image_height = Some(h);
    limits.max_alloc = Some(64 << 20);
    reader.limits(limits);
    let picture = reader.decode();
    Ok(picture
        .map_err(|_| "This picture cannot be read.".to_owned())?
        .into_rgba8())
}

fn sheet(bytes: &[u8]) -> Result<RgbaImage, String> {
    let sheet = decode(bytes, WIDTH, HEIGHTS[1])?;
    if sheet.width() != WIDTH || !HEIGHTS.contains(&sheet.height()) {
        return Err("This pet has a picture of another size than a pet should have.".to_owned());
    }
    Ok(sheet)
}

fn place(shelf: &Path, id: &str) -> Result<PathBuf, String> {
    if good_id(id) {
        Ok(shelf.join(id))
    } else {
        Err("This pet has a name that cannot be used.".to_owned())
    }
}

/// Puts a pet on the shelf; its sheet is checked first, and the card comes last, so half a pet is never listed.
pub(super) fn add(shelf: &Path, offer: &Offer, bytes: &[u8]) -> Result<(), String> {
    let dir = place(shelf, &offer.id)?;
    sheet(bytes)?;
    let pet = Pet {
        id: offer.id.clone(),
        display_name: offer.display_name.clone(),
        owner_name: offer.owner_name.clone(),
    };
    let card = serde_json::to_vec_pretty(&pet).map_err(|e| e.to_string())?;
    let failed = |e: std::io::Error| format!("The pet could not be saved: {e}");
    std::fs::create_dir_all(&dir).map_err(failed)?;
    std::fs::write(dir.join(SHEET), bytes).map_err(failed)?;
    std::fs::write(dir.join(CARD), card).map_err(failed)
}

/// Takes away the two files of a pet, and its folder when nothing else is in it.
pub(super) fn remove(shelf: &Path, id: &str) -> Result<(), String> {
    let dir = place(shelf, id)?;
    for file in [CARD, SHEET] {
        match std::fs::remove_file(dir.join(file)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("The pet could not be removed: {e}"));
            }
            _ => {}
        }
    }
    let _ = std::fs::remove_dir(dir);
    Ok(())
}

/// By name.
pub(super) fn all(shelf: &Path) -> Vec<Pet> {
    let Ok(folders) = std::fs::read_dir(shelf) else {
        return Vec::new();
    };
    let mut pets: Vec<Pet> = folders
        .flatten()
        .filter_map(|folder| {
            let id = folder.file_name().into_string().ok()?;
            let card = std::fs::read(folder.path().join(CARD)).ok()?;
            let mut pet: Pet = serde_json::from_slice(&card).ok()?;
            if !good_id(&id) || !folder.path().join(SHEET).is_file() {
                return None;
            }
            pet.id = id;
            Some(pet)
        })
        .collect();
    pets.sort_by_key(|p| (p.display_name.to_lowercase(), p.id.clone()));
    pets
}

/// What a character needs to look like this pet.
pub(super) fn outfit(shelf: &Path, id: &str) -> Result<Outfit, String> {
    let bytes = std::fs::read(place(shelf, id)?.join(SHEET)).map_err(|e| e.to_string())?;
    Outfit::cut(&sheet(&bytes)?, CELL).ok_or_else(|| "The picture of this pet is empty.".to_owned())
}

/// Its first picture, for the page.
pub(super) fn portrait(shelf: &Path, id: &str) -> Option<RgbaImage> {
    let bytes = std::fs::read(place(shelf, id).ok()?.join(SHEET)).ok()?;
    let sheet = sheet(&bytes).ok()?;
    Some(image::imageops::crop_imm(&sheet, 0, 0, CELL.0, CELL.1).to_image())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{add, all, outfit, portrait, remove, Offer};
    use crate::pets::demo;

    fn folder() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("harness-pets-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn a_pet_goes_on_the_shelf_and_off_again() {
        let shelf = folder();
        let offer = &demo::listing(&super::super::catalog::Ask::default()).pets[0];
        let bytes = demo::sheet(offer).unwrap();
        add(&shelf, offer, &bytes).unwrap();
        let pets = all(&shelf);
        assert_eq!(pets.len(), 1);
        assert_eq!(pets[0].display_name, offer.display_name);
        assert!(outfit(&shelf, &offer.id).is_ok());
        assert_eq!(portrait(&shelf, &offer.id).unwrap().width(), 192);
        remove(&shelf, &offer.id).unwrap();
        assert_eq!(all(&shelf), Vec::new());
        assert!(!shelf.join(&offer.id).exists());
        let _ = std::fs::remove_dir_all(shelf);
    }

    #[test]
    fn a_wrong_picture_or_name_is_refused() {
        let shelf = folder();
        let mut offer = Offer {
            id: "small".into(),
            ..Offer::default()
        };
        let mut small = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(192, 208)
            .write_to(&mut small, image::ImageFormat::WebP)
            .unwrap();
        assert!(add(&shelf, &offer, small.get_ref()).is_err());
        assert!(add(&shelf, &offer, b"no picture").is_err());
        offer.id = "../up".into();
        assert!(add(&shelf, &offer, small.get_ref()).is_err());
        assert!(!shelf.exists());
    }
}
