import SwiftUI
import UIKit

/// Asks VoiceOver to read a message now.
@MainActor
func announce(_ text: String) {
    AccessibilityNotification.Announcement(text).post()
}

extension Color {
    /// Buttons and links: the system blue is about 4:1 on white, under the
    /// 4.5:1 that text needs, so use a deeper blue in light mode (over 6:1)
    /// and a lighter one on dark backgrounds.
    static let accentText = Color(uiColor: UIColor { traits in
        traits.userInterfaceStyle == .dark
            ? UIColor(red: 0.45, green: 0.68, blue: 1.0, alpha: 1)
            : UIColor(red: 0.0, green: 0.33, blue: 0.78, alpha: 1)
    })

    /// Error text: the system red is about 3.5:1 on white, so use a darker
    /// red in light mode (over 6:1) and a lighter one in dark mode.
    static let errorText = Color(uiColor: UIColor { traits in
        traits.userInterfaceStyle == .dark
            ? UIColor(red: 1.0, green: 0.45, blue: 0.42, alpha: 1)
            : UIColor(red: 0.75, green: 0.0, blue: 0.0, alpha: 1)
    })
}

/// A status or error message that VoiceOver reads as soon as it appears or changes.
struct StatusText: View {
    let text: String?
    var isError = false

    var body: some View {
        if let text, !text.isEmpty {
            // In a stack, the text keeps its own height instead of taking the
            // list row's minimum height, so it visibly grows with Dynamic Type.
            VStack(alignment: .leading) {
                Text(text)
                    .font(.body)
                    .foregroundStyle(isError ? Color.errorText : Color.primary)
            }
            .onChange(of: text, initial: true) { _, new in announce(new) }
        }
    }
}

/// A text input with a visible label above and help below, inside one list
/// row. Section headers and footers would stop growing with Dynamic Type, so
/// they are not used for this. VoiceOver reads the label, then the help.
struct LabelledInput<Field: View>: View {
    let label: String
    var help: String?
    var error: String?
    @ViewBuilder let field: Field

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label)
                .font(.subheadline.weight(.semibold))
                .accessibilityHidden(true)
            field
                .accessibilityLabel(label)
                .accessibilityHint([error, help].compactMap { $0 }.joined(separator: ". "))
            if let help {
                Text(help)
                    .font(.footnote)
                    .accessibilityHidden(true)
            }
            if let error {
                Text(error)
                    .font(.footnote)
                    .foregroundStyle(Color.errorText)
                    .accessibilityHidden(true)
            }
        }
        .padding(.vertical, 2)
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
        if field.kind.type == "flag" || !field.kind.options.isEmpty {
            VStack(alignment: .leading, spacing: 6) {
                choice
                if let hint {
                    Text(hint)
                        .font(.footnote)
                        .accessibilityHidden(true)
                }
                if let error {
                    Text(error)
                        .font(.footnote)
                        .foregroundStyle(Color.errorText)
                        .accessibilityHidden(true)
                }
            }
            .padding(.vertical, 2)
        } else {
            LabelledInput(label: label, help: hint, error: error) { textField }
        }
    }

    @ViewBuilder
    private var choice: some View {
        if field.kind.type == "flag" {
            Toggle(label, isOn: Binding(
                get: { value == "true" },
                set: { value = $0 ? "true" : "" }
            ))
            .accessibilityHint(spokenHint)
        } else {
            Picker(label, selection: $value) {
                Text(field.required ? "Choose one" : "Not specified").tag("")
                ForEach(field.kind.options, id: \.value) { option in
                    Text(option.label).tag(option.value)
                }
            }
            .accessibilityHint(spokenHint)
        }
    }

    @ViewBuilder
    private var textField: some View {
        switch field.kind.type {
        case "long_text":
            TextField(label, text: $value, prompt: Text(""), axis: .vertical)
                .lineLimit(3...)
        case "number", "year":
            TextField(label, text: $value, prompt: Text(""))
                .keyboardType(.numberPad)
        default:
            TextField(label, text: $value, prompt: Text(""))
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
