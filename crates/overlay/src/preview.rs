//! Tests that draw the statistics panels.

use crate::{
    browser::{Bar, Browser, Open, tests as browser},
    canvas::{Art, Painter, Picture},
    comps::{Click, Comps},
    heroes::Heroes,
    odds::{OddsPanel, tests as odds},
    opponents::{Details, Labels, tests as opponents},
    pictures::{self, Key},
    ratings::{Ratings, tests as ratings},
    recap::{Recap, tests as recap},
    session::{Session, tests as session},
    table::{Buffs, Season, Stats, tests as table},
};
use bo_core::{
    game::{MatchView, Stage},
    layout::{self, Rect},
    settings::Settings,
    tribe::Tribe,
};
use bo_data::{
    Bracket,
    cards::{self, Cards},
    comps::CompStats,
    heroes::HeroStats,
    store::{Data, Store},
};
use std::sync::Arc;

const LOBBY: [Tribe; 5] = [
    Tribe::Demon,
    Tribe::Dragon,
    Tribe::Elemental,
    Tribe::Murloc,
    Tribe::Pirate,
];

fn offered(heroes: &[&str]) -> MatchView {
    MatchView {
        stage: Stage::HeroPick,
        offered: Arc::new(heroes.iter().map(|&hero| hero.to_owned()).collect()),
        ..Default::default()
    }
}

fn sample() -> Data {
    let cards = r#"[{"id":"HERO_A","dbfId":1,"name":"Hero A","type":"HERO","battlegroundsHero":true},
        {"id":"MINION","dbfId":2,"name":"Minion","type":"MINION","techLevel":2,"race":"DEMON"}]"#;
    Data {
        cards: Cards::split(cards::parse(cards.as_bytes()).unwrap()).0,
        sim_cards: Arc::default(),
        heroes: vec![HeroStats {
            id: "HERO_A".into(),
            games: 5000,
            offered: 20_000,
            picked: 5000,
            average: 3.9,
            deviation: 2.0,
            places: [0.125; 8],
            tribes: Vec::new(),
        }],
        duos_heroes: Vec::new(),
        comps: serde_json::from_str::<Vec<CompStats>>(
            r#"[{"archetype":"demon_test","cards":[["MINION",0.9]],
                "brackets":[{"bracket":100,"games":5000,"average":3.5,
                "places":[0.2,0.2,0.1,0.1,0.1,0.1,0.1,0.1]}]}]"#,
        )
        .unwrap(),
    }
}

#[test]
fn panels_follow_stage_settings_and_data() {
    let painter = Painter::new().unwrap();
    let (data, mut settings) = (sample(), Settings::default());
    // A skin and a hero without statistics.
    let view = offered(&["HERO_A_SKIN_B", "UNKNOWN"]);
    let heroes = |stage, settings: &Settings, data: &Data| {
        Heroes::new(&view, stage, settings, data, &LOBBY, |_| None, 1.0)
    };
    let comps =
        |stage, settings: &Settings| Comps::new(stage, settings, &data, &LOBBY, false, 1.0, 900);
    for stage in [Stage::Idle, Stage::Combat, Stage::GameOver] {
        assert!(heroes(stage, &settings, &data).is_none());
        assert!(comps(stage, &settings).is_none());
    }
    assert!(heroes(Stage::Shop, &settings, &data).is_none());
    assert!(heroes(Stage::HeroPick, &settings, &Data::default()).is_none());
    let bitmap = heroes(Stage::HeroPick, &settings, &data)
        .unwrap()
        .draw(&painter)
        .unwrap();
    assert!(bitmap.width >= 600);
    let bitmap = comps(Stage::Shop, &settings)
        .unwrap()
        .draw(&painter)
        .unwrap();
    assert_eq!(bitmap.width, 228);
    settings.panels.heroes = false;
    settings.panels.comps = false;
    assert!(heroes(Stage::HeroPick, &settings, &data).is_none());
    assert!(comps(Stage::Shop, &settings).is_none());
}

#[test]
fn a_click_opens_a_comp_and_goes_back() {
    let painter = Painter::new().unwrap();
    let (data, settings) = (sample(), Settings::default());
    // Twice the size, to check that clicks are scaled too.
    let panel = |lobby| Comps::new(Stage::Shop, &settings, &data, lobby, false, 2.0, 1800).unwrap();
    let choose = Some(Click::Choose("demon_test".into()));
    let list = panel(&LOBBY);
    assert_eq!(list.click((50, 20)), None);
    assert_eq!(list.click((50, 90)), choose);
    assert_eq!(list.click((50, 124)), None);
    assert_ne!(list.clone().hover(Some((50, 90))), list);
    // The note about the unknown lobby moves the rows down.
    assert_eq!(panel(&[]).click((50, 90)), None);
    assert_eq!(panel(&[]).click((50, 124)), choose);

    let mut asked = Vec::new();
    let chosen = list.clone().choose(Some("demon_test"), |cards| {
        asked = cards;
        vec![None; asked.len()]
    });
    let card = || "MINION".to_owned();
    assert_eq!(asked, [(card(), 204), (card(), 580)]);
    assert_eq!(chosen.click((50, 20)), Some(Click::Back));
    assert_eq!(chosen.click((50, 90)), None);
    // The mouse on a card shows it large, even without a picture.
    assert!(chosen.clone().hover(Some((50, 170))).enlarged().is_none());
    let (large, down) = chosen.clone().hover(Some((50, 250))).enlarged().unwrap();
    assert_eq!((down, large.draw(&painter).unwrap().width), (196, 580));
    assert!(chosen.clone().hover(Some((400, 250))).enlarged().is_none());
    assert!(chosen.draw(&painter).unwrap().height > 200);
    // A comp this lobby does not have leaves the list open.
    assert_eq!(list.clone().choose(Some("other"), |_| Vec::new()), list);
}

#[test]
#[ignore = "measures memory, so run it alone"]
fn statistics_do_not_leak() {
    let painter = Painter::new().unwrap();
    let (data, settings, view) = (sample(), Settings::default(), offered(&["HERO_A"]));
    crate::canvas::assert_no_leak(|_| {
        Heroes::new(
            &view,
            Stage::HeroPick,
            &settings,
            &data,
            &LOBBY,
            |_| None,
            1.0,
        )
        .unwrap()
        .draw(&painter)
        .unwrap();
        let comps = Comps::new(Stage::Shop, &settings, &data, &LOBBY, true, 1.0, 900).unwrap();
        comps.draw(&painter).unwrap();
        comps
            .choose(Some("demon_test"), |cards| {
                let art = |width: u32| Art {
                    width,
                    height: width,
                    pixels: vec![200; (width * width * 4) as usize],
                };
                let load = |(_, width)| Some(Arc::new(art(width)));
                cards.into_iter().map(load).collect()
            })
            .draw(&painter)
            .unwrap();
    });
}

#[test]
#[ignore = "measures memory, so run it alone"]
fn combat_panels_do_not_leak() {
    let (painter, settings) = (Painter::new().unwrap(), Settings::default());
    let seen = opponents::board(&["DEMON", "BEAST"]);
    let view = opponents::shop(vec![opponents::opponent(1, 30, Some(seen))]);
    let cards = opponents::sample_cards();
    let games = [session::game(1, Some(68)), session::game(6, Some(-40))];
    let last = recap::finished("HERO_A", &[("BEAST", 12, 34, true)]);
    let start = MatchView {
        stage: Stage::HeroPick,
        ..Default::default()
    };
    crate::canvas::assert_no_leak(|_| {
        let over = Stage::GameOver;
        Recap::new(Some(&last), over, None, &settings, &cards, &[], 1.0)
            .unwrap()
            .draw(&painter)
            .unwrap();
        let lobby = Some(ratings::lobby(&[(1, 9000), (5, 8200)]));
        Ratings::new(&start, start.stage, &settings, lobby, Some(8500), 1.0)
            .unwrap()
            .draw(&painter)
            .unwrap();
        Session::new(
            Stage::Idle,
            Some(true),
            &settings,
            &cards,
            &games,
            false,
            None,
            1.0,
        )
        .unwrap()
        .draw(&painter)
        .unwrap();
        let known = Some(Some(Arc::new(odds::sample(&["X"]))));
        OddsPanel::new(&odds::fighting(4), Stage::Combat, &settings, |_| known, 1.0)
            .unwrap()
            .draw(&painter)
            .unwrap();
        Labels::new(&view, Stage::Shop, &settings, &cards, 1.0, 1.0)
            .unwrap()
            .draw(&painter)
            .unwrap();
        let load = |cards: Vec<Key>| vec![None; cards.len()];
        Details::new(
            &view,
            Stage::Shop,
            &settings,
            &cards,
            Some(1),
            |_| None,
            load,
            1.0,
        )
        .unwrap()
        .draw(&painter)
        .unwrap();
    });
}

#[test]
#[ignore = "measures memory, so run it alone"]
fn table_and_browser_do_not_leak() {
    let (painter, settings) = (Painter::new().unwrap(), Settings::default());
    let (view, cards) = (table::view(), browser::many());
    let art = Arc::new(Art {
        width: 82,
        height: 115,
        pixels: vec![200; 82 * 115 * 4],
    });
    crate::canvas::assert_no_leak(|_| {
        let stats = Stats::new(&view, Stage::Shop, &settings, 1.0).unwrap();
        stats.draw(&painter).unwrap();
        let buffs = Buffs::new(&view, Stage::Shop, &settings, 1.0).unwrap();
        buffs.draw(&painter).unwrap();
        let season = Season::new(&view, Stage::Shop, &settings, &cards, 1.0).unwrap();
        season.draw(&painter).unwrap();
        let open = Some(&browser::FIRST);
        let bar = Bar::new(&view, Stage::Shop, &settings, open, Some((90, 9)), 1.0).unwrap();
        bar.draw(&painter).unwrap();
        let open = (&browser::FIRST, 0);
        Browser::new(
            Stage::Shop,
            &settings,
            &cards,
            &[],
            false,
            open,
            false,
            1.0,
            310,
        )
        .unwrap()
        .hover(Some((100, 180)), |keys| vec![Some(art.clone()); keys.len()])
        .draw(&painter)
        .unwrap();
    });
}

/// Draws the player's side and the browser with real cards.
#[test]
#[ignore = "writes pictures for looking at, and downloads cards"]
fn table_preview() {
    let painter = Painter::new().unwrap();
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/preview/cache");
    let store = Store::new(folder.into());
    let (data, errors) = store.load(Bracket(100));
    assert!(errors.is_empty(), "{errors:?}");
    let (view, settings) = (table::view(), Settings::default());
    let area = Rect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };
    let warp = |second, spells| Open::Timewarp { second, spells };
    for (name, open, lobby, mouse) in [
        (
            "browser-tier",
            Open::Tier {
                tier: 4,
                spells: false,
            },
            &LOBBY[..],
            (120, 300),
        ),
        ("browser-warp", warp(true, false), &LOBBY, (300, 20)),
        ("browser-search", Open::Search("dragon".into()), &[], (0, 0)),
    ] {
        let mut picture = Picture::new(1920, 1080);
        let mut add = |bitmap: crate::canvas::Bitmap, place: &dyn Fn((i32, i32)) -> Rect| {
            let place = place((bitmap.width, bitmap.height));
            picture.add(&bitmap, place.x, place.y);
        };
        let stats = Stats::new(&view, Stage::Shop, &settings, 1.0).unwrap();
        add(stats.draw(&painter).unwrap(), &|size| {
            layout::minion_stats(area, size)
        });
        let buffs = Buffs::new(&view, Stage::Shop, &settings, 1.0).unwrap();
        add(buffs.draw(&painter).unwrap(), &|size| {
            layout::buffs(area, size)
        });
        let season = Season::new(&view, Stage::Shop, &settings, &data.cards, 1.0).unwrap();
        add(season.draw(&painter).unwrap(), &|size| {
            layout::counters(area, size, 1.0)
        });
        let bar = Bar::new(&view, Stage::Shop, &settings, Some(&open), None, 1.0).unwrap();
        add(bar.draw(&painter).unwrap(), &|size| {
            layout::bar(area, size, 1.0)
        });
        let room = layout::comps_room(area, 1.0);
        let typing = matches!(open, Open::Search(_));
        let shown = (&open, 0);
        let browser = Browser::new(
            Stage::Shop,
            &settings,
            &data.cards,
            lobby,
            false,
            shown,
            typing,
            1.0,
            room,
        )
        .unwrap()
        .hover(Some(mouse), |keys| {
            let load = |(card, width): Key| Some(pictures::load(&store, &card, width));
            keys.into_iter().map(load).collect()
        });
        let bitmap = browser.draw(&painter).unwrap();
        assert!(bitmap.height <= room);
        let list = layout::comps(area, (bitmap.width, bitmap.height), 1.0);
        add(bitmap, &|size| layout::comps(area, size, 1.0));
        if let Some((large, down)) = browser.enlarged() {
            add(large.draw(&painter).unwrap(), &|size| {
                layout::beside(area, list, down, size, 1.0)
            });
        }
        picture.save(name);
    }
}

/// Draws the panels about opponents with real cards.
#[test]
#[ignore = "writes a picture for looking at, and downloads cards"]
fn opponents_preview() {
    let painter = Painter::new().unwrap();
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/preview/cache");
    let store = Store::new(folder.into());
    let (data, errors) = store.load(Bracket(100));
    assert!(errors.is_empty(), "{errors:?}");
    let (width, height) = (1920, 1080);
    let area = Rect {
        x: 0,
        y: 0,
        width,
        height,
    };
    let board = [
        "BG33_883_G",
        "BG33_885_G",
        "BG33_884",
        "BG33_884",
        "BG35_883",
        "BG26_867_G",
    ];
    let others = (1..=8).filter(|&place| place != 4).map(|place| {
        let seen = (place != 3).then(|| opponents::board(&board));
        opponents::opponent(place, if place > 6 { 0 } else { 20 }, seen)
    });
    let (view, settings) = (opponents::shop(others.collect()), Settings::default());
    let mut picture = Picture::new(width, height);
    let labels = Labels::new(&view, Stage::Shop, &settings, &data.cards, 1.0, 1.0)
        .unwrap()
        .draw(&painter)
        .unwrap();
    let place = layout::labels(area, (labels.width, labels.height)).unwrap();
    picture.add(&labels, place.x, place.y);
    for hovered in [1, 3, 5] {
        let load = |cards: Vec<Key>| {
            let load = |(card, width): Key| Some(pictures::load(&store, &card, width));
            cards.into_iter().map(load).collect()
        };
        let details = Details::new(
            &view,
            Stage::Shop,
            &settings,
            &data.cards,
            Some(hovered),
            |_| None,
            load,
            1.0,
        )
        .unwrap()
        .draw(&painter)
        .unwrap();
        let place = layout::opponent(area, hovered, (details.width, details.height));
        picture.add(&details, place.x, place.y);
    }
    picture.save("opponents");
}

/// Draws the panels that look different in Duos.
#[test]
#[ignore = "writes a picture for looking at, and downloads statistics and cards"]
fn duos_preview() {
    let painter = Painter::new().unwrap();
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/preview/cache");
    let store = Store::new(folder.into());
    let (data, errors) = store.load(Bracket(100));
    assert!(errors.is_empty(), "{errors:?}");
    let settings = Settings::default();
    let (width, height) = (1920, 1080);
    let area = Rect {
        x: 0,
        y: 0,
        width,
        height,
    };
    let mut picture = Picture::new(width, height);
    let mut add = |bitmap: crate::canvas::Bitmap, place: Rect| {
        picture.add(&bitmap, place.x, place.y);
    };
    let mut view = offered(&["BG34_HERO_000", "BG20_HERO_101", "TB_BaconShop_HERO_02"]);
    view.duos = true;
    let own = |hero: &str| hero.ends_with("00").then_some((3, 1.67));
    let heroes = Heroes::new(&view, Stage::HeroPick, &settings, &data, &LOBBY, own, 1.0);
    let heroes = heroes.unwrap().draw(&painter).unwrap();
    let place = layout::heroes(area, (heroes.width, heroes.height), 1.0);
    add(heroes, place);

    let boards = [
        &["BG33_883_G", "BG33_884", "BG35_883"][..],
        &["BG26_867_G", "BG33_885_G"],
    ];
    let heroes = ["BG34_HERO_000", "BG20_HERO_101"];
    let others = [1, 2, 4].into_iter().flat_map(|place| {
        (0..2).map(move |partner| {
            let seen = (place != 2 || partner == 0).then(|| opponents::board(boards[partner]));
            let mut other = opponents::opponent(place, if place == 4 { 0 } else { 20 }, seen);
            other.hero = heroes[partner].into();
            other
        })
    });
    let mut view = opponents::shop(others.collect());
    view.duos = true;
    let labels = Labels::new(&view, Stage::Shop, &settings, &data.cards, 1.0, 1.0);
    let labels = labels.unwrap().draw(&painter).unwrap();
    let place = layout::labels(area, (labels.width, labels.height)).unwrap();
    add(labels, place);
    let load = |cards: Vec<Key>| {
        let load = |(card, width): Key| Some(pictures::load(&store, &card, width));
        cards.into_iter().map(load).collect()
    };
    let (stage, cards) = (Stage::Shop, &data.cards);
    let details = Details::new(&view, stage, &settings, cards, Some(4), |_| None, load, 1.0);
    let details = details.unwrap().draw(&painter).unwrap();
    let place = layout::opponent(area, 4, (details.width, details.height));
    add(details, place);
    let room = layout::comps_room(area, 1.0);
    let comps = Comps::new(stage, &settings, &data, &LOBBY, true, 1.0, room).unwrap();
    let comps = comps.draw(&painter).unwrap();
    let place = layout::comps(area, (comps.width, comps.height), 1.0);
    add(comps, place);
    picture.save("duos");
}

/// Draws both panels with real statistics from the cache, as they would sit on the screen.
#[test]
#[ignore = "writes pictures for looking at, and downloads statistics"]
fn preview() {
    let painter = Painter::new().unwrap();
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/preview/cache");
    let (data, errors) = Store::new(folder.into()).load(Bracket(100));
    assert!(errors.is_empty(), "{errors:?}");
    let settings = Settings::default();
    let view = offered(&[
        "BG34_HERO_000",
        "BG20_HERO_101",
        "TB_BaconShop_HERO_02",
        "BG24_HERO_100",
    ]);
    for (name, width, height, lobby) in [
        ("1080", 1920, 1080, &LOBBY[..]),
        ("768-unknown", 1366, 768, &[]),
    ] {
        let mut picture = Picture::new(width, height);
        let area = Rect {
            x: 0,
            y: 0,
            width,
            height,
        };
        let scale = layout::scale(area, 1.0);
        let own = |hero: &str| hero.ends_with("00").then_some((3, 3.67));
        let heroes = Heroes::new(&view, Stage::HeroPick, &settings, &data, lobby, own, scale)
            .unwrap()
            .draw(&painter)
            .unwrap();
        let place = layout::heroes(area, (heroes.width, heroes.height), scale);
        picture.add(&heroes, place.x, place.y);
        let room = layout::comps_room(area, scale);
        let panel = Comps::new(Stage::Shop, &settings, &data, lobby, false, scale, room).unwrap();
        let store = Store::new(folder.into());
        let mut left = 20;
        for comp in [
            "elemental_deathrattle",
            "pirate_bounty",
            "demon_self_damage",
            "demon_shop_buff",
            "dragon_end_of_turn",
        ] {
            let chosen = panel
                .clone()
                .choose(Some(comp), |cards| {
                    let load = |(card, width): Key| Some(pictures::load(&store, &card, width));
                    cards.into_iter().map(load).collect()
                })
                .hover(Some(((60.0 * scale) as i32, (150.0 * scale) as i32)));
            if comp == "demon_shop_buff" {
                let large = chosen.enlarged().unwrap().0.draw(&painter).unwrap();
                picture.add(&large, left + (240.0 * scale) as i32, height - large.height);
            }
            let chosen = chosen.draw(&painter).unwrap();
            let place = layout::comps(area, (chosen.width, chosen.height), scale);
            picture.add(&chosen, left, place.y + (120.0 * scale) as i32);
            left += chosen.width + 20;
        }
        let comps = panel
            .hover(Some((50, (100.0 * scale) as i32)))
            .draw(&painter)
            .unwrap();
        let place = layout::comps(area, (comps.width, comps.height), scale);
        picture.add(
            &comps,
            place.x,
            place.y + if lobby.is_empty() { 0 } else { 120 },
        );
        picture.save(name);
    }
}
