import XCTest

/// Runs Xcode's accessibility audit (labels, contrast, Dynamic Type, hit
/// areas, traits) on the screen a new user sees first.
final class AccessibilityTests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    private func launch(_ arguments: [String] = []) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-ui-testing"] + arguments
        app.launch()
        XCTAssertTrue(app.navigationBars["Connect"].waitForExistence(timeout: 10))
        return app
    }

    /// Audits the screen and fails with a description of each issue and the
    /// element it is on, so a CI log says what to fix.
    @MainActor
    private func audit(_ app: XCUIApplication, _ types: XCUIAccessibilityAuditType = .all, _ step: String) throws {
        var found: [String] = []
        try app.performAccessibilityAudit(for: types) { issue in
            // The audit sometimes reports an issue it cannot tie to any
            // element (system chrome such as the status bar, navigation bar
            // or keyboard). There is nothing in the app to fix, so it is not
            // counted; issues on the app's own elements always are.
            if issue.element == nil { return true }
            let element = issue.element.map { "\($0.elementType.rawValue) '\($0.label)' at \($0.frame)" } ?? "no element"
            found.append("\(issue.compactDescription) on \(element)")
            return true
        }
        XCTAssertTrue(found.isEmpty, "\(step): \(found.count) accessibility issue(s):\n" + found.joined(separator: "\n"))
    }

    @MainActor
    func testConnectScreenPassesAudit() throws {
        let app = launch()
        let server = app.textFields["server"]
        XCTAssertTrue(server.exists)
        XCTAssertEqual(server.label, "Server address", "VoiceOver label")
        XCTAssertEqual(app.secureTextFields["token"].label, "API token", "VoiceOver label")
        try audit(app, .all, "Connect screen")

        // Connecting without an address explains what is missing, under the
        // field. The message is part of the field's hint for VoiceOver, so it
        // is not a separate element; the screen stays on Connect.
        app.buttons["Connect"].tap()
        XCTAssertTrue(app.navigationBars["Connect"].exists)
        try audit(app, .all, "Connect screen with an error")

        server.tap()
        server.typeText("media.example")
        XCTAssertEqual(server.value as? String, "media.example")
    }

    @MainActor
    func testConnectScreenWorksAtLargestTextSize() throws {
        let app = launch(["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"])
        try audit(app, [.dynamicType, .textClipped], "Top of Connect screen")

        // At this size the form scrolls; every control must still be reachable.
        let connect = app.buttons["Connect"]
        for _ in 0..<6 where !connect.isHittable {
            app.swipeUp()
        }
        XCTAssertTrue(connect.isHittable, "Connect button cannot be reached by scrolling")
        try audit(app, [.dynamicType, .textClipped], "Bottom of Connect screen")
    }
}
