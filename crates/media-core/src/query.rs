//! Filtering, sorting, searching and facet counts over works.
//!
//! This runs in memory on the list a [`Store`](crate::store::Store) returns,
//! so every storage backend gets exactly the same behaviour.

use serde::Serialize;

use crate::model::{Category, Format, Work, storefront_label};
use crate::search::{self, Field};

/// Physical or digital ownership.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ownership {
    Physical,
    Digital,
}

impl Ownership {
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "physical" => Some(Self::Physical),
            "digital" => Some(Self::Digital),
            _ => None,
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Physical => "physical",
            Self::Digital => "digital",
        }
    }
}

/// Result orderings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Relevance,
    Title,
    Newest,
    Year,
}

impl Sort {
    pub const ALL: [Self; 4] = [Self::Relevance, Self::Title, Self::Newest, Self::Year];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Relevance => "relevance",
            Self::Title => "title",
            Self::Newest => "newest",
            Self::Year => "year",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Relevance => "Best match (when searching)",
            Self::Title => "Title (A to Z)",
            Self::Newest => "Recently added",
            Self::Year => "Year (newest first)",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }
}

/// What to show. Empty fields mean "any".
#[derive(Clone, Debug, Default)]
pub struct WorkQuery {
    pub text: String,
    pub category: Option<Category>,
    pub format: Option<Format>,
    pub platform: Option<String>,
    pub storefront: Option<String>,
    pub genre: Option<String>,
    pub ownership: Option<Ownership>,
    /// Only titles with a copy that has SDH subtitles or captions.
    pub captions: bool,
    /// Only titles with a copy that has audio description.
    pub audio_description: bool,
    /// `None` picks relevance when searching and title otherwise.
    pub sort: Option<Sort>,
}

impl WorkQuery {
    pub fn is_filtered(&self) -> bool {
        !self.text.trim().is_empty()
            || self.category.is_some()
            || self.format.is_some()
            || self.platform.is_some()
            || self.storefront.is_some()
            || self.genre.is_some()
            || self.ownership.is_some()
            || self.captions
            || self.audio_description
    }

    pub fn effective_sort(&self) -> Sort {
        let searching = !self.text.trim().is_empty();
        match self.sort {
            Some(Sort::Relevance) | None if !searching => Sort::Title,
            Some(sort) => sort,
            None => Sort::Relevance,
        }
    }

    /// True if the work passes every filter (ignoring the search text).
    pub fn matches(&self, work: &Work) -> bool {
        if self.category.is_some_and(|c| c != work.category) {
            return false;
        }
        if let Some(genre) = &self.genre
            && !work.genres.iter().any(|g| g.eq_ignore_ascii_case(genre))
        {
            return false;
        }
        let copy_filtered = self.format.is_some()
            || self.platform.is_some()
            || self.storefront.is_some()
            || self.ownership.is_some()
            || self.captions
            || self.audio_description;
        if !copy_filtered {
            return true;
        }
        // All copy conditions must hold for the same copy.
        work.copies.iter().any(|copy| {
            self.format.is_none_or(|f| f == copy.format)
                && self.platform.as_ref().is_none_or(|p| {
                    copy.platform
                        .as_ref()
                        .is_some_and(|cp| cp.eq_ignore_ascii_case(p))
                })
                && self
                    .storefront
                    .as_ref()
                    .is_none_or(|s| copy.storefront.as_deref() == Some(s.as_str()))
                && self
                    .ownership
                    .is_none_or(|o| (o == Ownership::Digital) == copy.format.is_digital())
                && (!self.captions || copy.flag("sdh_subtitles"))
                && (!self.audio_description || copy.flag("audio_description"))
        })
    }
}

/// Filters, searches and sorts.
pub fn run(works: Vec<Work>, query: &WorkQuery) -> Vec<Work> {
    let mut works: Vec<Work> = works.into_iter().filter(|w| query.matches(w)).collect();
    let sort = query.effective_sort();
    sort_works(&mut works, sort);
    let search = search::Query::new(&query.text);
    if search.is_empty() {
        return works;
    }
    let mut scored: Vec<(f32, Work)> = works
        .into_iter()
        .filter_map(|work| {
            let texts = work.search_texts();
            let fields: Vec<Field<'_>> = texts.iter().map(|(t, w)| Field::new(t, *w)).collect();
            let score = search.score(&fields);
            (score >= search::MIN_SCORE).then_some((score, work))
        })
        .collect();
    if sort == Sort::Relevance {
        // Stable: equal scores keep alphabetical order.
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    }
    scored.into_iter().map(|(_, w)| w).collect()
}

fn sort_works(works: &mut [Work], sort: Sort) {
    match sort {
        Sort::Relevance | Sort::Title => works.sort_by_cached_key(|w| (title_key(&w.title), w.id)),
        Sort::Newest => works.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id))),
        Sort::Year => works.sort_by_cached_key(|w| {
            (
                w.year.is_none(),
                std::cmp::Reverse(w.year),
                title_key(&w.title),
            )
        }),
    }
}

/// Sort key ignoring case and a leading "The", "A" or "An".
pub fn title_key(title: &str) -> String {
    let lower = title.trim().to_lowercase();
    for article in ["the ", "a ", "an "] {
        if let Some(rest) = lower.strip_prefix(article) {
            return rest.trim_start().to_owned();
        }
    }
    lower
}

/// A value with the number of works that have it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Count<T> {
    pub value: T,
    pub label: String,
    pub count: usize,
}

/// Counts used to build filter menus.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Facets {
    pub total: usize,
    pub categories: Vec<Count<Category>>,
    pub formats: Vec<Count<Format>>,
    pub platforms: Vec<Count<String>>,
    pub storefronts: Vec<Count<String>>,
    pub genres: Vec<Count<String>>,
}

/// Facets over all works; format, platform, storefront and genre counts are
/// limited to `category` when given.
pub fn facets(works: &[Work], category: Option<Category>) -> Facets {
    let mut f = Facets {
        total: works.len(),
        categories: Category::ALL
            .iter()
            .map(|c| Count {
                value: *c,
                label: c.plural().to_owned(),
                count: works.iter().filter(|w| w.category == *c).count(),
            })
            .collect(),
        ..Facets::default()
    };
    let scoped: Vec<&Work> = works
        .iter()
        .filter(|w| category.is_none_or(|c| c == w.category))
        .collect();
    let formats: Vec<Format> = match category {
        Some(c) => c.formats().to_vec(),
        None => Format::ALL.to_vec(),
    };
    for format in formats {
        let count = scoped
            .iter()
            .filter(|w| w.copies.iter().any(|c| c.format == format))
            .count();
        if count > 0 || category.is_some() {
            f.formats.push(Count {
                value: format,
                label: format.label().to_owned(),
                count,
            });
        }
    }
    let add = |list: &mut Vec<Count<String>>, value: &str, label: &str| match list
        .iter_mut()
        .find(|c| c.value.eq_ignore_ascii_case(value))
    {
        Some(existing) => existing.count += 1,
        None => list.push(Count {
            value: value.to_owned(),
            label: label.to_owned(),
            count: 1,
        }),
    };
    for work in &scoped {
        let mut platforms: Vec<&str> = work
            .copies
            .iter()
            .filter_map(|c| c.platform.as_deref())
            .collect();
        platforms.sort_unstable_by_key(|p| p.to_lowercase());
        platforms.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        for p in platforms {
            add(&mut f.platforms, p, p);
        }
        let mut stores: Vec<&str> = work
            .copies
            .iter()
            .filter_map(|c| c.storefront.as_deref())
            .collect();
        stores.sort_unstable();
        stores.dedup();
        for s in stores {
            add(&mut f.storefronts, s, storefront_label(work.category, s));
        }
        for g in &work.genres {
            add(&mut f.genres, g, g);
        }
    }
    for list in [&mut f.platforms, &mut f.storefronts, &mut f.genres] {
        list.sort_by_key(|c| c.label.to_lowercase());
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Copy;
    use serde_json::Map;

    pub(crate) fn work(
        id: i64,
        category: Category,
        title: &str,
        copies: &[(Format, Option<&str>)],
    ) -> Work {
        Work {
            id,
            category,
            title: title.into(),
            year: None,
            creators: Vec::new(),
            genres: Vec::new(),
            notes: None,
            details: Map::new(),
            external_ids: Default::default(),
            copies: copies
                .iter()
                .enumerate()
                .map(|(i, (format, platform))| Copy {
                    id: id * 10 + i as i64,
                    work_id: id,
                    format: *format,
                    platform: platform.map(str::to_owned),
                    storefront: None,
                    edition: None,
                    identifier: None,
                    condition: None,
                    location: None,
                    acquired_on: None,
                    notes: None,
                    details: Map::new(),
                    photos: Vec::new(),
                    version: 1,
                    created_at: String::new(),
                    updated_at: String::new(),
                })
                .collect(),
            covers: Vec::new(),
            version: 1,
            created_at: format!("2026-01-0{id}T00:00:00Z"),
            updated_at: String::new(),
        }
    }

    fn sample() -> Vec<Work> {
        vec![
            work(
                1,
                Category::FilmTv,
                "The Matrix",
                &[(Format::Dvd, None), (Format::UhdBluRay, None)],
            ),
            work(2, Category::FilmTv, "Alien", &[(Format::BluRay, None)]),
            work(
                3,
                Category::VideoGame,
                "Hades",
                &[
                    (Format::Cartridge, Some("Nintendo Switch")),
                    (Format::DigitalGame, Some("PC (Windows)")),
                ],
            ),
            work(4, Category::Book, "Dune", &[(Format::Paperback, None)]),
        ]
    }

    fn titles(works: &[Work]) -> Vec<&str> {
        works.iter().map(|w| w.title.as_str()).collect()
    }

    #[test]
    fn filters_and_sorts() {
        let all = run(sample(), &WorkQuery::default());
        assert_eq!(titles(&all), ["Alien", "Dune", "Hades", "The Matrix"]);

        let films = WorkQuery {
            category: Some(Category::FilmTv),
            ..Default::default()
        };
        assert_eq!(titles(&run(sample(), &films)), ["Alien", "The Matrix"]);

        let uhd = WorkQuery {
            format: Some(Format::UhdBluRay),
            ..Default::default()
        };
        assert_eq!(titles(&run(sample(), &uhd)), ["The Matrix"]);

        let switch = WorkQuery {
            platform: Some("nintendo switch".into()),
            ..Default::default()
        };
        assert_eq!(titles(&run(sample(), &switch)), ["Hades"]);

        let digital = WorkQuery {
            ownership: Some(Ownership::Digital),
            ..Default::default()
        };
        assert_eq!(titles(&run(sample(), &digital)), ["Hades"]);

        let newest = WorkQuery {
            sort: Some(Sort::Newest),
            ..Default::default()
        };
        assert_eq!(titles(&run(sample(), &newest))[0], "Dune");
    }

    #[test]
    fn searches_with_typos() {
        let q = WorkQuery {
            text: "matirx".into(),
            ..Default::default()
        };
        assert_eq!(titles(&run(sample(), &q)), ["The Matrix"]);
        let q = WorkQuery {
            text: "switch".into(),
            ..Default::default()
        };
        assert_eq!(titles(&run(sample(), &q)), ["Hades"]);
    }

    #[test]
    fn counts_facets() {
        let f = facets(&sample(), Some(Category::FilmTv));
        assert_eq!(f.total, 4);
        assert_eq!(f.categories[0].count, 2);
        let dvd = f.formats.iter().find(|c| c.value == Format::Dvd).unwrap();
        assert_eq!(dvd.count, 1);
        assert_eq!(f.formats.len(), Category::FilmTv.formats().len());
        let all = facets(&sample(), None);
        assert_eq!(all.platforms.len(), 2);
    }

    #[test]
    fn title_key_ignores_articles() {
        assert_eq!(title_key("The Matrix"), "matrix");
        assert_eq!(title_key("An Unexpected Journey"), "unexpected journey");
        assert_eq!(title_key("Theatre"), "theatre");
    }
}
