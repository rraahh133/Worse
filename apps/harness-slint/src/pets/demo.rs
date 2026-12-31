//! Pets for the fake core (`HARNESS_UI_CORE=fake`), drawn here: checks of the page never ask the real site.

use image::{ImageFormat, Rgba, RgbaImage};

use super::catalog::{Ask, Listing, Offer, PAGE};
use super::shelf::{CELL, HEIGHTS, WIDTH};

const NAMES: [&str; 5] = [
    "Demo pet",
    "Demo pet with a really long name that does not fit",
    "演示宠物",
    "Demo",
    "Demo pet by somebody",
];
const TOTAL: u32 = 40;

fn offer(i: u32) -> Offer {
    Offer {
        id: format!("demo-{i}"),
        display_name: format!("{} {i}", NAMES[i as usize % NAMES.len()]),
        owner_name: "Demo author".into(),
        like_count: i * 37,
        ..Offer::default()
    }
}

pub(super) fn listing(ask: &Ask) -> Listing {
    let query = ask.query.to_lowercase();
    let found: Vec<Offer> = (0..TOTAL)
        .map(offer)
        .filter(|p| p.display_name.to_lowercase().contains(&query))
        .collect();
    let total = u32::try_from(found.len()).unwrap_or_default();
    let skip = (ask.page.max(1) - 1) * PAGE;
    Listing {
        pets: found
            .into_iter()
            .skip(skip as usize)
            .take(PAGE as usize)
            .collect(),
        total,
        total_pages: total.div_ceil(PAGE),
    }
}

/// A round body with two eyes, bobbing by `step`.
fn draw(picture: &mut RgbaImage, left: u32, top: u32, tint: u32, step: u32) {
    let body = Rgba([
        90 + (tint * 53 % 140) as u8,
        110 + (tint * 31 % 120) as u8,
        190,
        255,
    ]);
    let (cx, cy) = (i64::from(left + 96), i64::from(top + 130 - step % 4 * 3));
    for y in 0..CELL.1 {
        for x in 0..CELL.0 {
            let (dx, dy) = (i64::from(left + x) - cx, i64::from(top + y) - cy);
            let eye = (dx.abs() - 20).pow(2) + (dy + 14).pow(2) < 50;
            if eye {
                picture.put_pixel(left + x, top + y, Rgba([20, 20, 28, 255]));
            } else if dx * dx + dy * dy < 62 * 62 {
                picture.put_pixel(left + x, top + y, body);
            }
        }
    }
}

fn number(offer: &Offer) -> u32 {
    let digits = offer.id.trim_start_matches("demo-");
    digits.parse().unwrap_or_default()
}

fn webp(picture: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    picture
        .write_to(&mut bytes, ImageFormat::WebP)
        .map_err(|e| e.to_string())?;
    Ok(bytes.into_inner())
}

pub(super) fn poster(offer: &Offer) -> Result<Vec<u8>, String> {
    let mut picture = RgbaImage::new(CELL.0, CELL.1);
    draw(&mut picture, 0, 0, number(offer), 0);
    webp(&picture)
}

pub(super) fn sheet(offer: &Offer) -> Result<Vec<u8>, String> {
    let mut picture = RgbaImage::new(WIDTH, HEIGHTS[0]);
    for row in 0..HEIGHTS[0] / CELL.1 {
        for column in 0..WIDTH / CELL.0 {
            let (left, top) = (column * CELL.0, row * CELL.1);
            draw(&mut picture, left, top, number(offer), column);
        }
    }
    webp(&picture)
}
