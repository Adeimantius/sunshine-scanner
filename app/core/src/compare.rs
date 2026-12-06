//! Comparing figures from different sources (ticket #07, PRD 6.1).
//!
//! The rules, in the order they matter:
//!
//! * **Never combine, never pick.** Each source's value stays separate. Entries are listed
//!   alphabetically by source name, never by value or trust, so the order cannot suggest a favourite.
//! * **Comparable means identical in every way that matters:** same measure, unit, price meaning,
//!   property scope, geography and period, with the period dated the same way. If anything differs
//!   the figures are *not comparable*: no difference is calculated, and the reasons are given.
//! * **The difference has one definition**, stated with the number: the highest value minus the
//!   lowest, in the metric's own unit, and that spread as a share of the lowest value.
//! * **Stale or missing values are left out** of the difference and listed as such.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::freshness::Freshness;

/// A count this small is too thin for a percentage to mean anything (as on the Market page).
pub const MIN_BASE_FOR_PERCENT: f64 = 20.0;

pub const VARIANCE_DEFINITION: &str = "The spread is the highest value minus the lowest, in the same unit as the values. \
     The percentage is that spread as a share of the lowest value. It shows how far apart the sources are. \
     It is not a corrected or preferred value.";

/// What a figure is a figure of. Two figures can be compared only if these all match.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Scope {
    /// One of the five dashboard measures, for example `sales_volume`.
    pub measure: String,
    pub unit: String,
    /// `asking`, `benchmark`, `sold` or `not_a_price`.
    pub price_meaning: String,
    /// What the figure counts or prices, as a code. Not compared across different codes.
    pub scope_code: String,
    pub scope_label: String,
    /// How the period is dated, as a code such as `registration_month`.
    pub period_basis: String,
    /// The period the value covers, for example `2025` or `January to October 2026`.
    pub period_label: String,
    /// `community` or `regional`.
    pub geography_kind: String,
    pub geography_label: String,
}

/// One source's value, as handed to the comparison.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub source_id: String,
    pub source_name: String,
    pub source_url: String,
    pub trust_label: String,
    pub collection_method: String,
    pub metric_key: String,
    pub metric_label: String,
    /// `None` when the source withheld the value or it cannot be given.
    pub value: Option<f64>,
    pub collected_at: Option<String>,
    pub freshness: Option<Freshness>,
    pub age_days: Option<i64>,
    pub scope: Scope,
}

/// The attributes that must match for two figures to be comparable.
fn key(s: &Scope) -> (String, String, String, String, String, String, String) {
    (
        s.unit.clone(),
        s.price_meaning.clone(),
        s.scope_code.clone(),
        s.period_basis.clone(),
        s.period_label.clone(),
        s.geography_kind.clone(),
        s.geography_label.clone(),
    )
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Entry {
    pub source_id: String,
    pub source_name: String,
    pub source_url: String,
    pub trust_label: String,
    pub collection_method: String,
    pub metric_key: String,
    pub metric_label: String,
    pub value: Option<f64>,
    pub collected_at: Option<String>,
    pub freshness: Option<Freshness>,
    pub age_days: Option<i64>,
    /// Why this entry is not in the difference, when it is not. Empty when it is.
    pub left_out: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VarianceEnd {
    pub source_name: String,
    pub value: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Variance {
    pub lowest: VarianceEnd,
    pub highest: VarianceEnd,
    /// Highest minus lowest, in `unit`.
    pub spread: f64,
    /// The spread as a percentage of the lowest value. Absent when that would mislead.
    pub percent_of_lowest: Option<f64>,
    pub unit: String,
    /// How many sources went into it.
    pub sources: usize,
    pub definition: &'static str,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Group {
    pub scope: Scope,
    pub entries: Vec<Entry>,
    /// Present only when at least two different sources have a current value.
    pub variance: Option<Variance>,
    /// Why there is no difference even though more than one source reports this, if so.
    pub variance_note: Option<String>,
}

impl Group {
    pub fn source_count(&self) -> usize {
        self.entries
            .iter()
            .map(|e| &e.source_id)
            .collect::<BTreeSet<_>>()
            .len()
    }

    pub fn is_comparable(&self) -> bool {
        self.source_count() >= 2
    }
}

/// Two sources' figures that look alike but cannot be compared, and why.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Mismatch {
    pub first: MismatchSide,
    pub second: MismatchSide,
    pub reasons: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MismatchSide {
    pub source_name: String,
    pub metric_label: String,
    pub scope_label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Comparison {
    pub measure: String,
    pub groups: Vec<Group>,
    pub mismatches: Vec<Mismatch>,
    /// The distinct sources that report anything for this measure, alphabetically.
    pub sources: Vec<String>,
    /// True when at least one group has two or more sources.
    pub has_comparable: bool,
}

fn is_count(price_meaning: &str) -> bool {
    price_meaning == "not_a_price"
}

/// The one definition of the difference. `values` are `(source name, value)` for sources with a
/// current value; at least two are required.
pub fn variance(values: &[(String, f64)], unit: &str, price_meaning: &str) -> Option<Variance> {
    if values.len() < 2 {
        return None;
    }
    // Ties go to the alphabetically first source, so the result never depends on input order.
    let mut sorted: Vec<&(String, f64)> = values.iter().collect();
    sorted.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    let lowest = sorted.first()?;
    let highest = sorted.last()?;
    let spread = highest.1 - lowest.1;
    let enough = lowest.1 > 0.0 && (!is_count(price_meaning) || lowest.1 >= MIN_BASE_FOR_PERCENT);
    Some(Variance {
        lowest: VarianceEnd {
            source_name: lowest.0.clone(),
            value: lowest.1,
        },
        highest: VarianceEnd {
            source_name: highest.0.clone(),
            value: highest.1,
        },
        spread,
        percent_of_lowest: enough.then(|| spread * 100.0 / lowest.1),
        unit: unit.to_string(),
        sources: values.len(),
        definition: VARIANCE_DEFINITION,
    })
}

fn price_words(code: &str) -> &str {
    match code {
        "asking" => "an asking price",
        "benchmark" => "a benchmark price (an index)",
        "sold" => "a sold price",
        "not_a_price" => "a count, not a price",
        other => other,
    }
}

pub fn period_basis_words(code: &str) -> &str {
    match code {
        "registration_month" => "the month a transfer was registered",
        "contract_month" => "the month a sale was agreed",
        "listing_date" => "the date a listing was seen",
        "benchmark_month" => "the month of the benchmark",
        other => other,
    }
}

fn geography_words(kind: &str) -> &str {
    match kind {
        "regional" => "a region",
        _ => "a community",
    }
}

/// Everything that stops two figures being compared, in words. Empty means they can be.
pub fn mismatch_reasons(a: &Candidate, b: &Candidate) -> Vec<String> {
    let (x, y) = (&a.scope, &b.scope);
    let mut out = Vec::new();
    if x.geography_kind != y.geography_kind || x.geography_label != y.geography_label {
        out.push(format!(
            "They cover different places: {} covers {} ({}); {} covers {} ({}).",
            a.source_name,
            x.geography_label,
            geography_words(&x.geography_kind),
            b.source_name,
            y.geography_label,
            geography_words(&y.geography_kind),
        ));
    }
    if x.scope_code != y.scope_code {
        out.push(format!(
            "They count different things: {} reports {}; {} reports {}.",
            a.source_name, x.scope_label, b.source_name, y.scope_label
        ));
    }
    if x.price_meaning != y.price_meaning {
        out.push(format!(
            "They mean different kinds of figure: {} is {}; {} is {}.",
            a.source_name,
            price_words(&x.price_meaning),
            b.source_name,
            price_words(&y.price_meaning)
        ));
    }
    if x.unit != y.unit {
        out.push(format!(
            "They use different units: {} reports {}; {} reports {}.",
            a.source_name, x.unit, b.source_name, y.unit
        ));
    }
    if x.period_basis != y.period_basis {
        out.push(format!(
            "They date each figure differently: {} by {}; {} by {}. The same month is not the same set of events.",
            a.source_name, period_basis_words(&x.period_basis), b.source_name, period_basis_words(&y.period_basis)
        ));
    }
    if x.period_label != y.period_label {
        out.push(format!(
            "They cover different periods: {} covers {}; {} covers {}.",
            a.source_name, x.period_label, b.source_name, y.period_label
        ));
    }
    out
}

fn entry_of(c: &Candidate, left_out: Option<String>) -> Entry {
    Entry {
        source_id: c.source_id.clone(),
        source_name: c.source_name.clone(),
        source_url: c.source_url.clone(),
        trust_label: c.trust_label.clone(),
        collection_method: c.collection_method.clone(),
        metric_key: c.metric_key.clone(),
        metric_label: c.metric_label.clone(),
        value: c.value,
        collected_at: c.collected_at.clone(),
        freshness: c.freshness,
        age_days: c.age_days,
        left_out,
    }
}

fn left_out_reason(c: &Candidate) -> Option<String> {
    if c.value.is_none() {
        return Some("Not available, so it is left out of the difference.".into());
    }
    if c.freshness == Some(Freshness::Stale) {
        return Some(
            "Stale (collected over 90 days ago), so it is left out of the difference.".into(),
        );
    }
    None
}

/// Compares the candidates for one measure. They may differ in scope, and the result says so.
pub fn compare(measure: &str, candidates: &[Candidate]) -> Comparison {
    // Partition by everything that must match.
    let mut partitions: Vec<(_, Vec<&Candidate>)> = Vec::new();
    for c in candidates {
        let k = key(&c.scope);
        match partitions.iter_mut().find(|(pk, _)| *pk == k) {
            Some((_, members)) => members.push(c),
            None => partitions.push((k, vec![c])),
        }
    }
    // A stable order that does not depend on the order the sources arrived in.
    partitions.sort_by(|a, b| a.0.cmp(&b.0));

    let mut groups = Vec::new();
    for (_, mut members) in partitions.clone() {
        members.sort_by(|a, b| {
            a.source_name
                .cmp(&b.source_name)
                .then_with(|| a.metric_label.cmp(&b.metric_label))
        });
        let entries: Vec<Entry> = members
            .iter()
            .map(|c| entry_of(c, left_out_reason(c)))
            .collect();
        let first = members[0];
        let usable: Vec<(String, f64)> = members
            .iter()
            .filter(|c| left_out_reason(c).is_none())
            .filter_map(|c| c.value.map(|v| (c.source_name.clone(), v)))
            .collect();
        let distinct_usable = usable.iter().map(|(n, _)| n).collect::<BTreeSet<_>>().len();
        let distinct_all = members
            .iter()
            .map(|c| &c.source_id)
            .collect::<BTreeSet<_>>()
            .len();

        let (var, note) = if distinct_usable >= 2 {
            (
                variance(&usable, &first.scope.unit, &first.scope.price_meaning),
                None,
            )
        } else if distinct_all >= 2 {
            (
                None,
                Some(
                    "Fewer than two sources have a current value, so no difference is calculated."
                        .to_string(),
                ),
            )
        } else {
            (None, None)
        };
        groups.push(Group {
            scope: first.scope.clone(),
            entries,
            variance: var,
            variance_note: note,
        });
    }

    // Different sources whose figures look alike but do not share a group.
    let mut mismatches = Vec::new();
    let mut seen_pairs: BTreeSet<(String, String, String, String)> = BTreeSet::new();
    let mut ordered: Vec<&Candidate> = candidates.iter().collect();
    ordered.sort_by(|a, b| (&a.source_name, &a.metric_key).cmp(&(&b.source_name, &b.metric_key)));
    for (i, a) in ordered.iter().enumerate() {
        for b in &ordered[i + 1..] {
            if a.source_id == b.source_id || key(&a.scope) == key(&b.scope) {
                continue;
            }
            let reasons = mismatch_reasons(a, b);
            if reasons.is_empty() {
                continue;
            }
            let id = (
                a.source_id.clone(),
                a.metric_key.clone(),
                b.source_id.clone(),
                b.metric_key.clone(),
            );
            if seen_pairs.insert(id) {
                mismatches.push(Mismatch {
                    first: MismatchSide {
                        source_name: a.source_name.clone(),
                        metric_label: a.metric_label.clone(),
                        scope_label: a.scope.scope_label.clone(),
                    },
                    second: MismatchSide {
                        source_name: b.source_name.clone(),
                        metric_label: b.metric_label.clone(),
                        scope_label: b.scope.scope_label.clone(),
                    },
                    reasons,
                });
            }
        }
    }

    let mut sources: Vec<String> = candidates
        .iter()
        .map(|c| c.source_name.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    sources.sort();
    let has_comparable = groups.iter().any(Group::is_comparable);
    Comparison {
        measure: measure.to_string(),
        groups,
        mismatches,
        sources,
        has_comparable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope() -> Scope {
        Scope {
            measure: "sales_volume".into(),
            unit: "sales".into(),
            price_meaning: "not_a_price".into(),
            scope_code: "detached_any_lot".into(),
            scope_label: "Detached homes, any lot size".into(),
            period_basis: "contract_month".into(),
            period_label: "2025".into(),
            geography_kind: "community".into(),
            geography_label: "Town of Gibsons".into(),
        }
    }

    fn cand(source: &str, value: Option<f64>) -> Candidate {
        Candidate {
            source_id: source.to_lowercase().replace(' ', "-"),
            source_name: source.into(),
            source_url: format!("https://example.test/{source}"),
            trust_label: "Highly trusted".into(),
            collection_method: "automated".into(),
            metric_key: format!("{source}.sales"),
            metric_label: "Sales".into(),
            value,
            collected_at: Some("2026-12-05T17:00:00Z".into()),
            freshness: Some(Freshness::Fresh),
            age_days: Some(2),
            scope: scope(),
        }
    }

    fn with(mut c: Candidate, f: impl FnOnce(&mut Scope)) -> Candidate {
        f(&mut c.scope);
        c
    }

    // ---- the difference ------------------------------------------------------------------------

    #[test]
    fn two_comparable_sources_are_shown_separately_with_one_defined_difference() {
        let c = compare(
            "sales_volume",
            &[cand("Source B", Some(118.0)), cand("Source A", Some(130.0))],
        );
        assert!(c.has_comparable);
        assert_eq!(c.groups.len(), 1);
        let g = &c.groups[0];
        assert_eq!(g.entries.len(), 2, "both values kept, neither merged");
        assert_eq!(
            g.entries.iter().map(|e| e.value).collect::<Vec<_>>(),
            vec![Some(130.0), Some(118.0)]
        );
        let v = g.variance.as_ref().unwrap();
        assert_eq!(
            (v.lowest.source_name.as_str(), v.lowest.value),
            ("Source B", 118.0)
        );
        assert_eq!(
            (v.highest.source_name.as_str(), v.highest.value),
            ("Source A", 130.0)
        );
        assert_eq!(v.spread, 12.0);
        assert!(
            (v.percent_of_lowest.unwrap() - 10.169491525).abs() < 1e-6,
            "12 / 118"
        );
        assert_eq!(v.unit, "sales");
        assert!(v.definition.contains("highest value minus the lowest"));
        assert!(v.definition.contains("not a corrected or preferred value"));
    }

    #[test]
    fn the_listing_order_never_follows_value_or_trust() {
        let mut high = cand("Zeta", Some(500.0));
        high.trust_label = "Highly trusted".into();
        let mut low = cand("Alpha", Some(100.0));
        low.trust_label = "Questionable".into();
        let c = compare("sales_volume", &[high.clone(), low.clone()]);
        let names: Vec<_> = c.groups[0]
            .entries
            .iter()
            .map(|e| e.source_name.as_str())
            .collect();
        assert_eq!(
            names,
            vec!["Alpha", "Zeta"],
            "alphabetical, so the order suggests no favourite"
        );
        let swapped = compare("sales_volume", &[low, high]);
        assert_eq!(
            c, swapped,
            "the result does not depend on the order the sources arrive in"
        );
    }

    #[test]
    fn three_sources_give_the_spread_between_the_extremes_and_no_middle_value() {
        let c = compare(
            "sales_volume",
            &[
                cand("A", Some(100.0)),
                cand("B", Some(130.0)),
                cand("C", Some(110.0)),
            ],
        );
        let v = c.groups[0].variance.as_ref().unwrap();
        assert_eq!(
            (v.lowest.value, v.highest.value, v.spread, v.sources),
            (100.0, 130.0, 30.0, 3)
        );
        assert_eq!(c.groups[0].entries.len(), 3, "all three stay visible");
    }

    #[test]
    fn identical_values_are_a_spread_of_zero_not_a_missing_difference() {
        let c = compare(
            "sales_volume",
            &[cand("A", Some(100.0)), cand("B", Some(100.0))],
        );
        let v = c.groups[0].variance.as_ref().unwrap();
        assert_eq!((v.spread, v.percent_of_lowest), (0.0, Some(0.0)));
    }

    #[test]
    fn a_percentage_is_withheld_when_the_lowest_count_is_too_small_or_zero() {
        let small = variance(
            &[("A".into(), 4.0), ("B".into(), 9.0)],
            "sales",
            "not_a_price",
        )
        .unwrap();
        assert_eq!((small.spread, small.percent_of_lowest), (5.0, None));
        let zero = variance(
            &[("A".into(), 0.0), ("B".into(), 9.0)],
            "sales",
            "not_a_price",
        )
        .unwrap();
        assert_eq!(zero.percent_of_lowest, None);
        let at_threshold = variance(
            &[("A".into(), 20.0), ("B".into(), 25.0)],
            "sales",
            "not_a_price",
        )
        .unwrap();
        assert_eq!(at_threshold.percent_of_lowest, Some(25.0));
        // The count threshold does not apply to prices or other measures.
        let price = variance(
            &[("A".into(), 5.0), ("B".into(), 10.0)],
            "dollars",
            "asking",
        )
        .unwrap();
        assert_eq!(price.percent_of_lowest, Some(100.0));
    }

    #[test]
    fn ties_do_not_depend_on_input_order() {
        let a = variance(
            &[("Y".into(), 10.0), ("X".into(), 10.0), ("Z".into(), 30.0)],
            "u",
            "asking",
        )
        .unwrap();
        let b = variance(
            &[("Z".into(), 30.0), ("X".into(), 10.0), ("Y".into(), 10.0)],
            "u",
            "asking",
        )
        .unwrap();
        assert_eq!(a, b);
        assert_eq!(a.lowest.source_name, "X");
    }

    #[test]
    fn fewer_than_two_values_have_no_variance() {
        assert!(variance(&[], "u", "asking").is_none());
        assert!(variance(&[("A".into(), 1.0)], "u", "asking").is_none());
    }

    // ---- a single source ------------------------------------------------------------------------

    #[test]
    fn one_source_has_nothing_to_compare_and_no_invented_difference() {
        let c = compare("sales_volume", &[cand("Only", Some(57.0))]);
        assert!(!c.has_comparable);
        assert_eq!(c.sources, vec!["Only"]);
        assert!(c.groups[0].variance.is_none());
        assert!(c.groups[0].variance_note.is_none());
        assert!(c.mismatches.is_empty());
    }

    #[test]
    fn no_candidates_gives_an_empty_comparison() {
        let c = compare("sales_volume", &[]);
        assert!(
            c.groups.is_empty()
                && c.mismatches.is_empty()
                && c.sources.is_empty()
                && !c.has_comparable
        );
    }

    // ---- not comparable -------------------------------------------------------------------------------------

    fn assert_not_comparable(other: Candidate, expected_reason: &str) {
        let c = compare("sales_volume", &[cand("A", Some(100.0)), other]);
        assert!(
            !c.has_comparable,
            "figures that differ must not be compared"
        );
        assert_eq!(c.groups.len(), 2, "each keeps its own group");
        assert!(
            c.groups.iter().all(|g| g.variance.is_none()),
            "no difference is calculated"
        );
        assert_eq!(c.mismatches.len(), 1);
        let reasons = c.mismatches[0].reasons.join(" ");
        assert!(reasons.contains(expected_reason), "{reasons}");
    }

    #[test]
    fn a_different_property_scope_is_not_comparable() {
        assert_not_comparable(
            with(cand("B", Some(120.0)), |s| {
                s.scope_code = "all_property_types".into();
                s.scope_label = "All property types".into();
            }),
            "They count different things: A reports Detached homes, any lot size; B reports All property types.",
        );
    }

    #[test]
    fn a_different_kind_of_price_is_not_comparable() {
        assert_not_comparable(
            with(cand("B", Some(120.0)), |s| {
                s.price_meaning = "asking".into()
            }),
            "A is a count, not a price; B is an asking price.",
        );
        assert_not_comparable(
            with(cand("B", Some(120.0)), |s| {
                s.price_meaning = "benchmark".into()
            }),
            "B is a benchmark price (an index)",
        );
    }

    #[test]
    fn a_different_unit_is_not_comparable() {
        assert_not_comparable(
            with(cand("B", Some(120.0)), |s| s.unit = "dollars".into()),
            "A reports sales; B reports dollars.",
        );
    }

    #[test]
    fn dating_the_period_differently_is_not_comparable_even_for_the_same_year() {
        assert_not_comparable(
            with(cand("B", Some(120.0)), |s| {
                s.period_basis = "registration_month".into()
            }),
            "A by the month a sale was agreed; B by the month a transfer was registered.",
        );
    }

    #[test]
    fn a_different_period_is_not_comparable() {
        assert_not_comparable(
            with(cand("B", Some(120.0)), |s| {
                s.period_label = "January to October 2026".into()
            }),
            "A covers 2025; B covers January to October 2026.",
        );
    }

    #[test]
    fn a_regional_series_is_not_comparable_with_a_community_series() {
        assert_not_comparable(
            with(cand("B", Some(120.0)), |s| {
                s.geography_kind = "regional".into();
                s.geography_label = "Sunshine Coast".into();
            }),
            "A covers Town of Gibsons (a community); B covers Sunshine Coast (a region).",
        );
    }

    #[test]
    fn every_difference_is_listed_not_just_the_first() {
        let c = compare(
            "sales_volume",
            &[
                cand("A", Some(100.0)),
                with(cand("B", Some(120.0)), |s| {
                    s.scope_code = "all_property_types".into();
                    s.price_meaning = "sold".into();
                    s.period_basis = "registration_month".into();
                }),
            ],
        );
        assert_eq!(c.mismatches[0].reasons.len(), 3);
    }

    #[test]
    fn two_figures_from_one_source_with_different_scopes_are_not_reported_as_a_mismatch() {
        let a = cand("Only", Some(57.0));
        let mut b = cand("Only", Some(109.0));
        b.metric_key = "only.all".into();
        b.scope.scope_code = "all_property_types".into();
        let c = compare("sales_volume", &[a, b]);
        assert_eq!(c.groups.len(), 2);
        assert!(
            c.mismatches.is_empty(),
            "that is one source describing two scopes, not two sources disagreeing"
        );
    }

    #[test]
    fn a_comparable_pair_and_a_third_that_does_not_match_are_handled_together() {
        let c = compare(
            "sales_volume",
            &[
                cand("A", Some(100.0)),
                cand("B", Some(110.0)),
                with(cand("C", Some(900.0)), |s| {
                    s.scope_code = "all_property_types".into()
                }),
            ],
        );
        assert!(c.has_comparable);
        let comparable: Vec<_> = c.groups.iter().filter(|g| g.is_comparable()).collect();
        assert_eq!(comparable.len(), 1);
        assert_eq!(
            comparable[0].variance.as_ref().unwrap().spread,
            10.0,
            "C's different figure is not in it"
        );
        assert_eq!(c.mismatches.len(), 2, "C is reported against both A and B");
    }

    // ---- stale and missing values ------------------------------------------------------------------------

    #[test]
    fn a_stale_value_is_shown_but_left_out_of_the_difference() {
        let mut stale = cand("B", Some(200.0));
        stale.freshness = Some(Freshness::Stale);
        stale.age_days = Some(200);
        let c = compare(
            "sales_volume",
            &[cand("A", Some(100.0)), stale, cand("C", Some(110.0))],
        );
        let g = &c.groups[0];
        assert_eq!(g.entries.len(), 3, "the stale value is still listed");
        let b = g.entries.iter().find(|e| e.source_name == "B").unwrap();
        assert!(b.left_out.as_ref().unwrap().contains("Stale"));
        let v = g.variance.as_ref().unwrap();
        assert_eq!((v.highest.value, v.spread, v.sources), (110.0, 10.0, 2));
    }

    #[test]
    fn a_missing_value_is_listed_as_not_available_and_never_counted_as_zero() {
        let c = compare(
            "sales_volume",
            &[
                cand("A", Some(100.0)),
                cand("B", None),
                cand("C", Some(140.0)),
            ],
        );
        let g = &c.groups[0];
        let b = g.entries.iter().find(|e| e.source_name == "B").unwrap();
        assert!(b.value.is_none());
        assert!(b.left_out.as_ref().unwrap().contains("Not available"));
        let v = g.variance.as_ref().unwrap();
        assert_eq!(v.lowest.value, 100.0, "no zero was invented for B");
    }

    #[test]
    fn if_only_one_current_value_remains_there_is_no_difference_and_the_reason_is_given() {
        let mut stale = cand("B", Some(200.0));
        stale.freshness = Some(Freshness::Stale);
        let c = compare("sales_volume", &[cand("A", Some(100.0)), stale]);
        let g = &c.groups[0];
        assert!(g.is_comparable(), "two sources report it");
        assert!(g.variance.is_none());
        assert!(
            g.variance_note
                .as_ref()
                .unwrap()
                .contains("Fewer than two sources have a current value")
        );

        let c = compare("sales_volume", &[cand("A", Some(100.0)), cand("B", None)]);
        assert!(c.groups[0].variance.is_none());
        assert!(c.groups[0].variance_note.is_some());
    }

    #[test]
    fn aging_data_is_still_compared_but_keeps_its_grade() {
        let mut aging = cand("B", Some(120.0));
        aging.freshness = Some(Freshness::Aging);
        aging.age_days = Some(60);
        let c = compare("sales_volume", &[cand("A", Some(100.0)), aging]);
        let b = c.groups[0]
            .entries
            .iter()
            .find(|e| e.source_name == "B")
            .unwrap();
        assert!(b.left_out.is_none());
        assert_eq!(b.freshness, Some(Freshness::Aging));
        assert!(c.groups[0].variance.is_some());
    }

    #[test]
    fn one_source_reporting_twice_in_a_group_does_not_count_as_a_comparison() {
        let a = cand("Only", Some(100.0));
        let mut b = cand("Only", Some(120.0));
        b.metric_key = "only.other".into();
        b.metric_label = "Other".into();
        let c = compare("sales_volume", &[a, b]);
        assert!(!c.has_comparable);
        assert!(c.groups[0].variance.is_none());
    }

    #[test]
    fn each_entry_carries_what_a_reader_needs_to_check_it() {
        let c = compare(
            "sales_volume",
            &[cand("A", Some(100.0)), cand("B", Some(110.0))],
        );
        let e = &c.groups[0].entries[0];
        assert_eq!(e.source_url, "https://example.test/A");
        assert_eq!(e.trust_label, "Highly trusted");
        assert_eq!(e.collection_method, "automated");
        assert_eq!(e.collected_at.as_deref(), Some("2026-12-05T17:00:00Z"));
        assert_eq!(e.age_days, Some(2));
        assert_eq!(c.groups[0].scope.period_label, "2025");
        assert_eq!(c.groups[0].scope.geography_label, "Town of Gibsons");
    }
}
