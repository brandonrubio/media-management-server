import SwiftUI

/// Add a title (its fields and a first copy), or add a copy to `workId`.
/// The fields come from the server's schema, so new fields need no app update.
struct FormView: View {
    let client: ApiClient
    let categoryKey: String?
    let workId: Int64?
    let onSaved: (Int64) -> Void

    @Environment(AppModel.self) private var model
    @State private var category: CategorySchema?
    @State private var workTitle = ""
    @State private var values: [String: String] = [:]
    @State private var errors: [String: String] = [:]
    @State private var status: String?
    @State private var isError = false
    @State private var busy = false

    private var addingCopy: Bool { workId != nil }

    private var heading: String {
        if addingCopy { return "Add a copy of “\(workTitle)”" }
        return "Add a \(category?.label.lowercased() ?? "title")"
    }

    var body: some View {
        Form {
            if let category {
                if !errors.isEmpty {
                    Section {
                        StatusText(text: errorSummary, isError: true)
                    }
                }
                if !addingCopy {
                    Section("Title") {
                        ForEach(category.workFields.filter { Forms.isVisible($0, in: category.workFields, values: fields("work.")) }) { field in
                            SchemaField(field: field, value: binding("work.\(field.key)"), error: errors["work.\(field.key)"])
                        }
                    }
                }
                Section(addingCopy ? "The copy" : "Your copy") {
                    ForEach(category.copyFields.filter { Forms.isVisible($0, in: category.copyFields, values: fields("copy.")) }) { field in
                        SchemaField(field: field, value: binding("copy.\(field.key)"), error: errors["copy.\(field.key)"])
                    }
                }
                Section {
                    Button(addingCopy ? "Add copy" : "Add title") { save(category) }
                        .disabled(busy)
                    StatusText(text: status, isError: isError)
                }
            } else {
                StatusText(text: status ?? "Loading…", isError: status != nil)
            }
        }
        .navigationTitle(heading)
        .navigationBarTitleDisplayMode(.inline)
        .task { await loadCategory() }
    }

    private var errorSummary: String {
        let count = errors.count == 1 ? "There is 1 problem: " : "There are \(errors.count) problems: "
        return count + errors.values.sorted().joined(separator: " ")
    }

    private func binding(_ key: String) -> Binding<String> {
        Binding(get: { values[key, default: ""] }, set: { values[key] = $0 })
    }

    private func loadCategory() async {
        if let workId {
            do {
                let work = try await client.work(workId)
                workTitle = work.title
                if let schema = model.schema(for: work.category) {
                    category = schema
                } else {
                    category = try await client.categories().items.first { $0.key == work.category }
                }
            } catch {
                isError = true
                status = "Could not load: \(error.localizedDescription)"
            }
        } else {
            category = model.schema(for: categoryKey)
            if category == nil { status = "That category is not on this server." }
        }
    }

    private func fields(_ prefix: String) -> [String: String] {
        Dictionary(uniqueKeysWithValues: values.compactMap { key, value in
            key.hasPrefix(prefix) ? (String(key.dropFirst(prefix.count)), value) : nil
        })
    }

    private func save(_ category: CategorySchema) {
        busy = true
        errors = [:]
        isError = false
        status = "Saving…"
        let copy = Forms.fieldsToJSON(category.copyFields, fields("copy."))
        let work = Forms.fieldsToJSON(category.workFields, fields("work."))
        Task {
            defer { busy = false }
            do {
                if let workId {
                    _ = try await client.addCopy(workId: workId, copy)
                    onSaved(workId)
                } else {
                    var body = work
                    body["category"] = .string(category.key)
                    if !copy.isEmpty { body["copies"] = .array([.object(copy)]) }
                    onSaved(try await client.createWork(body).id)
                }
            } catch let error as ApiError {
                var found: [String: String] = [:]
                for fieldError in error.fieldErrors {
                    found[Forms.errorKey(fieldError, addingCopy: addingCopy)] = fieldError.message
                }
                errors = found
                isError = true
                status = found.isEmpty ? error.message : nil
            } catch {
                isError = true
                status = "Could not save: \(error.localizedDescription)"
            }
        }
    }
}
