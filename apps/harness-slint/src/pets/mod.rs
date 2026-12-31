//! Settings › Pets: community pets from codex-pets.net that the crew can wear. The page finds and gets them
//! (`catalog.rs`), `shelf.rs` keeps them, and the setting `appearance.crewPets` says who wears which:
//! `claude=<pet>;codex=<pet>`, and `-codex` when the default pet of Codex is removed. The setting is the only record
//! of that; `worn` follows it.

mod catalog;
mod demo;
mod own;
mod shelf;
mod wear;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use image::RgbaImage;
use slint::{
    ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode,
    VecModel,
};

use crate::ui::{AppWindow, DefaultPet, PetCard, PetsUi, SettingsUi};
use catalog::{Ask, Listing, Offer};
use shelf::Pet;
pub(crate) use wear::worn;

/// Kept posters, by pet.
const POSTERS: usize = 400;
/// A search starts when nothing was typed for this long.
const TYPING: Duration = Duration::from_millis(350);

struct State {
    window: slint::Weak<AppWindow>,
    shelf: PathBuf,
    /// The fake core: pets come from `demo.rs`, never from the site.
    demo: bool,
    pets: Vec<Pet>,
    offers: Vec<Offer>,
    faces: HashMap<String, Image>,
    ask: Ask,
    /// Counts the list requests; the answer to an older one is dropped.
    turn: u64,
    busy: HashSet<String>,
    worn: wear::Worn,
    own: Rc<VecModel<DefaultPet>>,
    typing: Timer,
    mine: Rc<VecModel<PetCard>>,
    store: Rc<VecModel<PetCard>>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<R>(run: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok()?.as_mut().map(run))
}

/// Runs `job` on a thread of its own and `done` with its result on the UI thread.
fn run<T: Send + 'static>(
    job: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(T) + Send + 'static,
) {
    std::thread::spawn(move || {
        let value = job();
        let _ = slint::invoke_from_event_loop(move || done(value));
    });
}

/// Before the settings: their first snapshot says who wears what.
pub(crate) fn install(window: &AppWindow, data_dir: &std::path::Path, demo: bool) {
    let ui = window.global::<PetsUi>();
    let (mine, store) = (Rc::new(VecModel::default()), Rc::new(VecModel::default()));
    let own = Rc::new(VecModel::default());
    ui.set_own(ModelRc::from(own.clone()));
    ui.set_mine(ModelRc::from(mine.clone()));
    ui.set_store(ModelRc::from(store.clone()));
    STATE.with(|s| {
        *s.borrow_mut() = Some(State {
            window: window.as_weak(),
            shelf: data_dir.join("pets"),
            demo,
            pets: Vec::new(),
            offers: Vec::new(),
            faces: HashMap::new(),
            ask: Ask {
                sort: "popular".into(),
                page: 1,
                ..Ask::default()
            },
            turn: 0,
            busy: HashSet::new(),
            worn: wear::Worn::default(),
            own,
            typing: Timer::default(),
            mine,
            store,
        });
    });
    ui.on_search(|query| {
        with(|s| {
            query.trim().clone_into(&mut s.ask.query);
            s.typing.start(TimerMode::SingleShot, TYPING, || browse(1));
        });
    });
    ui.on_set_sort(|sort| {
        with(|s| s.ask.sort = sort.into());
        browse(1);
    });
    ui.on_set_kind(|kind| {
        with(|s| s.ask.kind = kind.into());
        browse(1);
    });
    ui.on_go(|page| browse(u32::try_from(page).unwrap_or(1)));
    ui.on_retry(|| {
        let page = with(|s| s.ask.page).unwrap_or(1);
        browse(page);
    });
    ui.on_get(|id| get(&id));
    ui.on_remove(|id| remove(&id));
    ui.on_wear(|id, who| wear::toggle(&id, &who));
    ui.on_keep(|who, keep| wear::keep(&who, keep));
    ui.on_visit(|id| crate::remote::open_url(&catalog::address(&id)));
}

/// The page was opened.
pub(crate) fn open() {
    status("", false);
    reload();
    if with(|s| s.offers.is_empty()).unwrap_or(false) {
        browse(1);
    }
}

fn status(text: &str, error: bool) {
    with(|s| {
        if let Some(window) = s.window.upgrade() {
            let ui = window.global::<PetsUi>();
            ui.set_status(text.into());
            ui.set_status_error(error);
        }
    });
}

/// Reads the shelf again, and the pictures of pets that have none yet.
fn reload() {
    let Some((folder, known)) = with(|s| {
        (
            s.shelf.clone(),
            s.faces.keys().cloned().collect::<HashSet<_>>(),
        )
    }) else {
        return;
    };
    run(
        move || {
            let pets = shelf::all(&folder);
            let faces: Vec<(String, RgbaImage)> = pets
                .iter()
                .filter(|p| !known.contains(&p.id))
                .filter_map(|p| Some((p.id.clone(), shelf::portrait(&folder, &p.id)?)))
                .collect();
            (pets, faces)
        },
        |(pets, faces)| {
            with(|s| {
                s.pets = pets;
                for (id, face) in faces {
                    s.faces.insert(id, picture(&face));
                }
            });
            show();
        },
    );
}

fn picture(face: &RgbaImage) -> Image {
    let (w, h) = face.dimensions();
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        face.as_raw(),
        w,
        h,
    ))
}

/// Asks for a page of the catalog, then for its posters one after the other.
fn browse(page: u32) {
    let Some((ask, turn, demo, known)) = with(|s| {
        s.typing.stop();
        s.ask.page = page.max(1);
        s.turn += 1;
        if s.faces.len() > POSTERS {
            s.faces.retain(|id, _| s.pets.iter().any(|p| p.id == *id));
        }
        if let Some(window) = s.window.upgrade() {
            let ui = window.global::<PetsUi>();
            ui.set_loading(true);
            ui.set_error("".into());
        }
        let known: HashSet<String> = s.faces.keys().cloned().collect();
        (s.ask.clone(), s.turn, s.demo, known)
    }) else {
        return;
    };
    std::thread::spawn(move || {
        if demo {
            let list = demo::listing(&ask);
            let offers = list.pets.clone();
            post_list(turn, Ok(list));
            for offer in offers.iter().filter(|o| !known.contains(&o.id)) {
                post_face(turn, &offer.id, demo::poster(offer));
            }
            return;
        }
        let asked = crate::plugins::block_on(async {
            let client = catalog::client()?;
            let list = catalog::list(&client, &ask).await?;
            let offers: Vec<Offer> = list
                .pets
                .iter()
                .filter(|o| !known.contains(&o.id))
                .cloned()
                .collect();
            post_list(turn, Ok(list));
            let mut coming = tokio::task::JoinSet::new();
            let mut left = offers.into_iter();
            loop {
                while coming.len() < 6 {
                    let Some(offer) = left.next() else { break };
                    let client = client.clone();
                    coming.spawn(async move { (catalog::poster(&client, &offer).await, offer.id) });
                }
                match coming.join_next().await {
                    Some(Ok((bytes, id))) => post_face(turn, &id, bytes),
                    Some(Err(_)) => {}
                    None => break,
                }
            }
            Ok(())
        });
        if let Err(error) = asked.unwrap_or_else(|| Err("The search could not start.".into())) {
            post_list(turn, Err(error));
        }
    });
}

fn post_list(turn: u64, answer: Result<Listing, String>) {
    let _ = slint::invoke_from_event_loop(move || {
        with(|s| {
            let Some(window) = s.window.upgrade().filter(|_| s.turn == turn) else {
                return;
            };
            let ui = window.global::<PetsUi>();
            ui.set_loading(false);
            match answer {
                Ok(list) => {
                    let number = |n: u32| i32::try_from(n).unwrap_or(i32::MAX);
                    ui.set_page(number(s.ask.page));
                    ui.set_pages(number(list.total_pages.max(1)));
                    ui.set_total(number(list.total));
                    s.offers = list.pets;
                }
                Err(error) => {
                    ui.set_error(error.into());
                    s.offers.clear();
                }
            }
        });
        show();
    });
}

/// A poster arrived; one that cannot be read leaves the empty tile.
fn post_face(turn: u64, id: &str, bytes: Result<Vec<u8>, String>) {
    let Ok(face) = bytes.and_then(|b| shelf::decode(&b, 1024, 1024)) else {
        return;
    };
    let id = id.to_owned();
    let _ = slint::invoke_from_event_loop(move || {
        with(|s| {
            s.faces.insert(id, picture(&face));
        });
        if with(|s| s.turn == turn).unwrap_or(false) {
            show();
        }
    });
}

fn get(id: &str) {
    let Some(Some((offer, folder, demo))) = with(|s| {
        let offer = s.offers.iter().find(|o| o.id == id)?.clone();
        s.busy
            .insert(offer.id.clone())
            .then(|| (offer, s.shelf.clone(), s.demo))
    }) else {
        return;
    };
    status("", false);
    show();
    run(
        move || {
            let sheet = if demo {
                demo::sheet(&offer)
            } else {
                crate::plugins::block_on(async {
                    catalog::sheet(&catalog::client()?, &offer).await
                })
                .unwrap_or_else(|| Err("The download could not start.".into()))
            };
            let added = sheet.and_then(|bytes| shelf::add(&folder, &offer, &bytes));
            (offer, added)
        },
        |(offer, added)| {
            with(|s| s.busy.remove(&offer.id));
            match added {
                Ok(()) => status(
                    &format!("Got {}. Choose who wears it.", offer.display_name),
                    false,
                ),
                Err(error) => status(&format!("{}: {error}", offer.display_name), true),
            }
            reload();
        },
    );
}

fn remove(id: &str) {
    wear::drop(id);
    let removed = with(|s| shelf::remove(&s.shelf, id));
    if let Some(Err(error)) = removed {
        status(&error, true);
    } else {
        status("", false);
    }
    reload();
}

fn card(s: &State, id: &str, name: &str, by: &str, likes: u32) -> PetCard {
    let on = |who: &str| s.worn.pets.get(who).is_some_and(|pet| pet == id);
    PetCard {
        id: id.into(),
        name: name.into(),
        by: by.into(),
        likes: i32::try_from(likes).unwrap_or(i32::MAX),
        face: s.faces.get(id).cloned().unwrap_or_default(),
        has_face: s.faces.contains_key(id),
        mine: s.pets.iter().any(|p| p.id == id),
        busy: s.busy.contains(id),
        claude: on("claude"),
        codex: on("codex"),
        antigravity: on("antigravity"),
        other: on("other"),
    }
}

/// Changes only what differs: a card with an open menu stays the same element.
fn update<T: Clone + PartialEq + 'static>(model: &VecModel<T>, cards: Vec<T>) {
    while model.row_count() > cards.len() {
        model.remove(model.row_count() - 1);
    }
    for (i, card) in cards.into_iter().enumerate() {
        match model.row_data(i) {
            Some(old) if old == card => {}
            Some(_) => model.set_row_data(i, card),
            None => model.push(card),
        }
    }
}

fn show() {
    with(|s| {
        update(&s.own, own::rows(&s.own, &s.worn, &s.pets));
        let mine = s.pets.iter();
        let mine = mine.map(|p| card(s, &p.id, &p.display_name, &p.owner_name, 0));
        update(&s.mine, mine.collect());
        let store = s.offers.iter();
        let store = store.map(|o| card(s, &o.id, &o.display_name, &o.owner_name, o.like_count));
        update(&s.store, store.collect());
    });
}

/// Writes who wears what into the settings; they come back through `worn`.
fn save(value: &str) {
    let window = with(|s| s.window.upgrade()).flatten();
    if let Some(window) = window {
        window
            .global::<SettingsUi>()
            .invoke_set_string("appearance.crewPets".into(), value.into());
    }
}
