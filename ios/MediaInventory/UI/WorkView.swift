import PhotosUI
import SwiftUI

/// One title: its details, every copy with photos, and actions.
struct WorkView: View {
    let client: ApiClient
    let id: Int64

    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var work: Work?
    @State private var status: String? = "Loading…"
    @State private var isError = false
    @State private var reload = 0
    @State private var confirmDelete = false
    @State private var photoCopy: Int64?
    @State private var showCamera = false
    @State private var showLibrary = false
    @State private var pickedItem: PhotosPickerItem?

    var body: some View {
        List {
            if status != nil {
                Section { StatusText(text: status, isError: isError) }
            }
            if let work {
                details(work)
                copies(work)
                Section {
                    NavigationLink("Add another copy or format", value: Route.newCopy(workId: work.id))
                    Button("Delete this title", role: .destructive) { confirmDelete = true }
                }
            }
        }
        .navigationTitle(work?.title ?? "Title")
        .navigationBarTitleDisplayMode(.inline)
        .task(id: reload) { await load() }
        .onAppear { if work != nil { reload += 1 } }
        .alert(
            "Delete “\(work?.title ?? "")”?",
            isPresented: $confirmDelete,
            actions: {
                Button("Delete", role: .destructive) { Task { await delete() } }
                Button("Keep it", role: .cancel) {}
            },
            message: {
                Text("This permanently deletes the title with its \(work?.copies.count ?? 0) copies and their photos.")
            }
        )
        .fullScreenCover(isPresented: $showCamera) {
            CameraPicker { image in
                if let data = image.jpegData(compressionQuality: 0.85) { upload(data) }
            }
            .ignoresSafeArea()
        }
        .photosPicker(isPresented: $showLibrary, selection: $pickedItem, matching: .images)
        .onChange(of: pickedItem) { _, item in
            guard let item else { return }
            pickedItem = nil
            Task {
                guard let raw = try? await item.loadTransferable(type: Data.self),
                      let data = UIImage(data: raw)?.jpegData(compressionQuality: 0.85)
                else {
                    isError = true
                    status = "That photo could not be read."
                    return
                }
                upload(data)
            }
        }
    }

    @ViewBuilder
    private func details(_ work: Work) -> some View {
        let schema = model.schema(for: work.category)
        Section {
            VStack(alignment: .leading, spacing: 4) {
                Text(work.titleWithYear)
                    .font(.title2.bold())
                    .accessibilityAddTraits(.isHeader)
                if let schema { Text(schema.label).foregroundStyle(.secondary) }
            }
            if let cover = work.acceptedCover {
                RemoteImage(client: client, path: "/covers/\(cover.id)/data", description: "Cover of \(work.title)")
            }
            ForEach(schema?.workFields.filter { $0.key != "title" && $0.key != "year" } ?? []) { field in
                if let text = Labels.value(field, Forms.workValue(work, field.key)) {
                    LabeledContent(field.label, value: text)
                }
            }
        }
    }

    @ViewBuilder
    private func copies(_ work: Work) -> some View {
        let schema = model.schema(for: work.category)
        ForEach(Array(work.copies.enumerated()), id: \.element.id) { index, copy in
            let number = index + 1
            Section("Copy \(number): \(Labels.copySummary(schema, copy))") {
                ForEach(schema?.copyFields.filter { $0.key != "format" } ?? []) { field in
                    if let text = Labels.value(field, Forms.copyValue(copy, field.key)) {
                        LabeledContent(field.label, value: text)
                    }
                }
                ForEach(Array(copy.photos.enumerated()), id: \.element.id) { n, photo in
                    RemoteImage(
                        client: client,
                        path: "/photos/\(photo.id)/data",
                        description: photo.altText ?? "Photo \(n + 1) of copy \(number) of \(work.title)"
                    )
                }
                if CameraPicker.isAvailable {
                    Button("Take a photo of copy \(number)") {
                        photoCopy = copy.id
                        showCamera = true
                    }
                }
                Button("Choose a photo for copy \(number)") {
                    photoCopy = copy.id
                    showLibrary = true
                }
            }
        }
    }

    private func load() async {
        do {
            work = try await client.work(id)
            if status == "Loading…" { status = nil }
        } catch is CancellationError {
            return
        } catch {
            isError = true
            status = "Could not load: \(error.localizedDescription)"
        }
    }

    private func upload(_ data: Data) {
        guard let copyId = photoCopy else { return }
        isError = false
        status = "Uploading photo…"
        Task {
            do {
                _ = try await client.uploadPhoto(copyId: copyId, data: data, contentType: "image/jpeg")
                status = "Photo added."
                reload += 1
            } catch {
                isError = true
                status = "Photo upload failed: \(error.localizedDescription)"
            }
        }
    }

    private func delete() async {
        guard let work else { return }
        do {
            try await client.deleteWork(work.id)
            dismiss()
        } catch {
            isError = true
            status = "Could not delete: \(error.localizedDescription)"
        }
    }
}
