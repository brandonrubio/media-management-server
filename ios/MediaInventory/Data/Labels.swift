import Foundation

/// Turning schema keys and values into words people read.
enum Labels {
    static func option(_ field: FieldSchema?, _ value: String) -> String {
        field?.kind.options.first { $0.value == value }?.label ?? value
    }

    /// "Blu-ray, PS5 (PlayStation Store)"
    static func copySummary(_ schema: CategorySchema?, _ copy: Copy) -> String {
        let formatField = schema?.copyFields.first { $0.key == "format" }
        let storeField = schema?.copyFields.first { $0.key == "storefront" }
        var text = option(formatField, copy.format)
        if let platform = copy.platform { text += ", \(platform)" }
        if let store = copy.storefront { text += " (\(option(storeField, store)))" }
        return text
    }

    /// A field value as text, or nil when empty.
    static func value(_ field: FieldSchema, _ raw: JSONValue?) -> String? {
        switch raw {
        case nil, .null?:
            return nil
        case .array(let items)?:
            let text = items.compactMap(\.text).joined(separator: ", ")
            return text.isEmpty ? nil : text
        case .bool(let flag)?:
            return field.kind.type == "flag" ? (flag ? "Yes" : nil) : (flag ? "Yes" : "No")
        case .object?:
            return nil
        case let value?:
            guard let text = value.text, !text.trimmingCharacters(in: .whitespaces).isEmpty else { return nil }
            return field.kind.options.isEmpty ? text : option(field, text)
        }
    }

    static func titles(_ count: Int) -> String { count == 1 ? "1 title" : "\(count) titles" }
}

/// Building request bodies from form values, and reading values back out.
enum Forms {
    /// Turns typed values into the JSON the API expects; blanks are left out.
    /// Whether a field is worth asking for now: format-specific fields follow the
    /// chosen format, and dependent fields follow their tick box or choice.
    static func isVisible(_ field: FieldSchema, in fields: [FieldSchema], values: [String: String]) -> Bool {
        if let other = field.dependsOn {
            let value = values[other]
            let shown = field.dependsValues.map { $0.contains(value ?? "") } ?? (value == "true")
            if !shown { return false }
        }
        if field.appliesTo == ["always"] { return true }
        let format = values["format"] ?? ""
        guard !format.isEmpty else { return false }
        let option = fields.first { $0.key == "format" }?.kind.options.first { $0.value == format }
        let digital = option?.digital ?? false
        switch field.appliesTo {
        case ["physical"]: return !digital
        case ["storefront"]: return digital || format == "code_in_box"
        default: return field.appliesTo.contains(format)
        }
    }

    static func fieldsToJSON(_ fields: [FieldSchema], _ values: [String: String]) -> [String: JSONValue] {
        var out: [String: JSONValue] = [:]
        for field in fields {
            let raw = (values[field.key] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            if raw.isEmpty { continue }
            switch field.kind.type {
            case "flag":
                out[field.key] = .bool(raw == "true")
            case "list":
                let items = raw.split(separator: ",")
                    .map { $0.trimmingCharacters(in: .whitespaces) }
                    .filter { !$0.isEmpty }
                out[field.key] = .array(items.map(JSONValue.string))
            case "number", "year":
                out[field.key] = Int64(raw).map(JSONValue.int) ?? .string(raw)
            default:
                out[field.key] = .string(raw)
            }
        }
        return out
    }

    /// Maps API field names to form keys: "title" → "work.title", "copies[0].format" → "copy.format".
    static func errorKey(_ error: FieldError, addingCopy: Bool) -> String {
        if error.field.hasPrefix("copies[0].") { return "copy." + error.field.dropFirst("copies[0].".count) }
        return (addingCopy ? "copy." : "work.") + error.field
    }

    static func workValue(_ work: Work, _ key: String) -> JSONValue? {
        switch key {
        case "title": return .string(work.title)
        case "year": return work.year.map { .int(Int64($0)) }
        case "creators": return .array(work.creators.map(JSONValue.string))
        case "genres": return .array(work.genres.map(JSONValue.string))
        case "notes": return work.notes.map(JSONValue.string)
        default: return work.details[key]
        }
    }

    static func copyValue(_ copy: Copy, _ key: String) -> JSONValue? {
        let text: String?
        switch key {
        case "format": text = copy.format
        case "platform": text = copy.platform
        case "storefront": text = copy.storefront
        case "edition": text = copy.edition
        case "identifier": text = copy.identifier
        case "condition": text = copy.condition
        case "location": text = copy.location
        case "notes": text = copy.notes
        default: return copy.details[key]
        }
        return text.map(JSONValue.string)
    }
}
