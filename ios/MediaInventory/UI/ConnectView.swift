import SwiftUI

/// Connect to a server with its address and an API token.
struct ConnectView: View {
    @Environment(AppModel.self) private var model
    @State private var server = ""
    @State private var token = ""
    @State private var status: String?
    @State private var serverError: String?
    @State private var isError = false
    @State private var busy = false

    var body: some View {
        Form {
            Section {
                Text("Enter your server's address and an API token. Create a token on the server under Settings, API tokens. Choose Read and write to add titles from this iPhone.")
            }
            Section {
                LabelledInput(label: "Server address", help: "For example https://media.example.com", error: serverError) {
                    TextField("Server address", text: $server, prompt: Text(""))
                        .keyboardType(.URL)
                        .textContentType(.URL)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .accessibilityIdentifier("server")
                }
            }
            Section {
                LabelledInput(label: "API token", help: "Paste it here. It is kept in this iPhone's Keychain.") {
                    SecureField("API token", text: $token, prompt: Text(""))
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .accessibilityIdentifier("token")
                }
            }
            Section {
                Button("Connect", action: connect)
                    .disabled(busy)
            }
            if status != nil {
                Section {
                    StatusText(text: status, isError: isError)
                }
            }
        }
        // Rows take their content's height, so a one-line message still grows
        // with Dynamic Type instead of sitting inside the minimum row height.
        .environment(\.defaultMinListRowHeight, 0)
        .navigationTitle("Connect")
    }

    private func connect() {
        guard !server.trimmingCharacters(in: .whitespaces).isEmpty else {
            // Shown under the field it is about, and read as part of its hint.
            status = nil
            serverError = "Enter your server's address."
            announce("Enter your server's address.")
            return
        }
        serverError = nil
        busy = true
        isError = false
        status = "Connecting…"
        let key = token.trimmingCharacters(in: .whitespacesAndNewlines)
        let client = ApiClient(baseURL: server, token: key)
        Task {
            defer { busy = false }
            do {
                let meta = try await client.meta()
                guard meta.apiVersion == 1 else {
                    isError = true
                    status = "This server speaks a different version (\(meta.apiVersion)). Update the app or the server."
                    return
                }
                _ = try await client.works(limit: 1)
                let categories = try await client.categories()
                status = nil
                model.connected(client, token: key, schemas: categories.items)
            } catch {
                isError = true
                status = "Could not connect: \(error.localizedDescription)"
            }
        }
    }
}
