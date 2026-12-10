//! Categories, formats and the per-category field schema.
//!
//! Every field a title ("work") or an owned copy can have is described here
//! once. The web forms, the JSON API, the CLI, the MCP server and the Android
//! app all build their forms and validation from this schema, so a category's
//! fields are defined in exactly one place.

use serde::{Deserialize, Serialize};

/// The kinds of media the inventory tracks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    /// Films and TV, owned on DVD, Blu-ray, 4K Ultra HD Blu-ray or digitally.
    FilmTv,
    Book,
    GraphicNovel,
    VideoGame,
    Other,
}

impl Category {
    pub const ALL: [Self; 5] = [
        Self::FilmTv,
        Self::Book,
        Self::GraphicNovel,
        Self::VideoGame,
        Self::Other,
    ];

    /// Stable identifier used in the database, URLs, the API and exports.
    pub const fn key(self) -> &'static str {
        match self {
            Self::FilmTv => "film_tv",
            Self::Book => "book",
            Self::GraphicNovel => "graphic_novel",
            Self::VideoGame => "video_game",
            Self::Other => "other",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::FilmTv => "Film or TV",
            Self::Book => "Book",
            Self::GraphicNovel => "Graphic novel",
            Self::VideoGame => "Video game",
            Self::Other => "Other",
        }
    }

    /// How to name one item of this category inside a sentence:
    /// "Add a film or TV title".
    pub const fn noun(self) -> &'static str {
        match self {
            Self::FilmTv => "film or TV title",
            Self::Book => "book",
            Self::GraphicNovel => "graphic novel",
            Self::VideoGame => "video game",
            Self::Other => "title",
        }
    }

    pub const fn plural(self) -> &'static str {
        match self {
            Self::FilmTv => "Film & TV",
            Self::Book => "Books",
            Self::GraphicNovel => "Graphic novels",
            Self::VideoGame => "Video games",
            Self::Other => "Other",
        }
    }

    /// Accepts the key, with `-` or `_`, in any case.
    pub fn from_key(key: &str) -> Option<Self> {
        let key = normalize_key(key);
        Self::ALL.into_iter().find(|c| c.key() == key)
    }

    /// Formats a copy of this category can be owned in.
    pub const fn formats(self) -> &'static [Format] {
        use Format::*;
        match self {
            Self::FilmTv => &[Dvd, BluRay, UhdBluRay, DigitalVideo],
            Self::Book => &[Hardcover, Paperback, MassMarketPaperback, Ebook, Audiobook],
            Self::GraphicNovel => &[
                Hardcover,
                TradePaperback,
                Paperback,
                Omnibus,
                SingleIssue,
                DigitalComic,
            ],
            Self::VideoGame => &[Disc, Cartridge, CodeInBox, DigitalGame],
            Self::Other => &[Format::Other],
        }
    }

    /// Fields of a work (the title itself), in form order.
    pub const fn work_fields(self) -> &'static [FieldSpec] {
        match self {
            Self::FilmTv => FILM_TV_WORK,
            Self::Book => BOOK_WORK,
            Self::GraphicNovel => GRAPHIC_NOVEL_WORK,
            Self::VideoGame => VIDEO_GAME_WORK,
            Self::Other => OTHER_WORK,
        }
    }

    /// Fields of an owned copy, in form order.
    pub const fn copy_fields(self) -> &'static [FieldSpec] {
        match self {
            Self::FilmTv => FILM_TV_COPY,
            Self::Book => BOOK_COPY,
            Self::GraphicNovel => GRAPHIC_NOVEL_COPY,
            Self::VideoGame => VIDEO_GAME_COPY,
            Self::Other => OTHER_COPY,
        }
    }

    /// Digital stores a copy of this category can come from.
    pub const fn storefronts(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::FilmTv => &[
                ("apple_tv", "Apple TV"),
                ("google_play", "Google Play / YouTube"),
                ("movies_anywhere", "Movies Anywhere"),
                ("prime_video", "Prime Video"),
                ("fandango_at_home", "Fandango at Home (Vudu)"),
                ("other", "Other store"),
            ],
            Self::Book => &[
                ("kindle", "Amazon Kindle"),
                ("apple_books", "Apple Books"),
                ("kobo", "Kobo"),
                ("google_play_books", "Google Play Books"),
                ("audible", "Audible"),
                ("libro_fm", "Libro.fm"),
                ("drm_free", "DRM-free download"),
                ("other", "Other store"),
            ],
            Self::GraphicNovel => &[
                ("kindle", "Amazon Kindle / comiXology"),
                ("apple_books", "Apple Books"),
                ("humble", "Humble Bundle"),
                ("drm_free", "DRM-free download"),
                ("other", "Other store"),
            ],
            Self::VideoGame => &[
                ("steam", "Steam"),
                ("gog", "GOG"),
                ("epic", "Epic Games Store"),
                ("itch", "itch.io"),
                ("playstation_store", "PlayStation Store"),
                ("nintendo_eshop", "Nintendo eShop"),
                ("xbox_store", "Microsoft / Xbox Store"),
                ("other", "Other store"),
            ],
            Self::Other => &[("other", "Other store")],
        }
    }

    /// Genre suggestions offered in forms (any genre can be typed).
    pub const fn genre_suggestions(self) -> &'static [&'static str] {
        match self {
            Self::FilmTv => &[
                "Action",
                "Animation",
                "Comedy",
                "Crime",
                "Documentary",
                "Drama",
                "Family",
                "Fantasy",
                "Horror",
                "Musical",
                "Mystery",
                "Romance",
                "Science fiction",
                "Thriller",
                "War",
                "Western",
            ],
            Self::Book => &[
                "Biography",
                "Children's",
                "Classics",
                "Crime",
                "Fantasy",
                "Historical fiction",
                "History",
                "Horror",
                "Literary fiction",
                "Mystery",
                "Non-fiction",
                "Poetry",
                "Romance",
                "Science",
                "Science fiction",
                "Self-help",
                "Thriller",
                "Young adult",
            ],
            Self::GraphicNovel => &[
                "Superhero",
                "Manga",
                "Fantasy",
                "Science fiction",
                "Horror",
                "Crime",
                "Humour",
                "Memoir",
                "Slice of life",
            ],
            Self::VideoGame => &[
                "Action",
                "Adventure",
                "Fighting",
                "Platformer",
                "Puzzle",
                "Racing",
                "Role-playing",
                "Shooter",
                "Simulation",
                "Sports",
                "Strategy",
                "Survival horror",
            ],
            Self::Other => &[],
        }
    }
}

/// Platform suggestions for video games, grouped. Any platform can be typed.
pub const PLATFORM_GROUPS: &[(&str, &[&str])] = &[
    (
        "Consoles",
        &[
            "PlayStation 5",
            "PlayStation 4",
            "PlayStation 3",
            "PlayStation 2",
            "PlayStation",
            "Xbox Series X|S",
            "Xbox One",
            "Xbox 360",
            "Xbox",
            "Nintendo Switch 2",
            "Nintendo Switch",
            "Wii U",
            "Wii",
            "GameCube",
            "Nintendo 64",
            "Super Nintendo",
            "NES",
            "Sega Dreamcast",
            "Sega Saturn",
            "Sega Mega Drive / Genesis",
        ],
    ),
    (
        "Handhelds",
        &[
            "Nintendo 3DS",
            "Nintendo DS",
            "Game Boy Advance",
            "Game Boy",
            "PlayStation Vita",
            "PlayStation Portable",
            "Steam Deck",
        ],
    ),
    ("Computers", &["PC (Windows)", "Mac", "Linux"]),
];

/// The format a copy is owned in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Dvd,
    BluRay,
    UhdBluRay,
    DigitalVideo,
    Hardcover,
    Paperback,
    MassMarketPaperback,
    TradePaperback,
    Omnibus,
    SingleIssue,
    Ebook,
    DigitalComic,
    Audiobook,
    Disc,
    Cartridge,
    CodeInBox,
    DigitalGame,
    Other,
}

impl Format {
    pub const ALL: [Self; 18] = [
        Self::Dvd,
        Self::BluRay,
        Self::UhdBluRay,
        Self::DigitalVideo,
        Self::Hardcover,
        Self::Paperback,
        Self::MassMarketPaperback,
        Self::TradePaperback,
        Self::Omnibus,
        Self::SingleIssue,
        Self::Ebook,
        Self::DigitalComic,
        Self::Audiobook,
        Self::Disc,
        Self::Cartridge,
        Self::CodeInBox,
        Self::DigitalGame,
        Self::Other,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Dvd => "dvd",
            Self::BluRay => "blu_ray",
            Self::UhdBluRay => "uhd_blu_ray",
            Self::DigitalVideo => "digital_video",
            Self::Hardcover => "hardcover",
            Self::Paperback => "paperback",
            Self::MassMarketPaperback => "mass_market_paperback",
            Self::TradePaperback => "trade_paperback",
            Self::Omnibus => "omnibus",
            Self::SingleIssue => "single_issue",
            Self::Ebook => "ebook",
            Self::DigitalComic => "digital_comic",
            Self::Audiobook => "audiobook",
            Self::Disc => "disc",
            Self::Cartridge => "cartridge",
            Self::CodeInBox => "code_in_box",
            Self::DigitalGame => "digital_game",
            Self::Other => "other",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Dvd => "DVD",
            Self::BluRay => "Blu-ray",
            Self::UhdBluRay => "4K Ultra HD Blu-ray",
            Self::DigitalVideo => "Digital",
            Self::Hardcover => "Hardcover",
            Self::Paperback => "Paperback",
            Self::MassMarketPaperback => "Mass-market paperback",
            Self::TradePaperback => "Trade paperback",
            Self::Omnibus => "Omnibus",
            Self::SingleIssue => "Single issue",
            Self::Ebook => "E-book",
            Self::DigitalComic => "Digital comic",
            Self::Audiobook => "Audiobook",
            Self::Disc => "Disc",
            Self::Cartridge => "Cartridge or card",
            Self::CodeInBox => "Download code in a box",
            Self::DigitalGame => "Digital",
            Self::Other => "Other",
        }
    }

    /// Short label for lists, e.g. "4K UHD".
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::UhdBluRay => "4K UHD",
            Self::MassMarketPaperback => "Mass-market",
            Self::CodeInBox => "Code in box",
            other => other.label(),
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        let key = normalize_key(key);
        Self::ALL.into_iter().find(|f| f.key() == key)
    }

    /// Owned as a file or licence rather than a physical object.
    pub const fn is_digital(self) -> bool {
        matches!(
            self,
            Self::DigitalVideo
                | Self::Ebook
                | Self::DigitalComic
                | Self::Audiobook
                | Self::DigitalGame
        )
    }

    /// Whether a digital store applies (digital copies and boxed codes).
    pub const fn has_storefront(self) -> bool {
        self.is_digital() || matches!(self, Self::CodeInBox)
    }
}

/// Physical condition values (stable keys, then labels).
pub const CONDITIONS: &[(&str, &str)] = &[
    ("new_sealed", "New / sealed"),
    ("like_new", "Like new"),
    ("very_good", "Very good"),
    ("good", "Good"),
    ("acceptable", "Acceptable"),
    ("poor", "Poor"),
];

const FILM_KINDS: &[(&str, &str)] = &[
    ("film", "Film"),
    ("tv_series", "TV series"),
    ("miniseries", "Miniseries"),
    ("special", "Special or short"),
];

/// What a package of a TV show holds.
pub const PACKAGE_CONTENTS: &[(&str, &str)] = &[
    ("complete_series", "The whole series"),
    ("season", "One season"),
    ("seasons", "Several seasons"),
    ("season_part", "Part of a season"),
];

/// What kind of value a field holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    /// One line of text.
    Text { max: usize },
    /// Several lines of text.
    LongText { max: usize },
    /// A whole number in a range.
    Number { min: i64, max: i64 },
    /// A 4-digit year.
    Year,
    /// A date, `YYYY-MM-DD`.
    Date,
    /// Yes or no (a checkbox).
    Flag,
    /// One of a fixed list of `(key, label)` values.
    Choice(&'static [(&'static str, &'static str)]),
    /// The copy's format, from the category's formats.
    Format,
    /// The digital store, from the category's storefronts.
    Storefront,
    /// Several short values, e.g. authors or genres.
    List,
}

/// Which copies a copy field applies to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applies {
    Always,
    /// Physical copies only (condition, disc count, …).
    Physical,
    /// Digital copies and boxed download codes.
    Storefront,
    /// Only these formats.
    Formats(&'static [Format]),
}

impl Applies {
    pub fn includes(self, format: Format) -> bool {
        match self {
            Self::Always => true,
            Self::Physical => !format.is_digital(),
            Self::Storefront => format.has_storefront(),
            Self::Formats(list) => list.contains(&format),
        }
    }

    /// Short note shown next to the field, if it is limited.
    pub const fn note(self) -> Option<&'static str> {
        match self {
            Self::Always | Self::Formats(_) => None,
            Self::Physical => Some("Physical copies only."),
            Self::Storefront => Some("Digital copies and download codes only."),
        }
    }
}

/// One field of the schema.
#[derive(Clone, Copy, Debug)]
pub struct FieldSpec {
    /// Stable key used in forms, the API and exports.
    pub key: &'static str,
    pub label: &'static str,
    /// Help text shown under the label ("" for none).
    pub hint: &'static str,
    pub kind: FieldKind,
    pub required: bool,
    pub applies: Applies,
    /// Only asked when this other field is set: a flag that is ticked or,
    /// with `depends_values`, a choice that has one of those values.
    pub depends_on: Option<&'static str>,
    /// The choice values of `depends_on` that show this field; empty when
    /// `depends_on` is a flag.
    pub depends_values: &'static [&'static str],
}

impl FieldSpec {
    const fn new(key: &'static str, label: &'static str, kind: FieldKind) -> Self {
        Self {
            key,
            label,
            hint: "",
            kind,
            required: false,
            applies: Applies::Always,
            depends_on: None,
            depends_values: &[],
        }
    }

    const fn when(mut self, flag: &'static str) -> Self {
        self.depends_on = Some(flag);
        self
    }

    /// Only asked when the choice field `choice` has one of `values`.
    const fn when_choice(mut self, choice: &'static str, values: &'static [&'static str]) -> Self {
        self.depends_on = Some(choice);
        self.depends_values = values;
        self
    }

    const fn hint(mut self, hint: &'static str) -> Self {
        self.hint = hint;
        self
    }

    const fn required(mut self) -> Self {
        self.required = true;
        self
    }

    const fn only(mut self, applies: Applies) -> Self {
        self.applies = applies;
        self
    }

    /// True for fields stored in their own column rather than in `details`.
    pub fn is_common(&self) -> bool {
        WORK_COLUMNS.contains(&self.key) || COPY_COLUMNS.contains(&self.key)
    }
}

/// Work fields stored as columns; all others go into `details`.
pub const WORK_COLUMNS: &[&str] = &["title", "year", "creators", "genres", "notes"];
/// Copy fields stored as columns; all others go into `details`.
pub const COPY_COLUMNS: &[&str] = &[
    "format",
    "platform",
    "storefront",
    "edition",
    "identifier",
    "condition",
    "location",
    "notes",
];

const TEXT: FieldKind = FieldKind::Text { max: 200 };
const SHORT: FieldKind = FieldKind::Text { max: 50 };
const NOTES: FieldSpec = FieldSpec::new("notes", "Notes", FieldKind::LongText { max: 10_000 });

const fn title(hint: &'static str) -> FieldSpec {
    FieldSpec::new("title", "Title", FieldKind::Text { max: 500 })
        .hint(hint)
        .required()
}

const fn creators(label: &'static str, hint: &'static str) -> FieldSpec {
    FieldSpec::new("creators", label, FieldKind::List).hint(hint)
}

const YEAR: FieldSpec =
    FieldSpec::new("year", "Year", FieldKind::Year).hint("4 digits, e.g. 2017.");
const GENRES: FieldSpec = FieldSpec::new("genres", "Genres", FieldKind::List)
    .hint("Separate several with commas. Pick a suggestion or type your own.");

const IS_SERIES: FieldSpec = FieldSpec::new("is_series", "Part of a series", FieldKind::Flag);

const FILM_TV_WORK: &[FieldSpec] = &[
    title(
        "For TV, the show's name. Say which seasons each package holds under “The copy you own”.",
    ),
    FieldSpec::new("kind", "Kind", FieldKind::Choice(FILM_KINDS)),
    YEAR,
    creators("Directors", "Separate several with commas."),
    FieldSpec::new("cast", "Cast", FieldKind::List).hint("Main actors, separated by commas."),
    GENRES,
    FieldSpec::new("studio", "Studio or network", TEXT),
    FieldSpec::new(
        "runtime_minutes",
        "Running time (minutes)",
        FieldKind::Number {
            min: 1,
            max: 100_000,
        },
    ),
    FieldSpec::new("content_rating", "Age rating", SHORT).hint("e.g. PG-13, 15, TV-MA."),
    NOTES,
];

const BOOK_WORK: &[FieldSpec] = &[
    title(""),
    creators("Authors", "Separate several with commas."),
    GENRES,
    IS_SERIES,
    FieldSpec::new("series_number", "Number in series", SHORT).when("is_series"),
    YEAR.hint("Year first published, e.g. 1954."),
    FieldSpec::new("publisher", "Publisher", TEXT),
    FieldSpec::new("language", "Language", SHORT),
    FieldSpec::new(
        "pages",
        "Pages",
        FieldKind::Number {
            min: 1,
            max: 100_000,
        },
    ),
    NOTES,
];

const GRAPHIC_NOVEL_WORK: &[FieldSpec] = &[
    title(""),
    creators("Writers", "Separate several with commas."),
    FieldSpec::new("artists", "Artists", FieldKind::List)
        .hint("Pencils, inks and colours. Separate several with commas."),
    GENRES,
    IS_SERIES,
    FieldSpec::new("series_number", "Number in series", SHORT).when("is_series"),
    FieldSpec::new("issues", "Issues collected", SHORT).hint("e.g. #1–6."),
    YEAR,
    FieldSpec::new("publisher", "Publisher", TEXT),
    NOTES,
];

const VIDEO_GAME_WORK: &[FieldSpec] = &[
    title(""),
    creators("Developers", "Separate several with commas."),
    FieldSpec::new("publisher", "Publisher", TEXT),
    GENRES,
    YEAR,
    FieldSpec::new("players", "Players", SHORT).hint("e.g. 1–4, online."),
    NOTES,
];

const OTHER_WORK: &[FieldSpec] = &[
    title(""),
    creators("Creators", "Separate several with commas."),
    GENRES,
    YEAR,
    NOTES,
];

const FORMAT: FieldSpec = FieldSpec::new("format", "Format", FieldKind::Format).required();
const STOREFRONT: FieldSpec = FieldSpec::new("storefront", "Store", FieldKind::Storefront)
    .hint("Where the digital copy or code is from.")
    .only(Applies::Storefront);
const EDITION: FieldSpec =
    FieldSpec::new("edition", "Edition", TEXT).hint("e.g. Steelbook, Collector's edition.");
const CONDITION: FieldSpec =
    FieldSpec::new("condition", "Condition", FieldKind::Choice(CONDITIONS)).only(Applies::Physical);
const LOCATION: FieldSpec = FieldSpec::new("location", "Location", TEXT)
    .hint("Where it is kept, e.g. “Living room shelf 2”, or which account it is on.");
const BARCODE: FieldSpec = FieldSpec::new(
    "identifier",
    "Barcode (UPC or EAN)",
    FieldKind::Text { max: 100 },
);
const BOOK_STOREFRONT: FieldSpec = FieldSpec::new("storefront", "Store", FieldKind::Storefront)
    .hint("Where the digital copy is from.")
    .only(Applies::Formats(&[Format::Ebook, Format::Audiobook]));

const FILM_STOREFRONT: FieldSpec = FieldSpec::new("storefront", "Store", FieldKind::Storefront)
    .hint("Where the digital copy is from.")
    .only(Applies::Formats(&[Format::DigitalVideo]));

const SEASON: FieldKind = FieldKind::Number { min: 0, max: 1000 };

const FILM_TV_COPY: &[FieldSpec] = &[
    FORMAT,
    FILM_STOREFRONT,
    FieldSpec::new(
        "contents",
        "What's in this package",
        FieldKind::Choice(PACKAGE_CONTENTS),
    )
    .hint("For TV. Leave as “Not specified” for a film."),
    FieldSpec::new("season", "Season", SEASON).when_choice("contents", &["season", "season_part"]),
    FieldSpec::new("season_from", "From season", SEASON).when_choice("contents", &["seasons"]),
    FieldSpec::new("season_to", "To season", SEASON).when_choice("contents", &["seasons"]),
    FieldSpec::new("part", "Part", FieldKind::Number { min: 1, max: 100 })
        .hint("e.g. 1 for “Season 1, Part 1”.")
        .when_choice("contents", &["season_part"]),
    FieldSpec::new(
        "parts",
        "Of how many parts",
        FieldKind::Number { min: 1, max: 100 },
    )
    .hint("Leave empty if you don't know.")
    .when_choice("contents", &["season_part"]),
    FieldSpec::new(
        "discs",
        "Number of discs",
        FieldKind::Number { min: 1, max: 500 },
    )
    .only(Applies::Physical),
    BARCODE
        .hint("The number under the barcode on the back. Filled in from a photo of the back.")
        .only(Applies::Physical),
    CONDITION,
    LOCATION,
    NOTES,
];

const BOOK_COPY: &[FieldSpec] = &[
    FORMAT,
    BOOK_STOREFRONT,
    FieldSpec::new("identifier", "ISBN", FieldKind::Text { max: 100 })
        .hint("10 or 13 digits, from the back cover or copyright page."),
    FieldSpec::new("edition", "Edition", TEXT).hint("e.g. First edition, 2nd printing."),
    CONDITION,
    LOCATION,
    NOTES,
];

const GRAPHIC_NOVEL_COPY: &[FieldSpec] = &[
    FORMAT,
    STOREFRONT,
    FieldSpec::new(
        "identifier",
        "ISBN or barcode",
        FieldKind::Text { max: 100 },
    ),
    EDITION,
    CONDITION,
    LOCATION,
    NOTES,
];

const VIDEO_GAME_COPY: &[FieldSpec] = &[
    FORMAT,
    FieldSpec::new("platform", "Platform", FieldKind::Text { max: 100 }).hint(
        "e.g. Nintendo Switch, PlayStation 5 or PC (Windows). Pick a suggestion or type your own.",
    ),
    STOREFRONT,
    EDITION,
    FieldSpec::new(
        "complete_in_box",
        "Complete in box (case, manual, inserts)",
        FieldKind::Flag,
    )
    .only(Applies::Physical),
    FieldSpec::new("region", "Region", SHORT)
        .hint("e.g. NTSC-U, PAL, NTSC-J.")
        .only(Applies::Physical),
    BARCODE,
    CONDITION,
    LOCATION,
    NOTES,
];

const OTHER_COPY: &[FieldSpec] = &[FORMAT, EDITION, BARCODE, CONDITION, LOCATION, NOTES];

/// Lower-cases and turns `-` and spaces into `_`.
pub fn normalize_key(key: &str) -> String {
    key.trim()
        .chars()
        .map(|c| match c {
            '-' | ' ' => '_',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip() {
        for c in Category::ALL {
            assert_eq!(Category::from_key(c.key()), Some(c));
        }
        for f in Format::ALL {
            assert_eq!(Format::from_key(f.key()), Some(f));
        }
        assert_eq!(Category::from_key("Film-TV"), Some(Category::FilmTv));
        assert_eq!(Format::from_key("uhd-blu-ray"), Some(Format::UhdBluRay));
        assert_eq!(Category::from_key("vhs"), None);
    }

    #[test]
    fn schema_is_consistent() {
        for c in Category::ALL {
            let work = c.work_fields();
            let copy = c.copy_fields();
            assert_eq!(work[0].key, "title");
            assert_eq!(copy[0].key, "format");
            for fields in [work, copy] {
                for (i, f) in fields.iter().enumerate() {
                    assert!(
                        fields[i + 1..].iter().all(|g| g.key != f.key),
                        "duplicate {} in {c:?}",
                        f.key
                    );
                    assert!(
                        f.key.chars().all(|ch| ch.is_ascii_lowercase() || ch == '_'),
                        "{}",
                        f.key
                    );
                }
            }
            for f in c.formats() {
                assert!(!f.label().is_empty());
            }
        }
    }

    #[test]
    fn film_formats_are_grouped() {
        let formats = Category::FilmTv.formats();
        assert!(formats.contains(&Format::Dvd));
        assert!(formats.contains(&Format::BluRay));
        assert!(formats.contains(&Format::UhdBluRay));
    }
}
