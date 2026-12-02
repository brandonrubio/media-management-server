//! Domain types and form validation.

use crate::http::Form;
use crate::search::Field;

/// The kinds of media the inventory tracks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaType {
    Book,
    GraphicNovel,
    Dvd,
    BluRay,
    UhdBluRay,
    VideoGame,
    Other,
}

impl MediaType {
    pub const ALL: [Self; 7] = [
        Self::Book,
        Self::GraphicNovel,
        Self::Dvd,
        Self::BluRay,
        Self::UhdBluRay,
        Self::VideoGame,
        Self::Other,
    ];

    /// Stable identifier stored in the database and used in URLs.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Book => "book",
            Self::GraphicNovel => "graphic_novel",
            Self::Dvd => "dvd",
            Self::BluRay => "blu_ray",
            Self::UhdBluRay => "uhd_blu_ray",
            Self::VideoGame => "video_game",
            Self::Other => "other",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Book => "Book",
            Self::GraphicNovel => "Graphic novel",
            Self::Dvd => "DVD",
            Self::BluRay => "Blu-ray",
            Self::UhdBluRay => "4K Ultra HD Blu-ray",
            Self::VideoGame => "Video game",
            Self::Other => "Other",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.key() == key)
    }
}

/// Allowed values for the condition field.
pub const CONDITIONS: &[&str] = &[
    "New / sealed",
    "Like new",
    "Very good",
    "Good",
    "Acceptable",
    "Poor",
];

/// Platform suggestions offered in the form, in addition to ones already used.
pub const SUGGESTED_PLATFORMS: &[&str] = &[
    "Nintendo Switch",
    "Nintendo Switch 2",
    "PlayStation 5",
    "PlayStation 4",
    "PlayStation 3",
    "Xbox Series X|S",
    "Xbox One",
    "Xbox 360",
    "PC",
    "Steam Deck",
];

/// An inventory item as stored.
#[derive(Clone, Debug)]
pub struct Item {
    pub id: i64,
    pub title: String,
    pub media_type: MediaType,
    pub platform: Option<String>,
    pub creator: Option<String>,
    pub release_year: Option<i64>,
    pub identifier: Option<String>,
    pub condition: Option<String>,
    pub location: Option<String>,
    pub notes: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub photo_count: i64,
}

impl Item {
    /// The fields fuzzy search looks at, with their relative importance.
    pub fn search_fields(&self) -> [Field<'_>; 7] {
        fn opt(value: &Option<String>) -> &str {
            value.as_deref().unwrap_or("")
        }
        [
            Field::new(&self.title, 1.0),
            Field::new(opt(&self.creator), 0.8),
            Field::new(opt(&self.platform), 0.8),
            Field::new(opt(&self.identifier), 0.9),
            Field::new(self.media_type.label(), 0.6),
            Field::new(opt(&self.notes), 0.5),
            Field::new(opt(&self.location), 0.4),
        ]
    }
}

/// A stored photo of an item.
#[derive(Clone, Debug)]
pub struct Photo {
    pub id: i64,
    pub item_id: i64,
    pub file_name: String,
    pub content_type: String,
    pub original_name: Option<String>,
    pub created_at: String,
}

/// Validated values for creating or updating an item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewItem {
    pub title: String,
    pub media_type: MediaType,
    pub platform: Option<String>,
    pub creator: Option<String>,
    pub release_year: Option<i64>,
    pub identifier: Option<String>,
    pub condition: Option<String>,
    pub location: Option<String>,
    pub notes: Option<String>,
}

/// A validation problem, keyed by the `id` of the form control.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldError {
    pub field: &'static str,
    pub message: String,
}

impl FieldError {
    pub fn new(field: &'static str, message: impl Into<String>) -> Self {
        Self {
            field,
            message: message.into(),
        }
    }
}

/// Raw form values, kept as typed so the form can be shown again with errors.
#[derive(Clone, Debug, Default)]
pub struct ItemDraft {
    pub title: String,
    pub media_type: String,
    pub platform: String,
    pub creator: String,
    pub release_year: String,
    pub identifier: String,
    pub condition: String,
    pub location: String,
    pub notes: String,
}

impl ItemDraft {
    pub fn from_form(form: &Form) -> Self {
        Self {
            title: form.text("title").to_owned(),
            media_type: form.text("media_type").to_owned(),
            platform: form.text("platform").to_owned(),
            creator: form.text("creator").to_owned(),
            release_year: form.text("release_year").to_owned(),
            identifier: form.text("identifier").to_owned(),
            condition: form.text("condition").to_owned(),
            location: form.text("location").to_owned(),
            notes: form.text("notes").to_owned(),
        }
    }

    pub fn from_item(item: &Item) -> Self {
        let s = |v: &Option<String>| v.clone().unwrap_or_default();
        Self {
            title: item.title.clone(),
            media_type: item.media_type.key().to_owned(),
            platform: s(&item.platform),
            creator: s(&item.creator),
            release_year: item.release_year.map(|y| y.to_string()).unwrap_or_default(),
            identifier: s(&item.identifier),
            condition: s(&item.condition),
            location: s(&item.location),
            notes: s(&item.notes),
        }
    }

    /// Checks every field, returning all problems at once.
    pub fn validate(&self) -> Result<NewItem, Vec<FieldError>> {
        let mut errors = Vec::new();
        let mut optional = |field: &'static str, label: &str, value: &str, max: usize| {
            let value = value.trim();
            if value.chars().count() > max {
                errors.push(FieldError::new(
                    field,
                    format!("{label} must be {max} characters or fewer"),
                ));
            }
            (!value.is_empty()).then(|| value.to_owned())
        };
        let platform = optional("platform", "Platform", &self.platform, 100);
        let creator = optional("creator", "Creator", &self.creator, 300);
        let identifier = optional("identifier", "ISBN or barcode", &self.identifier, 100);
        let location = optional("location", "Location", &self.location, 200);
        let notes = optional("notes", "Notes", &self.notes, 10_000);

        let title = self.title.trim();
        if title.is_empty() {
            errors.push(FieldError::new("title", "Enter a title"));
        } else if title.chars().count() > 500 {
            errors.push(FieldError::new(
                "title",
                "Title must be 500 characters or fewer",
            ));
        }

        let media_type = MediaType::from_key(&self.media_type);
        if media_type.is_none() {
            errors.push(FieldError::new("media_type", "Select a media type"));
        }

        let year = self.release_year.trim();
        let release_year = if year.is_empty() {
            None
        } else {
            match year.parse::<i64>() {
                Ok(y) if (1000..=9999).contains(&y) => Some(y),
                _ => {
                    errors.push(FieldError::new(
                        "release_year",
                        "Release year must be a 4-digit year, like 2017",
                    ));
                    None
                }
            }
        };

        let condition = self.condition.trim();
        let condition = if condition.is_empty() {
            None
        } else if CONDITIONS.contains(&condition) {
            Some(condition.to_owned())
        } else {
            errors.push(FieldError::new(
                "condition",
                "Select a condition from the list",
            ));
            None
        };

        match media_type {
            Some(media_type) if errors.is_empty() => Ok(NewItem {
                title: title.to_owned(),
                media_type,
                platform,
                creator,
                release_year,
                identifier,
                condition,
                location,
                notes,
            }),
            _ => Err(errors),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_type_keys_round_trip() {
        for t in MediaType::ALL {
            assert_eq!(MediaType::from_key(t.key()), Some(t));
        }
        assert_eq!(MediaType::from_key("vhs"), None);
    }

    #[test]
    fn validates_draft() {
        let draft = ItemDraft {
            title: "  Hades ".into(),
            media_type: "video_game".into(),
            platform: "Nintendo Switch".into(),
            release_year: "2020".into(),
            condition: "Like new".into(),
            ..ItemDraft::default()
        };
        let item = draft.validate().unwrap();
        assert_eq!(item.title, "Hades");
        assert_eq!(item.release_year, Some(2020));
        assert_eq!(item.creator, None);

        let bad = ItemDraft {
            release_year: "20".into(),
            condition: "Mint?".into(),
            ..ItemDraft::default()
        };
        let fields: Vec<_> = bad
            .validate()
            .unwrap_err()
            .iter()
            .map(|e| e.field)
            .collect();
        assert_eq!(fields, ["title", "media_type", "release_year", "condition"]);
    }
}
