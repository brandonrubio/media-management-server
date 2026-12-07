import XCTest

/// Runs Xcode's accessibility audit (labels, contrast, Dynamic Type, hit
/// areas, traits) on the screen a new user sees first.
final class AccessibilityTests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    func testConnectScreenPassesAudit() throws {
        let app = XCUIApplication()
        app.launchArguments = ["-ui-testing"]
        app.launch()

        let server = app.textFields["Server address"]
        XCTAssertTrue(server.waitForExistence(timeout: 10))
        XCTAssertTrue(app.secureTextFields["API token"].exists)
        XCTAssertFalse(app.buttons["Connect"].isEnabled, "Connect needs an address first")

        try app.performAccessibilityAudit()

        server.tap()
        server.typeText("media.example")
        XCTAssertTrue(app.buttons["Connect"].isEnabled)
    }

    @MainActor
    func testConnectScreenWorksAtLargestTextSize() throws {
        let app = XCUIApplication()
        app.launchArguments = ["-ui-testing", "-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"]
        app.launch()

        XCTAssertTrue(app.textFields["Server address"].waitForExistence(timeout: 10))
        try app.performAccessibilityAudit(for: [.dynamicType, .textClipped])
    }
}
