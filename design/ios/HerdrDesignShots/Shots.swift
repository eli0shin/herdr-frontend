import XCTest

/// Walks the design build through every screen and state, the way a person taps through it,
/// and saves a screenshot of each into `SHOTS_DIR` (`scripts/ios-design-shots` passes it as
/// `TEST_RUNNER_SHOTS_DIR`). Keys, pastes, long presses and rotations are real events, so the
/// screenshots show the system's own keyboard, menus and selection.
final class Shots: XCTestCase {
    private var app = XCUIApplication()
    private var prefix = ""

    override func setUp() {
        continueAfterFailure = true
    }

    private var dir: URL {
        let path = ProcessInfo.processInfo.environment["SHOTS_DIR"] ?? NSTemporaryDirectory()
        return URL(fileURLWithPath: path)
    }

    private func shot(_ name: String, settle: TimeInterval = 1.2) {
        Thread.sleep(forTimeInterval: settle)
        let png = XCUIScreen.main.screenshot().pngRepresentation
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try? png.write(to: dir.appendingPathComponent("\(prefix)-\(name).png"))
    }

    @discardableResult
    private func launch(_ args: [String] = [], _ orientation: UIDeviceOrientation = .portrait) -> XCUIApplication {
        app.terminate()
        XCUIDevice.shared.orientation = orientation
        app = XCUIApplication()
        app.launchArguments = ["-resetState"] + args
        app.launch()
        _ = app.wait(for: .runningForeground, timeout: 30)
        Thread.sleep(forTimeInterval: 1.5)
        return app
    }

    private func tap(_ q: XCUIElementQuery, _ id: String, timeout: TimeInterval = 8) {
        let e = q[id].firstMatch
        if e.waitForExistence(timeout: timeout) { e.tap() } else { XCTFail("no \(id)") }
    }

    private var terminal: XCUIElement { app.descendants(matching: .any)["terminal"].firstMatch }

    private func showKeyboard() {
        if terminal.waitForExistence(timeout: 8) { terminal.tap() }
        _ = app.keyboards.firstMatch.waitForExistence(timeout: 8)
    }

    private func keyBar(_ id: String) -> XCUIElement { app.buttons[id].firstMatch }

    private func setPasteboard(_ s: String) {
        UIPasteboard.general.string = s
    }

    /// Long-presses a field and picks Paste from the system's edit menu.
    private func pasteInto(_ field: XCUIElement, menuShot: String? = nil) {
        guard field.waitForExistence(timeout: 8) else { return XCTFail("no field") }
        field.tap()
        Thread.sleep(forTimeInterval: 0.6)
        field.press(forDuration: 1.0)
        let paste = app.menuItems["Paste"].firstMatch
        if paste.waitForExistence(timeout: 4) {
            if let menuShot { shot(menuShot, settle: 0.5) }
            paste.tap()
        } else {
            XCTFail("no Paste in the edit menu")
        }
    }

    // MARK: iPad mini

    func testPad() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad)
        prefix = "ipad"
        let L = UIDeviceOrientation.landscapeLeft

        // Root: the Agents list beside the terminal, as on the desktop.
        launch([], L)
        shot("l-agents")
        // The sidebar column: the app's areas.
        launch(["-sidebar"], L)
        shot("l-sidebar")

        // ctrl-b hides the Agents list; a split tab shows its panes side by side.
        launch(["-open", "port", "-hardwareKeyboard"], L)
        app.typeKey("b", modifierFlags: .control)
        shot("l-hidden-agents")
        launch(["-open", "port", "-hideAgents"], L)
        tap(app.buttons, "terminal-title")
        shot("l-goto")

        // The keyboard, the key bar and its modifiers.
        launch([], L)
        showKeyboard()
        shot("l-keyboard")
        keyBar("ctrl").tap()
        shot("l-keybar-ctrl-pending")
        keyBar("ctrl").tap()
        keyBar("ctrl").doubleTap()
        shot("l-keybar-ctrl-latched")
        keyBar("ctrl").tap()
        // Paste: the edit menu on a tap, and the key bar's paste button.
        setPasteboard("gh pr view 92 --web")
        terminal.tap()
        shot("l-edit-menu", settle: 1.0)
        app.menuItems["Paste"].firstMatch.tapIfExists()
        shot("l-pasted")
        keyBar("Hide Keyboard").tapIfExists()
        shot("l-keyboard-hidden")

        // Portrait.
        launch(["-hideAgents"], .portrait)
        shot("p-terminal")
        launch([], .portrait)
        shot("p-agents")
        launch(["-hideAgents"], .portrait)
        showKeyboard()
        shot("p-keyboard")

        // Hardware keyboard: the jump keys, then a label; the prefix.
        launch(["-hardwareKeyboard"], L)
        app.typeKey(";", modifierFlags: .control)
        shot("l-jump")
        launch(["-hardwareKeyboard", "-hideAgents"], L)
        app.typeKey(";", modifierFlags: .control)
        shot("l-jump-from-hidden")
        app.typeKey("8", modifierFlags: [])
        shot("l-jump-done")
        launch(["-hardwareKeyboard", "-prefix", "-hideAgents"], L)
        shot("l-prefix")

        // The Agents header's popups, as on the desktop.
        launch(["-popup", "filter"], L)
        shot("l-machine-filter")
        launch(["-popup", "sort"], L)
        shot("l-sort")

        // Spaces.
        launch(["-section", "spaces"], L)
        shot("l-spaces")
        launch(["-section", "spaces"], .portrait)
        shot("p-spaces")

        // Machines and Add Machine, variant A (desktop popups).
        launch(["-popup", "machines"], L)
        shot("l-machines-a")
        tap(app.buttons, "pmachine-buildbox")
        shot("l-machines-a-menu")
        launch(["-popup", "add"], L)
        shot("l-add-a")
        launch(["-popup", "add"], .portrait)
        shot("p-add-a")

        // Variant B (native).
        for (m, name) in [("MacBook", "connected"), ("devbox", "relayed"), ("omarchy", "offline"), ("buildbox", "error")] {
            launch(["-machines", "native", "-section", "machines", "-machine", m], L)
            shot("l-machines-b-\(name)")
        }
        launch(["-machines", "native", "-section", "machines", "-machine", "MacBook", "-scenario", "error"], L)
        shot("l-machines-b-hostkey")
        launch(["-machines", "native", "-addMachine"], L)
        shot("l-add-b")
        setPasteboard("dev@macbook.local")
        pasteInto(app.textFields["address"].firstMatch, menuShot: "l-add-b-paste-menu")
        shot("l-add-b-filled")
        tap(app.buttons, "add")
        shot("l-add-b-failed", settle: 2)
        tap(app.buttons, "copy-command")
        shot("l-add-b-copied")
        launch(["-machines", "native", "-addMachine"], .portrait)
        tap(app.segmentedControls.buttons, "Through a Machine")
        shot("p-add-b-relayed")

        // First launch: no machines.
        launch(["-scenario", "empty"], L)
        shot("l-empty")
        tap(app.buttons, "empty-add-machine")
        shot("l-empty-add")

        // Connection states.
        for s in ["connecting", "reconnecting", "offline", "error"] {
            launch(["-scenario", s], L)
            shot("l-conn-\(s)")
        }

        // Settings, fonts, Files.
        launch(["-section", "settings"], L)
        shot("l-settings")
        tap(app.buttons, "font-row")
        shot("l-fonts")
        tap(app.buttons, "add-font")
        shot("l-files", settle: 3)
        importFonts()
        shot("l-fonts-added", settle: 2)
    }

    // MARK: iPhone

    func testPhone() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone)
        prefix = "iphone"

        launch()
        shot("p-agents")
        launch(["-open", "review"])
        shot("p-terminal")
        showKeyboard()
        shot("p-keyboard")
        keyBar("ctrl").tap()
        shot("p-keybar-ctrl-pending")
        keyBar("ctrl").tap()
        keyBar("ctrl").doubleTap()
        shot("p-keybar-ctrl-latched")
        keyBar("ctrl").tap()
        setPasteboard("yes, and add a test for it")
        terminal.tap()
        shot("p-edit-menu", settle: 1.0)
        app.menuItems["Paste"].firstMatch.tapIfExists()
        shot("p-pasted")

        launch(["-open", "port", "-popup", "goto"])
        shot("p-goto")
        launch(["-popup", "filter"])
        shot("p-machine-filter")
        launch(["-open", "port"])
        tap(app.buttons, "terminal-title")
        shot("p-goto-from-title")
        launch(["-section", "spaces"])
        shot("p-spaces")
        launch(["-section", "spaces"])
        tap(app.buttons, "tab-hf-1")
        shot("p-split-tab")

        // Machines and Add Machine: A then B.
        launch(["-popup", "machines"])
        shot("p-machines-a")
        launch(["-popup", "add"])
        shot("p-add-a")
        launch(["-machines", "native", "-section", "machines"])
        shot("p-machines-b")
        tap(app.buttons, "machine-buildbox")
        shot("p-machines-b-error")
        launch(["-machines", "native", "-addMachine"])
        shot("p-add-b")
        setPasteboard("dev@macbook.local")
        pasteInto(app.textFields["address"].firstMatch, menuShot: "p-add-b-paste-menu")
        shot("p-add-b-filled")
        tap(app.buttons, "add")
        shot("p-add-b-failed", settle: 2)

        launch(["-scenario", "empty"])
        shot("p-empty")
        for s in ["reconnecting", "offline", "error"] {
            launch(["-scenario", s, "-open", "review"])
            shot("p-conn-\(s)")
        }

        launch(["-section", "settings"])
        shot("p-settings")
        tap(app.buttons, "font-row")
        shot("p-fonts")

        // Landscape with a hardware keyboard.
        launch(["-open", "review", "-hardwareKeyboard"], .landscapeLeft)
        shot("l-terminal")
        app.typeKey(";", modifierFlags: .control)
        shot("l-jump")
        launch(["-hardwareKeyboard"], .landscapeLeft)
        shot("l-agents")
    }

    /// Picks the fonts the shots script put in Files' On My iPad / On My iPhone.
    private func importFonts() {
        for name in ["On My iPad", "On My iPhone"] {
            let loc = app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", name)).firstMatch
            if loc.waitForExistence(timeout: 3) { loc.tap(); break }
        }
        Thread.sleep(forTimeInterval: 1.5)
        let select = app.buttons["Select"].firstMatch
        if select.waitForExistence(timeout: 2) { select.tap() }
        for name in ["OperatorMono-Book", "OperatorMono-BookItalic", "OperatorMono-Bold", "OperatorMono-BoldItalic"] {
            let item = app.descendants(matching: .any)
                .matching(NSPredicate(format: "label BEGINSWITH %@", name + ".")).firstMatch
            if item.waitForExistence(timeout: 2) { item.tap() }
        }
        shot("l-files-selected", settle: 0.8)
        app.buttons["Open"].firstMatch.tapIfExists()
    }
}

extension XCUIElement {
    func tapIfExists(timeout: TimeInterval = 4) {
        if waitForExistence(timeout: timeout) { tap() }
    }
}
