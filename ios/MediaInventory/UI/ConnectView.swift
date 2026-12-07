import SwiftUI

/// Connect to a server with its address and an API token.
struct ConnectView: View {
    @Environment(AppModel.self) private var model
    @State private var server = ""
    @State private var token = ""
    @State private var status: String?
    @State private var isError = false
    @State private var busy = false

    var body: some View {
        Form {
            Section {
                Text("Enter your server's address and an API token. Create a token on the server under Settings, API tokens. Choose Read and write to add titles from this iPhone.")
            }
            Section {
                TextField("Server address", text: $server)
                    .keyboardType(.URL)
                    .textContentType(.URL)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
            } header: {
                Text("Server address")
            } footer: {
                Text("For example https://media.example.com")
            }
            Section {
                SecureField("API token", text: $token)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
            } header: {
                Text("API token")
            } footer: {
                Text("Paste it here. It is kept in this iPhone's Keychain.")
            }
            Section {
                Button("Connect", action: connect)
                    .disabled(busy || server.trimmingCharacters(in: .whitespaces).isEmpty)
                StatusText(text: status, isError: isError)
            }
        }
        .navigationTitle("Connect")
    }

    private func connect() {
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
