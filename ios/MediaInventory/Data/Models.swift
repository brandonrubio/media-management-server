import Foundation

// Types matching the server's /api/v1 JSON. Unknown keys are ignored and
// missing optional keys fall back to defaults, as in the Android app.

struct Meta: Decodable, Sendable {
    let name: String
    let version: String
    let apiVersion: Int
    let store: String

    enum CodingKeys: String, CodingKey {
        case name, version, store
        case apiVersion = "api_version"
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        name = try c.decode(String.self, forKey: .name)
        version = try c.decode(String.self, forKey: .version)
        apiVersion = try c.decode(Int.self, forKey: .apiVersion)
        store = try c.decodeIfPresent(String.self, forKey: .store) ?? ""
    }
}

struct Photo: Decodable, Hashable, Identifiable, Sendable {
    let id: Int64
    let copyId: Int64
    let contentType: String
    let originalName: String?
    let altText: String?

    enum CodingKeys: String, CodingKey {
        case id
        case copyId = "copy_id"
        case contentType = "content_type"
        case originalName = "original_name"
        case altText = "alt_text"
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(Int64.self, forKey: .id)
        copyId = try c.decode(Int64.self, forKey: .copyId)
        contentType = try c.decodeIfPresent(String.self, forKey: .contentType) ?? ""
        originalName = try c.decodeIfPresent(String.self, forKey: .originalName)
        altText = try c.decodeIfPresent(String.self, forKey: .altText)
    }
}

struct Cover: Decodable, Hashable, Identifiable, Sendable {
    let id: Int64
    let workId: Int64
    let status: String
    let source: String

    enum CodingKeys: String, CodingKey {
        case id, status, source
        case workId = "work_id"
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(Int64.self, forKey: .id)
        workId = try c.decode(Int64.self, forKey: .workId)
        status = try c.decode(String.self, forKey: .status)
        source = try c.decodeIfPresent(String.self, forKey: .source) ?? ""
    }
}

struct Copy: Decodable, Hashable, Identifiable, Sendable {
    let id: Int64
    let workId: Int64
    let format: String
    let platform: String?
    let storefront: String?
    let edition: String?
    let identifier: String?
    let condition: String?
    let location: String?
    let notes: String?
    let details: [String: JSONValue]
    let photos: [Photo]
    let version: Int64

    enum CodingKeys: String, CodingKey {
        case id, format, platform, storefront, edition, identifier, condition, location, notes, details, photos, version
        case workId = "work_id"
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(Int64.self, forKey: .id)
        workId = try c.decode(Int64.self, forKey: .workId)
        format = try c.decode(String.self, forKey: .format)
        platform = try c.decodeIfPresent(String.self, forKey: .platform)
        storefront = try c.decodeIfPresent(String.self, forKey: .storefront)
        edition = try c.decodeIfPresent(String.self, forKey: .edition)
        identifier = try c.decodeIfPresent(String.self, forKey: .identifier)
        condition = try c.decodeIfPresent(String.self, forKey: .condition)
        location = try c.decodeIfPresent(String.self, forKey: .location)
        notes = try c.decodeIfPresent(String.self, forKey: .notes)
        details = try c.decodeIfPresent([String: JSONValue].self, forKey: .details) ?? [:]
        photos = try c.decodeIfPresent([Photo].self, forKey: .photos) ?? []
        version = try c.decodeIfPresent(Int64.self, forKey: .version) ?? 1
    }
}

struct Work: Decodable, Hashable, Identifiable, Sendable {
    let id: Int64
    let category: String
    let title: String
    let year: Int?
    let creators: [String]
    let genres: [String]
    let notes: String?
    let details: [String: JSONValue]
    let copies: [Copy]
    let covers: [Cover]
    let version: Int64

    var acceptedCover: Cover? { covers.last { $0.status == "accepted" } }

    /// "Blade Runner (1982)"
    var titleWithYear: String { year.map { "\(title) (\($0))" } ?? title }

    enum CodingKeys: String, CodingKey {
        case id, category, title, year, creators, genres, notes, details, copies, covers, version
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(Int64.self, forKey: .id)
        category = try c.decode(String.self, forKey: .category)
        title = try c.decode(String.self, forKey: .title)
        year = try c.decodeIfPresent(Int.self, forKey: .year)
        creators = try c.decodeIfPresent([String].self, forKey: .creators) ?? []
        genres = try c.decodeIfPresent([String].self, forKey: .genres) ?? []
        notes = try c.decodeIfPresent(String.self, forKey: .notes)
        details = try c.decodeIfPresent([String: JSONValue].self, forKey: .details) ?? [:]
        copies = try c.decodeIfPresent([Copy].self, forKey: .copies) ?? []
        covers = try c.decodeIfPresent([Cover].self, forKey: .covers) ?? []
        version = try c.decodeIfPresent(Int64.self, forKey: .version) ?? 1
    }
}

struct WorkPage: Decodable, Sendable {
    let items: [Work]
    let total: Int
    let nextCursor: String?

    enum CodingKeys: String, CodingKey {
        case items, total
        case nextCursor = "next_cursor"
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        items = try c.decode([Work].self, forKey: .items)
        total = try c.decodeIfPresent(Int.self, forKey: .total) ?? items.count
        nextCursor = try c.decodeIfPresent(String.self, forKey: .nextCursor)
    }
}

struct FieldError: Decodable, Hashable, Sendable {
    let field: String
    let message: String

    init(field: String, message: String) {
        self.field = field
        self.message = message
    }

    enum CodingKeys: String, CodingKey { case field, message }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        field = try c.decodeIfPresent(String.self, forKey: .field) ?? ""
        message = try c.decode(String.self, forKey: .message)
    }
}

struct Option: Decodable, Hashable, Sendable {
    let value: String
    let label: String
    /// For formats: owned as a file or licence rather than a physical object.
    var digital: Bool? = nil
}

struct FieldKind: Decodable, Hashable, Sendable {
    let type: String
    let options: [Option]
    let maxLength: Int?

    init(type: String, options: [Option] = [], maxLength: Int? = nil) {
        self.type = type
        self.options = options
        self.maxLength = maxLength
    }

    enum CodingKeys: String, CodingKey {
        case type, options
        case maxLength = "max_length"
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        type = try c.decode(String.self, forKey: .type)
        options = try c.decodeIfPresent([Option].self, forKey: .options) ?? []
        maxLength = try c.decodeIfPresent(Int.self, forKey: .maxLength)
    }
}

struct FieldSchema: Decodable, Hashable, Identifiable, Sendable {
    let key: String
    let label: String
    let required: Bool
    let hint: String?
    let kind: FieldKind
    /// "always", "physical", "storefront" or a list of format keys, from the server.
    let appliesTo: [String]
    /// Only asked when this other field is set: a ticked flag or, with
    /// `dependsValues`, a choice with one of those values.
    let dependsOn: String?
    let dependsValues: [String]?

    var id: String { key }

    init(key: String, label: String, required: Bool = false, hint: String? = nil, kind: FieldKind,
         appliesTo: [String] = ["always"], dependsOn: String? = nil, dependsValues: [String]? = nil) {
        self.appliesTo = appliesTo
        self.dependsOn = dependsOn
        self.dependsValues = dependsValues
        self.key = key
        self.label = label
        self.required = required
        self.hint = hint
        self.kind = kind
    }

    enum CodingKeys: String, CodingKey {
        case key, label, required, hint, kind
        case appliesTo = "applies_to"
        case dependsOn = "depends_on"
        case dependsValues = "depends_values"
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        key = try c.decode(String.self, forKey: .key)
        label = try c.decode(String.self, forKey: .label)
        required = try c.decodeIfPresent(Bool.self, forKey: .required) ?? false
        hint = try c.decodeIfPresent(String.self, forKey: .hint)
        kind = try c.decode(FieldKind.self, forKey: .kind)
        if let one = try? c.decode(String.self, forKey: .appliesTo) {
            appliesTo = [one]
        } else {
            appliesTo = (try? c.decode([String].self, forKey: .appliesTo)) ?? ["always"]
        }
        dependsOn = try c.decodeIfPresent(String.self, forKey: .dependsOn)
        dependsValues = try c.decodeIfPresent([String].self, forKey: .dependsValues)
    }
}

struct CategorySchema: Decodable, Hashable, Identifiable, Sendable {
    let key: String
    let label: String
    let plural: String
    let workFields: [FieldSchema]
    let copyFields: [FieldSchema]

    var id: String { key }

    enum CodingKeys: String, CodingKey {
        case key, label, plural
        case workFields = "work_fields"
        case copyFields = "copy_fields"
    }
}

struct Categories: Decodable, Sendable {
    let items: [CategorySchema]
}
