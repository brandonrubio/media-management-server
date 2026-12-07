import Foundation
import Security

/// The server address and API token. The token is kept in the Keychain,
/// readable only while the device is unlocked and never synced or restored to
/// another device.
struct Credentials {
    struct Saved {
        let server: String
        let token: String
    }

    private let defaults: UserDefaults
    private let service = "org.mediainventory.app"
    private let account = "api-token"

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
    }

    func load() -> Saved? {
        guard let server = defaults.string(forKey: "server") else { return nil }
        var query = baseQuery
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess,
              let data = result as? Data,
              let token = String(data: data, encoding: .utf8)
        else { return nil }
        return Saved(server: server, token: token)
    }

    func save(server: String, token: String) {
        SecItemDelete(baseQuery as CFDictionary)
        var item = baseQuery
        item[kSecValueData as String] = Data(token.utf8)
        item[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        SecItemAdd(item as CFDictionary, nil)
        defaults.set(server, forKey: "server")
    }

    func clear() {
        SecItemDelete(baseQuery as CFDictionary)
        defaults.removeObject(forKey: "server")
    }

    private var baseQuery: [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
    }
}
