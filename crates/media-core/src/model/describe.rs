//! The category schema as JSON, for API clients, the CLI and the MCP server.

use serde_json::{Value, json};

use super::{Category, FieldKind, FieldSpec};

fn kind_json(kind: FieldKind, category: Category) -> Value {
    let options = |list: &[(&str, &str)]| -> Value {
        list.iter()
            .map(|(key, label)| json!({ "value": key, "label": label }))
            .collect()
    };
    match kind {
        FieldKind::Text { max } => json!({ "type": "text", "max_length": max }),
        FieldKind::LongText { max } => json!({ "type": "long_text", "max_length": max }),
        FieldKind::Number { min, max } => {
            json!({ "type": "number", "minimum": min, "maximum": max })
        }
        FieldKind::Year => json!({ "type": "year" }),
        FieldKind::Date => json!({ "type": "date", "format": "YYYY-MM-DD" }),
        FieldKind::Flag => json!({ "type": "flag" }),
        FieldKind::Choice(list) => json!({ "type": "choice", "options": options(list) }),
        FieldKind::Format => {
            let list: Vec<Value> = category
                .formats()
                .iter()
                .map(|f| json!({ "value": f.key(), "label": f.label(), "digital": f.is_digital() }))
                .collect();
            json!({ "type": "choice", "options": list })
        }
        FieldKind::Storefront => {
            json!({ "type": "choice", "options": options(category.storefronts()) })
        }
        FieldKind::List => json!({ "type": "list" }),
    }
}

fn field_json(spec: &FieldSpec, category: Category) -> Value {
    let applies = match spec.applies {
        super::Applies::Always => json!("always"),
        super::Applies::Physical => json!("physical"),
        super::Applies::Storefront => json!("storefront"),
        super::Applies::Formats(list) => {
            json!(list.iter().map(|f| f.key()).collect::<Vec<_>>())
        }
    };
    let mut field = json!({
        "key": spec.key,
        "label": spec.label,
        "required": spec.required,
        "applies_to": applies,
        "kind": kind_json(spec.kind, category),
    });
    if let Some(other) = spec.depends_on {
        field["depends_on"] = json!(other);
        if !spec.depends_values.is_empty() {
            field["depends_values"] = json!(spec.depends_values);
        }
    }
    if !spec.hint.is_empty() {
        field["hint"] = json!(spec.hint);
    }
    field
}

/// The schema of every category, so clients can build forms from it.
pub fn categories_json() -> Value {
    let items: Vec<Value> = Category::ALL
        .iter()
        .map(|&c| {
            json!({
                "key": c.key(),
                "label": c.label(),
                "plural": c.plural(),
                "work_fields": c.work_fields().iter().map(|f| field_json(f, c)).collect::<Vec<_>>(),
                "copy_fields": c.copy_fields().iter().map(|f| field_json(f, c)).collect::<Vec<_>>(),
                "genre_suggestions": c.genre_suggestions(),
            })
        })
        .collect();
    let platforms: Vec<Value> = super::PLATFORM_GROUPS
        .iter()
        .map(|(group, list)| json!({ "group": group, "platforms": list }))
        .collect();
    let conditions: Vec<Value> = super::CONDITIONS
        .iter()
        .map(|(k, l)| json!({ "value": k, "label": l }))
        .collect();
    json!({ "items": items, "platform_suggestions": platforms, "conditions": conditions })
}
