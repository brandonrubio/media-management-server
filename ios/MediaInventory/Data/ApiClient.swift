import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// A failed request, with the server's message and any per-field errors.
struct ApiError: LocalizedError, Sendable {
    let status: Int
    let message: String
    var fieldErrors: [FieldError] = []

    var errorDescription: String? { message }
}

/// A small client for a Media Inventory server's /api/v1, using URLSession.
final class ApiClient: Sendable {
    let base: String
    private let token: String
    private let session: URLSession

    init(baseURL: String, token: String, session: URLSession = .shared) {
        self.base = ApiClient.normalizeBase(baseURL)
        self.token = token
        self.session = session
    }

    func meta() async throws -> Meta { try await get("/meta") }

    func categories() async throws -> Categories { try await get("/categories") }

    func works(query: String = "", category: String? = nil, limit: Int = 200) async throws -> WorkPage {
        var params: [String] = []
        let trimmed = query.trimmingCharacters(in: .whitespaces)
        if !trimmed.isEmpty { params.append("q=" + ApiClient.encode(trimmed)) }
        if let category { params.append("category=" + ApiClient.encode(category)) }
        params.append("limit=\(limit)")
        return try await get("/works?" + params.joined(separator: "&"))
    }

    func work(_ id: Int64) async throws -> Work { try await get("/works/\(id)") }

    func createWork(_ body: [String: JSONValue]) async throws -> Work {
        try await send("POST", "/works", body)
    }

    func addCopy(workId: Int64, _ body: [String: JSONValue]) async throws -> Copy {
        try await send("POST", "/works/\(workId)/copies", body)
    }

    func deleteWork(_ id: Int64) async throws {
        _ = try await request("DELETE", "/works/\(id)")
    }

    func uploadPhoto(copyId: Int64, data: Data, contentType: String, alt: String? = nil) async throws -> Photo {
        var path = "/copies/\(copyId)/photos"
        if let alt, !alt.trimmingCharacters(in: .whitespaces).isEmpty { path += "?alt=" + ApiClient.encode(alt) }
        let bytes = try await request("POST", path, body: data, contentType: contentType)
        return try ApiClient.decoder.decode(Photo.self, from: bytes)
    }

    func imageData(_ path: String) async throws -> Data { try await request("GET", path) }

    /// Downloads the portable archive to a temporary file and returns its URL.
    func export() async throws -> URL {
        let bytes = try await request("GET", "/export")
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("media-inventory.tar")
        try bytes.write(to: url, options: .atomic)
        return url
    }

    // MARK: - Plumbing

    private static let decoder = JSONDecoder()

    private func get<T: Decodable>(_ path: String) async throws -> T {
        try ApiClient.decoder.decode(T.self, from: try await request("GET", path))
    }

    private func send<T: Decodable>(_ method: String, _ path: String, _ body: [String: JSONValue]) async throws -> T {
        let data = try JSONEncoder().encode(body)
        return try ApiClient.decoder.decode(T.self, from: try await request(method, path, body: data, contentType: "application/json"))
    }

    private func request(_ method: String, _ path: String, body: Data? = nil, contentType: String? = nil) async throws -> Data {
        guard let url = URL(string: base + "/api/v1" + path) else {
            throw ApiError(status: 0, message: "That is not a valid server address.")
        }
        var request = URLRequest(url: url, timeoutInterval: 60)
        request.httpMethod = method
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        if !token.isEmpty { request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        if let body {
            request.httpBody = body
            request.setValue(contentType ?? "application/octet-stream", forHTTPHeaderField: "Content-Type")
        }
        let (data, response) = try await session.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard (200..<300).contains(status) else { throw ApiClient.problem(status: status, body: data) }
        return data
    }

    /// Turns an RFC 9457 problem document into an error people can act on.
    static func problem(status: Int, body: Data) -> ApiError {
        let json = (try? JSONSerialization.jsonObject(with: body)) as? [String: Any]
        let detail = (json?["detail"] as? String) ?? (json?["title"] as? String) ?? "The server answered \(status)"
        var errors: [FieldError] = []
        if let list = json?["errors"] as? [[String: Any]] {
            errors = list.compactMap { item in
                guard let message = item["message"] as? String else { return nil }
                return FieldError(field: item["field"] as? String ?? "", message: message)
            }
        }
        let message: String
        switch status {
        case 401: message = "The token was not accepted. Check it or create a new one in the server's settings."
        case 403: message = "This token cannot make changes. \(detail)"
        case 404: message = "Not found. It may have been deleted."
        case 412: message = "Someone else changed this. Reload and try again."
        default: message = detail
        }
        return ApiError(status: status, message: message, fieldErrors: errors)
    }

    /// "media.example/api/v1/" → "https://media.example"
    static func normalizeBase(_ url: String) -> String {
        var base = url.trimmingCharacters(in: .whitespacesAndNewlines)
        while base.hasSuffix("/") { base.removeLast() }
        if !base.hasPrefix("http://") && !base.hasPrefix("https://") { base = "https://" + base }
        if base.hasSuffix("/api/v1") { base.removeLast("/api/v1".count) }
        return base
    }

    /// Percent-encodes a query value, including "+" and "&".
    static func encode(_ value: String) -> String {
        var allowed = CharacterSet.alphanumerics
        allowed.insert(charactersIn: "-._~")
        return value.addingPercentEncoding(withAllowedCharacters: allowed) ?? value
    }
}
