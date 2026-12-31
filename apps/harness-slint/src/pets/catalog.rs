//! The community catalog at codex-pets.net: a page of the list, the posters, and the sheet of one pet. Nothing is
//! asked for before the Pets page is open. Whatever comes back is checked: names, addresses and sizes.

use std::time::Duration;

use reqwest::Client;
use serde::Deserialize;

const HOST: &str = "https://codex-pets.net";
const ASSETS: &str = "https://codex-pets.net/assets/pets/";
/// Pets on a page.
pub(super) const PAGE: u32 = 24;
/// Most bytes taken of a list page, a poster and a sheet (the largest sheet seen has 1.6 MB).
const LIST_MAX: usize = 2 << 20;
const POSTER_MAX: usize = 512 << 10;
const SHEET_MAX: usize = 12 << 20;

/// What the page asks for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Ask {
    pub query: String,
    /// "" (newest) | "popular" | "views" | "random".
    pub sort: String,
    /// "" (all) | "animal" | "creature" | "object" | "person".
    pub kind: String,
    /// From 1.
    pub page: u32,
}

/// A pet of the catalog.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Offer {
    pub id: String,
    pub display_name: String,
    pub owner_name: String,
    pub tags: Vec<String>,
    pub like_count: u32,
    pub poster_url: String,
    pub spritesheet_url: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Listing {
    pub pets: Vec<Offer>,
    pub total: u32,
    pub total_pages: u32,
}

/// Ids become folder names: small letters, digits and dashes, and no name Windows keeps for itself.
pub(super) fn good_id(id: &str) -> bool {
    let device = matches!(id, "con" | "prn" | "aux" | "nul")
        || (id.len() == 4 && (id.starts_with("com") || id.starts_with("lpt")));
    !device
        && (1..=100).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// One line of plain text from somebody else's data.
fn plain(text: &str, most: usize) -> String {
    let text: String = text
        .chars()
        .filter(|c| !c.is_control())
        .take(most)
        .collect();
    text.trim().to_owned()
}

fn check(list: &mut Listing) {
    list.pets.retain(|p| {
        good_id(&p.id)
            && p.poster_url.starts_with(ASSETS)
            && p.spritesheet_url.starts_with(ASSETS)
            && !p.tags.iter().any(|t| t.eq_ignore_ascii_case("nsfw"))
    });
    for pet in &mut list.pets {
        pet.display_name = plain(&pet.display_name, 60);
        if pet.display_name.is_empty() {
            pet.display_name.clone_from(&pet.id);
        }
        pet.owner_name = plain(&pet.owner_name, 40);
    }
}

pub(super) fn client() -> Result<Client, String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(40))
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("harness/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())
}

async fn body(request: reqwest::RequestBuilder, most: usize) -> Result<Vec<u8>, String> {
    let offline =
        |_| "codex-pets.net cannot be reached. Check the connection and try again.".to_owned();
    let mut response = request.send().await.map_err(offline)?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        return Err(format!(
            "codex-pets.net answered with an error (HTTP {status})."
        ));
    }
    let mut bytes = Vec::new();
    while let Some(part) = response.chunk().await.map_err(offline)? {
        if bytes.len() + part.len() > most {
            return Err("The answer of codex-pets.net is too large.".to_owned());
        }
        bytes.extend_from_slice(&part);
    }
    Ok(bytes)
}

pub(super) async fn list(client: &Client, ask: &Ask) -> Result<Listing, String> {
    let mut query = vec![
        ("page", ask.page.max(1).to_string()),
        ("pageSize", PAGE.to_string()),
    ];
    for (name, value) in [("q", &ask.query), ("sort", &ask.sort), ("kind", &ask.kind)] {
        if !value.is_empty() {
            query.push((name, value.clone()));
        }
    }
    let address = reqwest::Url::parse_with_params(&format!("{HOST}/api/pets"), &query)
        .map_err(|e| e.to_string())?;
    let bytes = body(client.get(address), LIST_MAX).await?;
    let mut list: Listing = serde_json::from_slice(&bytes)
        .map_err(|_| "codex-pets.net answered with something else than a list of pets.")?;
    check(&mut list);
    Ok(list)
}

pub(super) async fn poster(client: &Client, offer: &Offer) -> Result<Vec<u8>, String> {
    body(client.get(&offer.poster_url), POSTER_MAX).await
}

pub(super) async fn sheet(client: &Client, offer: &Offer) -> Result<Vec<u8>, String> {
    body(client.get(&offer.spritesheet_url), SHEET_MAX).await
}

/// The page of a pet on the site.
pub(super) fn address(id: &str) -> String {
    if id.is_empty() {
        format!("{HOST}/")
    } else {
        format!("{HOST}/#/pets/{id}")
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{check, client, good_id, list, poster, sheet, Ask, Listing};

    #[test]
    fn ids_are_safe_folder_names() {
        for id in ["luoxiaohei2d", "monthly-salary-cat", "7"] {
            assert!(good_id(id), "{id}");
        }
        for id in ["", "..", "a/b", "A", "con", "com1", "a.b", "a=b", "ä"] {
            assert!(!good_id(id), "{id}");
        }
    }

    #[test]
    fn only_clean_offers_of_the_site_are_listed() {
        let pet = |id: &str, host: &str, tag: &str| {
            format!(
                r#"{{"id":"{id}","displayName":" A\nb ","ownerName":"x","tags":["{tag}"],"likeCount":3,
                "posterUrl":"{host}/assets/pets/v/1/{id}/poster.webp",
                "spritesheetUrl":"{host}/assets/pets/v/1/{id}/spritesheet.webp"}}"#
            )
        };
        let site = "https://codex-pets.net";
        let text = format!(
            r#"{{"pets":[{},{},{},{}],"total":4,"totalPages":1}}"#,
            pet("cat", site, "cute"),
            pet("dog", "https://example.com", "cute"),
            pet("eel", site, "NSFW"),
            pet("..", site, "cute")
        );
        let mut found: Listing = serde_json::from_str(&text).unwrap();
        check(&mut found);
        assert_eq!(found.pets.len(), 1);
        assert_eq!(found.pets[0].id, "cat");
        assert_eq!(found.pets[0].display_name, "Ab");
    }

    /// Asks the real site: `cargo test -p harness-slint real_site -- --ignored`.
    #[tokio::test]
    #[ignore = "needs the network"]
    async fn real_site_lists_and_hands_out_a_pet() {
        let client = client().unwrap();
        let ask = Ask {
            query: "cat".into(),
            sort: "popular".into(),
            page: 1,
            ..Ask::default()
        };
        let found = list(&client, &ask).await.unwrap();
        assert!(found.total > 10 && !found.pets.is_empty());
        let face = poster(&client, &found.pets[0]).await.unwrap();
        assert!(crate::pets::shelf::decode(&face, 1024, 1024).is_ok());
        let bytes = sheet(&client, &found.pets[0]).await.unwrap();
        let dir = std::env::temp_dir().join(format!("harness-pets-{}", std::process::id()));
        crate::pets::shelf::add(&dir, &found.pets[0], &bytes).unwrap();
        let mine = crate::pets::shelf::all(&dir);
        assert_eq!(mine.len(), 1);
        assert!(crate::pets::shelf::outfit(&dir, &mine[0].id).is_ok());
        let _ = std::fs::remove_dir_all(dir);
    }
}
