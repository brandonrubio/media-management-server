import SwiftUI

/// The inventory: filter by category, search, open a title, add one, export.
struct BrowseView: View {
    let client: ApiClient

    @Environment(AppModel.self) private var model
    @State private var category: String?
    @State private var query = ""
    @State private var works: [Work] = []
    @State private var status: String?
    @State private var isError = false
    @State private var reload = 0
    @State private var exportFile: SharedFile?

    private var addTo: CategorySchema? { model.schema(for: category) ?? model.schemas.first }

    var body: some View {
        List {
            Section {
                Picker("Show", selection: $category) {
                    Text("Everything").tag(String?.none)
                    ForEach(model.schemas) { schema in
                        Text(schema.plural).tag(Optional(schema.key))
                    }
                }
                if let addTo {
                    NavigationLink(value: Route.newWork(category: addTo.key)) {
                        Text("Add \(addTo.label.lowercased())")
                    }
                }
                StatusText(text: status, isError: isError)
            }
            Section {
                ForEach(works) { work in
                    NavigationLink(value: Route.work(work.id)) {
                        WorkRow(work: work, schema: model.schema(for: work.category))
                    }
                }
            }
        }
        .navigationTitle("Inventory")
        .searchable(text: $query, prompt: "Title, people, platform or ISBN")
        .onSubmit(of: .search) { reload += 1 }
        .onChange(of: query) { _, new in if new.isEmpty { reload += 1 } }
        .task(id: "\(category ?? "")|\(reload)") { await load() }
        .task { await loadSchemas() }
        .refreshable { await load() }
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Menu("More") {
                    Button("Export everything") { Task { await export() } }
                    Button("Disconnect", role: .destructive) { model.disconnect() }
                }
            }
        }
        .sheet(item: $exportFile) { file in
            ShareSheet(items: [file.url])
        }
    }

    private func loadSchemas() async {
        guard model.schemas.isEmpty else { return }
        if let categories = try? await client.categories() { model.schemas = categories.items }
    }

    private func load() async {
        isError = false
        if works.isEmpty { status = "Loading…" }
        do {
            let page = try await client.works(query: query, category: category)
            works = page.items
            let trimmed = query.trimmingCharacters(in: .whitespaces)
            switch page.total {
            case 0 where !trimmed.isEmpty: status = "No titles match “\(trimmed)”."
            case 0: status = "No titles yet."
            default: status = Labels.titles(page.total) + "."
            }
        } catch is CancellationError {
            return
        } catch {
            isError = true
            status = "Could not load: \(error.localizedDescription)"
        }
    }

    private func export() async {
        isError = false
        status = "Preparing the export…"
        do {
            exportFile = SharedFile(url: try await client.export())
            status = nil
        } catch {
            isError = true
            status = "Export failed: \(error.localizedDescription)"
        }
    }
}

private struct WorkRow: View {
    let work: Work
    let schema: CategorySchema?

    var body: some View {
        let formats = work.copies.map { Labels.copySummary(schema, $0) }.joined(separator: "; ")
        let detail = [schema?.label, formats.isEmpty ? nil : formats].compactMap { $0 }.joined(separator: ": ")
        VStack(alignment: .leading, spacing: 2) {
            Text(work.titleWithYear)
            if !detail.isEmpty {
                Text(detail)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }
        }
        .accessibilityElement(children: .combine)
    }
}
