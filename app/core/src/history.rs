//! What happened to a property's listings, worked out from what people saw (ticket #12, using the
//! rules set out in ticket #10).
//!
//! The app never records an event. It records **sightings** (what a source showed on a day), and
//! the events here are read off the differences between them every time a property is loaded. So a
//! sighting typed in late, or a listing moved to another property, changes the history correctly
//! and nothing stale is stored.
//!
//! The rules, all of which say "unknown" rather than guess:
//!
//! * **One listing number is one listing.** A price or status that differs between two sightings
//!   of one listing is a *change to that listing*, never a relisting.
//! * **A relisting is a different listing.** The first sighting of a later listing on the same
//!   property is classed by how the earlier listing was last seen *on or before that day*:
//!   expired, cancelled or withdrawn is a [`Relisted`](EventKind::Relisted); sold is
//!   [`ListedAfterSale`](EventKind::ListedAfterSale); still active or pending is only a
//!   [`NewListing`](EventKind::NewListing), because nothing shows the earlier one ending.
//! * **The first sighting is not the start.** The app cannot know what happened before it was
//!   first told, so the earliest sighting is [`FirstSeen`](EventKind::FirstSeen), not "listed".
//! * **A change is only dated to the days someone looked.** Each sighting says which earlier
//!   sighting it was compared with, so the interface can say "between Dec 1 and Dec 5".
//! * **Sightings are compared with the same source first.** Two sites can show different prices
//!   on one day; that is [`SourcesDiffer`](EventKind::SourcesDiffer), not a price change. A
//!   source seen for the first time is compared with the sighting before it, and the sighting says
//!   so (the source it was compared with is named).
//! * **A blank price is unknown, not zero.** A price appearing or disappearing is
//!   [`PriceShown`](EventKind::PriceShown) or [`PriceBlank`](EventKind::PriceBlank) and has no
//!   direction or amount. Only two known prices make a cut or a rise.
//! * **Prices are asking prices.** The price moved by a relisting is the earlier listing's last
//!   asking price against the new listing's first, and is left out after a sale.

use std::collections::HashMap;

use serde::Serialize;

use crate::listings::{ListingView, Observation};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    /// The earliest sighting of the property's earliest listing.
    FirstSeen,
    /// A later listing, after the earlier one was last seen expired, cancelled or withdrawn.
    Relisted,
    /// A later listing, after the earlier one was last seen sold.
    ListedAfterSale,
    /// A later listing, while the earlier one was last seen active or pending.
    NewListing,
    PriceCut,
    PriceRaised,
    /// There was no price and now there is one.
    PriceShown,
    /// There was a price and now there is none.
    PriceBlank,
    StatusChanged,
    /// Two sources showed different things on the same day.
    SourcesDiffer,
    #[default]
    Unchanged,
}

impl EventKind {
    /// True for events that mean the listing's own price or status changed.
    pub fn is_change(self) -> bool {
        matches!(
            self,
            EventKind::PriceCut
                | EventKind::PriceRaised
                | EventKind::PriceShown
                | EventKind::PriceBlank
                | EventKind::StatusChanged
        )
    }
}

/// The earlier listing a relisting follows, as it was last seen.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EarlierListing {
    pub listing_id: i64,
    pub listing_number: Option<String>,
    pub status: String,
    pub status_label: String,
    pub last_seen_on: String,
}

/// One thing that a sighting shows happened. Which fields are filled depends on the kind: prices
/// and their difference for price events, statuses for a status change, `earlier` for the three
/// listing events. Everything not known is `None`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Event {
    pub kind: EventKind,
    pub from_status: Option<String>,
    pub from_status_label: Option<String>,
    pub to_status: Option<String>,
    pub to_status_label: Option<String>,
    pub from_price: Option<i64>,
    pub to_price: Option<i64>,
    /// New price minus old, only when both are known. Negative is a cut.
    pub change_dollars: Option<i64>,
    /// The same as a percentage of the old price, to one decimal.
    pub change_percent: Option<f64>,
    pub earlier: Option<EarlierListing>,
}

/// The earlier sighting of the same listing that this one was compared with.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ComparedWith {
    pub observation_id: i64,
    pub observed_on: String,
    pub source_name: String,
}

fn kind(kind: EventKind) -> Event {
    Event {
        kind,
        ..Event::default()
    }
}

fn same_source(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

fn percent(from: i64, to: i64) -> f64 {
    (((to - from) as f64 / from as f64) * 1000.0).round() / 10.0
}

fn price_event(from: i64, to: i64) -> Event {
    Event {
        kind: if to < from {
            EventKind::PriceCut
        } else {
            EventKind::PriceRaised
        },
        from_price: Some(from),
        to_price: Some(to),
        change_dollars: Some(to - from),
        change_percent: Some(percent(from, to)),
        ..Event::default()
    }
}

/// What differs between a sighting and the one it is compared with.
fn changes(before: &Observation, now: &Observation) -> Vec<Event> {
    let status_differs = before.status != now.status;
    let price_differs = before.asking_price != now.asking_price;
    if !status_differs && !price_differs {
        return vec![kind(EventKind::Unchanged)];
    }
    if !same_source(&before.source_name, &now.source_name) && before.observed_on == now.observed_on
    {
        return vec![Event {
            kind: EventKind::SourcesDiffer,
            from_status: Some(before.status.clone()),
            from_status_label: Some(before.status_label.clone()),
            to_status: Some(now.status.clone()),
            to_status_label: Some(now.status_label.clone()),
            from_price: before.asking_price,
            to_price: now.asking_price,
            ..Event::default()
        }];
    }
    let mut out = Vec::new();
    if status_differs {
        out.push(Event {
            kind: EventKind::StatusChanged,
            from_status: Some(before.status.clone()),
            from_status_label: Some(before.status_label.clone()),
            to_status: Some(now.status.clone()),
            to_status_label: Some(now.status_label.clone()),
            ..Event::default()
        });
    }
    match (before.asking_price, now.asking_price) {
        (Some(a), Some(b)) if a != b => out.push(price_event(a, b)),
        (None, Some(b)) => out.push(Event {
            kind: EventKind::PriceShown,
            to_price: Some(b),
            ..Event::default()
        }),
        (Some(a), None) => out.push(Event {
            kind: EventKind::PriceBlank,
            from_price: Some(a),
            ..Event::default()
        }),
        _ => {}
    }
    out
}

/// The events of a listing's first sighting: the first time the property was seen listed, or how
/// it follows the listing before it.
fn opening(earlier: Option<(&ListingView, &[Observation])>, first: &Observation) -> Vec<Event> {
    let Some((listing, sightings)) = earlier else {
        return vec![kind(EventKind::FirstSeen)];
    };
    // How the earlier listing was last seen on or before the day the new one was first seen.
    let Some(last) = sightings
        .iter()
        .rev()
        .find(|o| o.observed_on <= first.observed_on)
    else {
        return vec![kind(EventKind::FirstSeen)];
    };
    let event_kind = match last.status.as_str() {
        "expired" | "cancelled" | "withdrawn" => EventKind::Relisted,
        "sold" => EventKind::ListedAfterSale,
        _ => EventKind::NewListing,
    };
    let mut event = kind(event_kind);
    event.earlier = Some(EarlierListing {
        listing_id: listing.listing.id,
        listing_number: listing.listing.listing_number.clone(),
        status: last.status.clone(),
        status_label: last.status_label.clone(),
        last_seen_on: last.observed_on.clone(),
    });
    if event_kind != EventKind::ListedAfterSale {
        event.from_price = last.asking_price;
        event.to_price = first.asking_price;
        if let (Some(a), Some(b)) = (last.asking_price, first.asking_price) {
            event.change_dollars = Some(b - a);
            event.change_percent = Some(percent(a, b));
        }
    }
    vec![event]
}

fn chronological(observations: &[Observation]) -> Vec<Observation> {
    let mut v = observations.to_vec();
    v.sort_by(|a, b| (&a.observed_on, a.id).cmp(&(&b.observed_on, b.id)));
    v
}

/// Fills in `events` and `compared_with` on every sighting of every listing of one property.
pub(crate) fn classify(listings: &mut [ListingView]) {
    let timelines: Vec<Vec<Observation>> = listings
        .iter()
        .map(|l| chronological(&l.observations))
        .collect();

    // Listings in the order they were first seen. The one before a listing is what it follows.
    let mut order: Vec<usize> = (0..listings.len())
        .filter(|&i| !timelines[i].is_empty())
        .collect();
    order.sort_by_key(|&i| (timelines[i][0].observed_on.clone(), timelines[i][0].id));

    let mut results: HashMap<i64, (Vec<Event>, Option<ComparedWith>)> = HashMap::new();
    for (rank, &i) in order.iter().enumerate() {
        let timeline = &timelines[i];
        for (n, now) in timeline.iter().enumerate() {
            if n == 0 {
                let earlier = rank
                    .checked_sub(1)
                    .map(|r| (&listings[order[r]], timelines[order[r]].as_slice()));
                results.insert(now.id, (opening(earlier, now), None));
                continue;
            }
            // The latest earlier sighting from the same source, or else the one just before.
            let before = timeline[..n]
                .iter()
                .rev()
                .find(|o| same_source(&o.source_name, &now.source_name))
                .unwrap_or(&timeline[n - 1]);
            results.insert(
                now.id,
                (
                    changes(before, now),
                    Some(ComparedWith {
                        observation_id: before.id,
                        observed_on: before.observed_on.clone(),
                        source_name: before.source_name.clone(),
                    }),
                ),
            );
        }
    }

    for listing in listings.iter_mut() {
        for o in listing.observations.iter_mut() {
            if let Some((events, compared)) = results.remove(&o.id) {
                o.events = events;
                o.compared_with = compared;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listings::Listing;

    fn obs(
        id: i64,
        listing: i64,
        day: &str,
        status: &str,
        price: Option<i64>,
        source: &str,
    ) -> Observation {
        let label = crate::listings::status_label(status).to_string();
        Observation {
            id,
            listing_id: listing,
            observed_on: day.into(),
            status: status.into(),
            status_label: label,
            asking_price: price,
            source_name: source.into(),
            source_url: None,
            note: None,
            collection_method: "manual".into(),
            created_at: "2026-12-06T00:00:00Z".into(),
            created_by: None,
            events: Vec::new(),
            compared_with: None,
        }
    }

    /// A listing with its sightings, given in any order (the view holds them newest first).
    fn listing(id: i64, number: Option<&str>, mut sightings: Vec<Observation>) -> ListingView {
        sightings.sort_by(|a, b| (&b.observed_on, b.id).cmp(&(&a.observed_on, a.id)));
        ListingView {
            listing: Listing {
                id,
                property_id: 1,
                listing_number: number.map(String::from),
                collection_method: "manual".into(),
                created_at: "t".into(),
                created_by: None,
                mapped_at: "t".into(),
                mapped_by: None,
            },
            current: None,
            observations: sightings,
            moves: Vec::new(),
        }
    }

    fn find(listings: &[ListingView], id: i64) -> &Observation {
        listings
            .iter()
            .flat_map(|l| &l.observations)
            .find(|o| o.id == id)
            .unwrap()
    }

    fn kinds(o: &Observation) -> Vec<EventKind> {
        o.events.iter().map(|e| e.kind).collect()
    }

    #[test]
    fn the_first_sighting_is_first_seen_and_not_the_start_of_the_listing() {
        let mut l = vec![listing(
            1,
            Some("R1"),
            vec![obs(1, 1, "2026-12-01", "sold", Some(900_000), "Zealty")],
        )];
        classify(&mut l);
        let o = find(&l, 1);
        assert_eq!(kinds(o), [EventKind::FirstSeen]);
        assert_eq!(o.compared_with, None);
    }

    #[test]
    fn a_lower_price_on_the_same_listing_is_a_cut_and_never_a_relisting() {
        let mut l = vec![listing(
            1,
            Some("R1"),
            vec![
                obs(1, 1, "2026-12-01", "active", Some(949_000), "Zealty"),
                obs(2, 1, "2026-12-05", "active", Some(925_000), "Zealty"),
                obs(3, 1, "2026-12-08", "active", Some(975_000), "Zealty"),
            ],
        )];
        classify(&mut l);
        let cut = &find(&l, 2).events[0];
        assert_eq!(cut.kind, EventKind::PriceCut);
        assert_eq!(
            (
                cut.from_price,
                cut.to_price,
                cut.change_dollars,
                cut.change_percent
            ),
            (Some(949_000), Some(925_000), Some(-24_000), Some(-2.5))
        );
        let rise = &find(&l, 3).events[0];
        assert_eq!(rise.kind, EventKind::PriceRaised);
        assert_eq!(
            (rise.change_dollars, rise.change_percent),
            (Some(50_000), Some(5.4))
        );
        for id in [2, 3] {
            assert!(find(&l, id).events.iter().all(|e| e.earlier.is_none()));
        }
        let c = find(&l, 2).compared_with.as_ref().unwrap();
        assert_eq!(
            (c.observation_id, c.observed_on.as_str()),
            (1, "2026-12-01")
        );
    }

    #[test]
    fn an_unchanged_sighting_says_so() {
        let mut l = vec![listing(
            1,
            None,
            vec![
                obs(1, 1, "2026-12-01", "active", Some(1), "Zealty"),
                obs(2, 1, "2026-12-02", "active", Some(1), "Zealty"),
            ],
        )];
        classify(&mut l);
        assert_eq!(kinds(find(&l, 2)), [EventKind::Unchanged]);
    }

    #[test]
    fn a_status_and_a_price_can_change_together() {
        let mut l = vec![listing(
            1,
            None,
            vec![
                obs(1, 1, "2026-12-01", "pending", Some(925_000), "Zealty"),
                obs(2, 1, "2026-12-02", "withdrawn", None, "Zealty"),
            ],
        )];
        classify(&mut l);
        let o = find(&l, 2);
        assert_eq!(kinds(o), [EventKind::StatusChanged, EventKind::PriceBlank]);
        assert_eq!(
            (
                o.events[0].from_status.as_deref(),
                o.events[0].to_status.as_deref()
            ),
            (Some("pending"), Some("withdrawn"))
        );
        assert_eq!(o.events[0].to_status_label.as_deref(), Some("Withdrawn"));
        assert_eq!(o.events[1].from_price, Some(925_000));
    }

    #[test]
    fn a_missing_price_is_unknown_so_it_has_no_direction_or_amount() {
        let mut l = vec![listing(
            1,
            None,
            vec![
                obs(1, 1, "2026-12-01", "active", None, "Zealty"),
                obs(2, 1, "2026-12-02", "active", Some(925_000), "Zealty"),
                obs(3, 1, "2026-12-03", "active", None, "Zealty"),
            ],
        )];
        classify(&mut l);
        let shown = &find(&l, 2).events[0];
        assert_eq!(shown.kind, EventKind::PriceShown);
        assert_eq!((shown.from_price, shown.to_price), (None, Some(925_000)));
        let blank = &find(&l, 3).events[0];
        assert_eq!(blank.kind, EventKind::PriceBlank);
        for e in [shown, blank] {
            assert_eq!((e.change_dollars, e.change_percent), (None, None));
        }
    }

    #[test]
    fn two_sources_that_disagree_on_one_day_are_not_a_price_change() {
        let mut l = vec![listing(
            1,
            None,
            vec![
                obs(1, 1, "2026-12-01", "active", Some(949_000), "Zealty"),
                obs(2, 1, "2026-12-01", "active", Some(925_000), "REW"),
            ],
        )];
        classify(&mut l);
        let o = find(&l, 2);
        assert_eq!(kinds(o), [EventKind::SourcesDiffer]);
        assert_eq!(
            (
                o.events[0].from_price,
                o.events[0].to_price,
                o.events[0].change_dollars
            ),
            (Some(949_000), Some(925_000), None)
        );
        assert_eq!(o.compared_with.as_ref().unwrap().source_name, "Zealty");
    }

    #[test]
    fn a_source_is_compared_with_its_own_earlier_sightings_first() {
        let mut l = vec![listing(
            1,
            None,
            vec![
                obs(1, 1, "2026-12-01", "active", Some(949_000), "Zealty"),
                obs(2, 1, "2026-12-01", "active", Some(925_000), "REW"),
                // Zealty again, unchanged: that is no change on Zealty, not a rise from REW.
                obs(3, 1, "2026-12-02", "active", Some(949_000), " zealty "),
            ],
        )];
        classify(&mut l);
        let o = find(&l, 3);
        assert_eq!(kinds(o), [EventKind::Unchanged]);
        assert_eq!(o.compared_with.as_ref().unwrap().observation_id, 1);
    }

    #[test]
    fn a_new_source_on_a_later_day_is_compared_with_the_sighting_before_and_says_so() {
        let mut l = vec![listing(
            1,
            None,
            vec![
                obs(1, 1, "2026-12-01", "active", Some(949_000), "Zealty"),
                obs(2, 1, "2026-12-05", "active", Some(925_000), "REW"),
            ],
        )];
        classify(&mut l);
        let o = find(&l, 2);
        assert_eq!(kinds(o), [EventKind::PriceCut]);
        let c = o.compared_with.as_ref().unwrap();
        assert_eq!(
            (c.source_name.as_str(), c.observed_on.as_str()),
            ("Zealty", "2026-12-01")
        );
    }

    #[test]
    fn a_second_listing_after_an_ended_one_is_a_relisting_with_its_price_move() {
        for ended in ["expired", "cancelled", "withdrawn"] {
            let mut l = vec![
                listing(
                    1,
                    Some("R1"),
                    vec![
                        obs(1, 1, "2026-06-01", "active", Some(1_100_000), "Zealty"),
                        obs(2, 1, "2026-09-01", ended, Some(1_000_000), "Zealty"),
                    ],
                ),
                listing(
                    2,
                    Some("R2"),
                    vec![obs(3, 2, "2026-12-06", "active", Some(949_000), "Zealty")],
                ),
            ];
            classify(&mut l);
            let e = &find(&l, 3).events[0];
            assert_eq!(e.kind, EventKind::Relisted, "{ended}");
            let earlier = e.earlier.as_ref().unwrap();
            assert_eq!(earlier.listing_number.as_deref(), Some("R1"));
            assert_eq!(
                (earlier.status.as_str(), earlier.last_seen_on.as_str()),
                (ended, "2026-09-01")
            );
            assert_eq!(
                (e.from_price, e.to_price, e.change_dollars, e.change_percent),
                (Some(1_000_000), Some(949_000), Some(-51_000), Some(-5.1))
            );
            // The first listing is untouched by what came after it.
            assert_eq!(kinds(find(&l, 1)), [EventKind::FirstSeen]);
        }
    }

    #[test]
    fn a_listing_after_a_sale_is_not_a_relisting_and_carries_no_price_move() {
        let mut l = vec![
            listing(
                1,
                Some("R1"),
                vec![obs(1, 1, "2020-05-01", "sold", Some(700_000), "Zealty")],
            ),
            listing(
                2,
                Some("R2"),
                vec![obs(2, 2, "2026-12-06", "active", Some(949_000), "Zealty")],
            ),
        ];
        classify(&mut l);
        let e = &find(&l, 2).events[0];
        assert_eq!(e.kind, EventKind::ListedAfterSale);
        assert_eq!(
            (e.from_price, e.to_price, e.change_dollars),
            (None, None, None)
        );
    }

    #[test]
    fn a_second_listing_while_the_first_was_last_seen_active_is_only_a_new_listing() {
        let mut l = vec![
            listing(
                1,
                Some("R1"),
                vec![obs(1, 1, "2026-11-01", "active", Some(1_000_000), "Zealty")],
            ),
            listing(
                2,
                Some("R2"),
                vec![obs(2, 2, "2026-12-06", "active", Some(1_000_000), "REW")],
            ),
        ];
        classify(&mut l);
        let e = &find(&l, 2).events[0];
        assert_eq!(e.kind, EventKind::NewListing);
        assert_eq!(e.earlier.as_ref().unwrap().status, "active");
        assert_eq!(
            e.change_dollars,
            Some(0),
            "the same price on both, known on both"
        );
    }

    #[test]
    fn a_relisting_with_an_unknown_price_has_no_amount() {
        let mut l = vec![
            listing(
                1,
                None,
                vec![obs(1, 1, "2026-06-01", "expired", None, "Zealty")],
            ),
            listing(
                2,
                None,
                vec![obs(2, 2, "2026-12-06", "active", Some(949_000), "Zealty")],
            ),
        ];
        classify(&mut l);
        let e = &find(&l, 2).events[0];
        assert_eq!(e.kind, EventKind::Relisted);
        assert_eq!((e.from_price, e.to_price), (None, Some(949_000)));
        assert_eq!((e.change_dollars, e.change_percent), (None, None));
        assert_eq!(e.earlier.as_ref().unwrap().listing_number, None);
    }

    #[test]
    fn the_earlier_listing_is_read_as_it_was_on_the_day_the_new_one_was_first_seen() {
        // R1 was seen withdrawn on Sep 1, but it was seen active again on Dec 20, after R2 began.
        let mut l = vec![
            listing(
                1,
                Some("R1"),
                vec![
                    obs(1, 1, "2026-06-01", "active", Some(1_000_000), "Zealty"),
                    obs(2, 1, "2026-09-01", "withdrawn", Some(1_000_000), "Zealty"),
                    obs(3, 1, "2026-12-20", "active", Some(990_000), "Zealty"),
                ],
            ),
            listing(
                2,
                Some("R2"),
                vec![obs(4, 2, "2026-12-06", "active", Some(949_000), "Zealty")],
            ),
        ];
        classify(&mut l);
        let e = &find(&l, 4).events[0];
        assert_eq!(e.kind, EventKind::Relisted);
        assert_eq!(e.earlier.as_ref().unwrap().last_seen_on, "2026-09-01");
        // R1's own later sighting is still a change to R1.
        assert_eq!(
            kinds(find(&l, 3)),
            [EventKind::StatusChanged, EventKind::PriceCut]
        );
    }

    #[test]
    fn listings_follow_each_other_in_the_order_they_were_first_seen_not_the_order_typed() {
        // R3 was typed first (lowest ids) but was seen last.
        let mut l = vec![
            listing(
                3,
                Some("R3"),
                vec![obs(1, 3, "2026-12-06", "active", Some(900_000), "Zealty")],
            ),
            listing(
                1,
                Some("R1"),
                vec![obs(
                    2,
                    1,
                    "2026-01-01",
                    "expired",
                    Some(1_000_000),
                    "Zealty",
                )],
            ),
            listing(
                2,
                Some("R2"),
                vec![obs(3, 2, "2026-06-01", "expired", Some(950_000), "Zealty")],
            ),
        ];
        classify(&mut l);
        assert_eq!(kinds(find(&l, 2)), [EventKind::FirstSeen]);
        let second = &find(&l, 3).events[0];
        assert_eq!(
            second.earlier.as_ref().unwrap().listing_number.as_deref(),
            Some("R1")
        );
        let third = &find(&l, 1).events[0];
        assert_eq!(
            third.earlier.as_ref().unwrap().listing_number.as_deref(),
            Some("R2")
        );
    }

    #[test]
    fn an_old_sighting_typed_late_is_placed_by_its_day() {
        // Id 3 was recorded last but was seen between the other two.
        let mut l = vec![listing(
            1,
            None,
            vec![
                obs(1, 1, "2026-12-01", "active", Some(975_000), "Zealty"),
                obs(2, 1, "2026-12-05", "active", Some(925_000), "Zealty"),
                obs(3, 1, "2026-12-03", "active", Some(949_000), "Zealty"),
            ],
        )];
        classify(&mut l);
        assert_eq!(
            find(&l, 3).compared_with.as_ref().unwrap().observation_id,
            1
        );
        assert_eq!(
            find(&l, 2).compared_with.as_ref().unwrap().observation_id,
            3
        );
        assert_eq!(find(&l, 2).events[0].change_dollars, Some(-24_000));
        assert_eq!(find(&l, 3).events[0].change_dollars, Some(-26_000));
    }

    #[test]
    fn a_property_with_no_listing_has_nothing_to_classify() {
        let mut l: Vec<ListingView> = Vec::new();
        classify(&mut l);
    }

    #[test]
    fn only_price_and_status_changes_are_changes_to_a_listing() {
        use EventKind::*;
        for k in [PriceCut, PriceRaised, PriceShown, PriceBlank, StatusChanged] {
            assert!(k.is_change(), "{k:?}");
        }
        for k in [
            FirstSeen,
            Relisted,
            ListedAfterSale,
            NewListing,
            SourcesDiffer,
            Unchanged,
        ] {
            assert!(!k.is_change(), "{k:?}");
        }
    }
}
