import Foundation
import XCTest
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif
@testable import MediaInventory

/// Answers requests in-process, so no server or network is needed.
final class StubProtocol: URLProtocol {
    nonisolated(unsafe) static var seen: [String] = []

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}

    override func startLoading() {
        let url = request.url!
        let auth = request.value(forHTTPHeaderField: "Authorization") ?? ""
        let body = request.httpBody.flatMap { String(data: $0, encoding: .utf8) } ?? Self.readStream(request.httpBodyStream)
        let query = url.query.map { "?" + $0 } ?? ""
        Self.seen.append("\(request.httpMethod ?? "") \(url.path)\(query) \(auth) \(body)".trimmingCharacters(in: .whitespaces))

        let (status, json): (Int, String)
        switch "\(request.httpMethod ?? "") \(url.path)" {
        case "GET /api/v1/meta":
            (status, json) = (200, #"{"name":"Media Inventory","version":"0.2.0","api_version":1,"extra":true}"#)
        case "GET /api/v1/works":
            (status, json) = (200, #"{"items":[{"id":1,"category":"film_tv","title":"Blade Runner","year":1982,"details":{"runtime":117,"sdh":true},"copies":[{"id":5,"work_id":1,"format":"uhd_blu_ray","photos":[]}]}],"total":1}"#)
        case "POST /api/v1/works":
            (status, json) = (422, #"{"title":"Invalid data","status":422,"detail":"title: Enter a title","errors":[{"field":"title","message":"Enter a title"},{"field":"copies[0].format","message":"Choose a format"}]}"#)
        case "POST /api/v1/copies/5/photos":
            (status, json) = (201, #"{"id":9,"copy_id":5,"content_type":"image/jpeg","alt_text":"Front"}"#)
        case "DELETE /api/v1/works/1":
            (status, json) = (204, "")
        default:
            (status, json) = (404, #"{"title":"Not found","status":404}"#)
        }
        let response = HTTPURLResponse(
            url: url,
            statusCode: status,
            httpVersion: "HTTP/1.1",
            headerFields: ["Content-Type": status >= 400 ? "application/problem+json" : "application/json"]
        )!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(json.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }

    /// URLSession moves bodies into a stream before protocols see them.
    private static func readStream(_ stream: InputStream?) -> String {
        guard let stream else { return "" }
        stream.open()
        defer { stream.close() }
        var data = Data()
        var buffer = [UInt8](repeating: 0, count: 4096)
        while stream.hasBytesAvailable {
            let n = stream.read(&buffer, maxLength: buffer.count)
            if n <= 0 { break }
            data.append(buffer, count: n)
        }
        return String(decoding: data, as: UTF8.self)
    }
}

final class ApiClientTests: XCTestCase {
    private func client() -> ApiClient {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [StubProtocol.self]
        return ApiClient(baseURL: "http://127.0.0.1:8080/", token: "secret", session: URLSession(configuration: config))
    }

    override func setUp() {
        StubProtocol.seen = []
    }

    func testReadsMetaAndSendsToken() async throws {
        let meta = try await client().meta()
        XCTAssertEqual(meta.apiVersion, 1)
        XCTAssertEqual(StubProtocol.seen, ["GET /api/v1/meta Bearer secret"])
    }

    func testListsWorksWithQuery() async throws {
        let page = try await client().works(query: "blade runner+", category: "film_tv")
        XCTAssertEqual(page.items.first?.title, "Blade Runner")
        XCTAssertEqual(page.items.first?.copies.first?.format, "uhd_blu_ray")
        XCTAssertEqual(page.items.first?.details["runtime"], .int(117))
        XCTAssertEqual(page.items.first?.details["sdh"], .bool(true))
        XCTAssertTrue(
            StubProtocol.seen.first?.hasPrefix("GET /api/v1/works?q=blade%20runner%2B&category=film_tv&limit=200") == true,
            StubProtocol.seen.description
        )
    }

    func testValidationErrorsCarryFields() async {
        do {
            _ = try await client().createWork(["category": .string("film_tv")])
            XCTFail("expected an error")
        } catch let error as ApiError {
            XCTAssertEqual(error.status, 422)
            XCTAssertEqual(error.fieldErrors.map(\.field), ["title", "copies[0].format"])
            XCTAssertEqual(error.message, "title: Enter a title")
        } catch {
            XCTFail("unexpected \(error)")
        }
        XCTAssertTrue(StubProtocol.seen.first?.contains(#"{"category":"film_tv"}"#) == true, StubProtocol.seen.description)
    }

    func testNotFoundHasPlainMessage() async {
        do {
            _ = try await client().work(99)
            XCTFail("expected an error")
        } catch let error as ApiError {
            XCTAssertEqual(error.status, 404)
            XCTAssertTrue(error.message.hasPrefix("Not found"))
        } catch {
            XCTFail("unexpected \(error)")
        }
    }

    func testUploadsPhotoWithAltText() async throws {
        let photo = try await client().uploadPhoto(copyId: 5, data: Data([1, 2, 3]), contentType: "image/jpeg", alt: "Front cover")
        XCTAssertEqual(photo.altText, "Front")
        XCTAssertTrue(StubProtocol.seen.first?.hasPrefix("POST /api/v1/copies/5/photos?alt=Front%20cover") == true)
    }

    func testDeleteAcceptsNoContent() async throws {
        try await client().deleteWork(1)
        XCTAssertEqual(StubProtocol.seen, ["DELETE /api/v1/works/1 Bearer secret"])
    }

    func testUnauthorizedExplainsWhatToDo() {
        let error = ApiClient.problem(status: 401, body: Data())
        XCTAssertTrue(error.message.hasPrefix("The token was not accepted"))
    }

    func testNormalizesServerAddress() {
        XCTAssertEqual(ApiClient.normalizeBase(" media.example/api/v1/ "), "https://media.example")
        XCTAssertEqual(ApiClient.normalizeBase("http://192.168.1.10:8080/"), "http://192.168.1.10:8080")
    }
}

final class FormTests: XCTestCase {
    private func field(_ key: String, _ type: String, _ options: [Option] = []) -> FieldSchema {
        FieldSchema(key: key, label: key, kind: FieldKind(type: type, options: options))
    }

    func testBuildsJSONFromTypedValues() {
        let fields = [field("title", "text"), field("year", "year"), field("genres", "list"), field("sdh", "flag"), field("notes", "long_text")]
        let json = Forms.fieldsToJSON(fields, ["title": " Alien ", "year": "1979", "genres": "Horror, Sci-fi,", "sdh": "true", "notes": "  "])
        XCTAssertEqual(json["title"], .string("Alien"))
        XCTAssertEqual(json["year"], .int(1979))
        XCTAssertEqual(json["genres"], .array([.string("Horror"), .string("Sci-fi")]))
        XCTAssertEqual(json["sdh"], .bool(true))
        XCTAssertNil(json["notes"])
    }

    func testMapsErrorKeysToForm() {
        XCTAssertEqual(Forms.errorKey(FieldError(field: "title", message: "x"), addingCopy: false), "work.title")
        XCTAssertEqual(Forms.errorKey(FieldError(field: "copies[0].format", message: "x"), addingCopy: false), "copy.format")
        XCTAssertEqual(Forms.errorKey(FieldError(field: "format", message: "x"), addingCopy: true), "copy.format")
    }

    func testDependentFieldsFollowTheirChoiceOrFlag() {
        let season = FieldSchema(key: "season", label: "Season", kind: FieldKind(type: "number", options: []),
                                 dependsOn: "contents", dependsValues: ["season", "season_part"])
        let seriesNumber = FieldSchema(key: "series_number", label: "No.", kind: FieldKind(type: "text", options: []),
                                       dependsOn: "is_series")
        let all = [field("contents", "choice"), season, seriesNumber]
        XCTAssertTrue(Forms.isVisible(season, in: all, values: ["contents": "season_part"]))
        XCTAssertFalse(Forms.isVisible(season, in: all, values: ["contents": "complete_series"]))
        XCTAssertFalse(Forms.isVisible(season, in: all, values: [:]))
        XCTAssertTrue(Forms.isVisible(seriesNumber, in: all, values: ["is_series": "true"]))
        XCTAssertFalse(Forms.isVisible(seriesNumber, in: all, values: ["is_series": "false"]))
    }

    func testLabelsUseOptionText() {
        let format = field("format", "choice", [Option(value: "dvd", label: "DVD")])
        XCTAssertEqual(Labels.value(format, .string("dvd")), "DVD")
        XCTAssertNil(Labels.value(field("sdh", "flag"), .bool(false)))
        XCTAssertEqual(Labels.value(field("cast", "list"), .array([.string("A"), .string("B")])), "A, B")
        XCTAssertEqual(Labels.value(field("runtime", "number"), .int(117)), "117")
    }
}
