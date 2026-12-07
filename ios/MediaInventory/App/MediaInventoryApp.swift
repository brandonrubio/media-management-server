import SwiftUI

@main
struct MediaInventoryApp: App {
    @State private var model = AppModel()

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(model)
                .tint(.accentText)
        }
    }
}

/// Where the user can go from the inventory list.
enum Route: Hashable {
    case work(Int64)
    case newWork(category: String)
    case newCopy(workId: Int64)
}

/// The connection, the category schemas and the navigation path.
@MainActor
@Observable
final class AppModel {
    var client: ApiClient?
    var schemas: [CategorySchema] = []
    var path: [Route] = []

    private let credentials: Credentials

    init(credentials: Credentials = Credentials()) {
        self.credentials = credentials
        // UI tests start from a clean slate on the Connect screen.
        if ProcessInfo.processInfo.arguments.contains("-ui-testing") {
            credentials.clear()
        }
        if let saved = credentials.load() {
            client = ApiClient(baseURL: saved.server, token: saved.token)
        }
    }

    func connected(_ client: ApiClient, token: String, schemas: [CategorySchema]) {
        credentials.save(server: client.base, token: token)
        self.schemas = schemas
        self.path = []
        self.client = client
    }

    func disconnect() {
        credentials.clear()
        client = nil
        schemas = []
        path = []
    }

    func schema(for key: String?) -> CategorySchema? {
        schemas.first { $0.key == key }
    }
}

struct RootView: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        @Bindable var model = model
        if let client = model.client {
            NavigationStack(path: $model.path) {
                BrowseView(client: client)
                    .navigationDestination(for: Route.self) { route in
                        switch route {
                        case .work(let id):
                            WorkView(client: client, id: id)
                        case .newWork(let category):
                            FormView(client: client, categoryKey: category, workId: nil) { id in
                                model.path.removeLast()
                                model.path.append(.work(id))
                            }
                        case .newCopy(let workId):
                            FormView(client: client, categoryKey: nil, workId: workId) { _ in
                                model.path.removeLast()
                            }
                        }
                    }
            }
        } else {
            NavigationStack {
                ConnectView()
            }
        }
    }
}
