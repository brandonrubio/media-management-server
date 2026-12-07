import SwiftUI
import UIKit

/// Asks VoiceOver to read a message now.
@MainActor
func announce(_ text: String) {
    AccessibilityNotification.Announcement(text).post()
}

/// A status or error message that VoiceOver reads as soon as it appears or changes.
struct StatusText: View {
    let text: String?
    var isError = false

    var body: some View {
        if let text, !text.isEmpty {
            Text(text)
                .font(.body)
                .foregroundStyle(isError ? Color.red : Color.primary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .onChange(of: text, initial: true) { _, new in announce(new) }
        }
    }
}

/// One schema field as the right control, with its label, hint and error.
struct SchemaField: View {
    let field: FieldSchema
    @Binding var value: String
    let error: String?

    private var label: String { field.required ? "\(field.label) (required)" : field.label }

    private var hint: String? {
        field.hint ?? (field.kind.type == "list" ? "Separate several with commas." : nil)
    }

    /// Error first, then the hint, for VoiceOver.
    private var spokenHint: String {
        [error, hint].compactMap { $0 }.joined(separator: ". ")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            control
            if let hint {
                Text(hint)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)
            }
            if let error {
                Text(error)
                    .font(.footnote)
                    .foregroundStyle(.red)
                    .accessibilityHidden(true)
            }
        }
        .padding(.vertical, 2)
    }

    @ViewBuilder
    private var control: some View {
        if field.kind.type == "flag" {
            Toggle(label, isOn: Binding(
                get: { value == "true" },
                set: { value = $0 ? "true" : "" }
            ))
            .accessibilityHint(spokenHint)
        } else if !field.kind.options.isEmpty {
            Picker(label, selection: $value) {
                Text(field.required ? "Choose one" : "Not specified").tag("")
                ForEach(field.kind.options, id: \.value) { option in
                    Text(option.label).tag(option.value)
                }
            }
            .accessibilityHint(spokenHint)
        } else {
            VStack(alignment: .leading, spacing: 4) {
                // The visible label stays when the field has text; VoiceOver
                // reads the field's own label instead.
                Text(label)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)
                textField
                    .accessibilityLabel(label)
                    .accessibilityHint(spokenHint)
            }
        }
    }

    @ViewBuilder
    private var textField: some View {
        switch field.kind.type {
        case "long_text":
            TextField(label, text: $value, axis: .vertical)
                .lineLimit(3...)
        case "number", "year":
            TextField(label, text: $value)
                .keyboardType(.numberPad)
        default:
            TextField(label, text: $value)
        }
    }
}

/// An image from the server, or its description while it loads or if it fails.
struct RemoteImage: View {
    let client: ApiClient
    let path: String
    let description: String

    @State private var image: UIImage?

    var body: some View {
        Group {
            if let image {
                Image(uiImage: image)
                    .resizable()
                    .scaledToFit()
                    .frame(maxWidth: .infinity, maxHeight: 360)
                    .accessibilityLabel(description)
            } else {
                Text(description)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
        }
        .task(id: path) {
            if let data = try? await client.imageData(path) {
                image = UIImage(data: data)
            }
        }
    }
}

/// A file to hand to the share sheet.
struct SharedFile: Identifiable {
    let url: URL
    var id: URL { url }
}

/// The system share sheet.
struct ShareSheet: UIViewControllerRepresentable {
    let items: [Any]

    func makeUIViewController(context: Context) -> UIActivityViewController {
        UIActivityViewController(activityItems: items, applicationActivities: nil)
    }

    func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}

/// The camera, returning one photo.
struct CameraPicker: UIViewControllerRepresentable {
    let onImage: (UIImage) -> Void
    @Environment(\.dismiss) private var dismiss

    static var isAvailable: Bool { UIImagePickerController.isSourceTypeAvailable(.camera) }

    func makeUIViewController(context: Context) -> UIImagePickerController {
        let picker = UIImagePickerController()
        picker.sourceType = .camera
        picker.delegate = context.coordinator
        return picker
    }

    func updateUIViewController(_ controller: UIImagePickerController, context: Context) {}

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    @MainActor
    final class Coordinator: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        let parent: CameraPicker

        init(_ parent: CameraPicker) { self.parent = parent }

        func imagePickerController(
            _ picker: UIImagePickerController,
            didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]
        ) {
            if let image = info[.originalImage] as? UIImage { parent.onImage(image) }
            parent.dismiss()
        }

        func imagePickerControllerDidCancel(_ picker: UIImagePickerController) {
            parent.dismiss()
        }
    }
}
