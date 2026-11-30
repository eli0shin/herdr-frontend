import GameController
import SwiftUI
import UIKit

/// The key bar's modifiers. A tap applies a modifier to the next key; a second tap within
/// 0.4 s latches it until it's tapped again (Eli's rule).
@Observable
final class KeyBarState {
    enum Mod: String, CaseIterable { case ctrl, opt, cmd }
    enum Level { case off, once, latched }

    var levels: [Mod: Level] = [:]
    private var lastTap: [Mod: Date] = [:]

    func level(_ m: Mod) -> Level { levels[m] ?? .off }

    func tap(_ m: Mod, now: Date = .now) {
        let quick = lastTap[m].map { now.timeIntervalSince($0) < 0.4 } ?? false
        lastTap[m] = now
        switch level(m) {
        case .off: levels[m] = .once
        case .once: levels[m] = quick ? .latched : .off
        case .latched: levels[m] = .off
        }
    }

    /// The modifiers for the key being typed; a one-shot modifier is used up.
    func consume() -> Set<Mod> {
        var out = Set<Mod>()
        for m in Mod.allCases where level(m) != .off {
            out.insert(m)
            if level(m) == .once { levels[m] = .off }
        }
        return out
    }
}

/// The grid a pane draws, for hit tests and selection rects.
struct Grid: Equatable {
    var lines: [String] = []
    var cell: CGFloat = 8
    var lineHeight: CGFloat = 16
    var origin: CGPoint = .zero
}

/// The terminal's touch and keys, over a pane (see `TerminalSurface` and `InputView`). The
/// real app's Rune view does the same.
struct TerminalInput: UIViewRepresentable {
    @Environment(Design.self) private var d
    let keys: KeyBarState
    let grid: Grid

    func makeUIView(context: Context) -> TerminalSurface {
        let v = TerminalSurface()
        v.design = d
        v.input.design = d
        v.input.keys = keys
        return v
    }

    func updateUIView(_ v: TerminalSurface, context: Context) {
        v.design = d
        v.input.design = d
        if v.grid != grid { v.grid = grid }
        v.input.refreshBar()
    }
}

final class GridPosition: UITextPosition {
    let i: Int
    init(_ i: Int) { self.i = i }
}

final class GridRange: UITextRange {
    let a: GridPosition, b: GridPosition
    init(_ a: Int, _ b: Int) {
        self.a = GridPosition(min(a, b))
        self.b = GridPosition(max(a, b))
    }
    override var start: UITextPosition { a }
    override var end: UITextPosition { b }
    override var isEmpty: Bool { a.i == b.i }
}

final class GridSelectionRect: UITextSelectionRect {
    let r: CGRect, starts: Bool, ends: Bool
    init(_ r: CGRect, starts: Bool, ends: Bool) {
        self.r = r
        self.starts = starts
        self.ends = ends
    }
    override var rect: CGRect { r }
    override var writingDirection: NSWritingDirection { .leftToRight }
    override var containsStart: Bool { starts }
    override var containsEnd: Bool { ends }
    override var isVertical: Bool { false }
}

/// The terminal's keys: first responder while the terminal takes keys. It brings up the
/// system keyboard (nothing corrected or capitalized) with the key bar on top as a system
/// `UIToolbar`, and takes hardware keys as the desktop keymap.
final class InputView: UIView, UIKeyInput {
    var design: Design!
    var keys: KeyBarState!
    private var bar: UIToolbar?
    private var modItems: [KeyBarState.Mod: UIBarButtonItem] = [:]
    private var prefixItem: UIBarButtonItem?

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        pasteConfiguration = UIPasteConfiguration(acceptableTypeIdentifiers: ["public.plain-text", "public.utf8-plain-text"])
    }

    required init?(coder: NSCoder) { fatalError() }

    // MARK: First responder and the keyboard

    override var canBecomeFirstResponder: Bool { true }

    /// With a hardware keyboard the terminal takes keys as soon as it shows, with no
    /// on-screen keyboard. (`-hardwareKeyboard` stands in for one in the simulator.)
    private static let hardware = ProcessInfo.processInfo.arguments.contains("-hardwareKeyboard")

    override var inputView: UIView? { Self.hardware ? UIView(frame: .zero) : nil }

    /// With a hardware keyboard connected the terminal takes keys as soon as it shows.
    override func didMoveToWindow() {
        super.didMoveToWindow()
        if Self.hardware || GCKeyboard.coalesced != nil, window != nil {
            DispatchQueue.main.async { _ = self.becomeFirstResponder() }
        }
    }

    var autocorrectionType: UITextAutocorrectionType { get { .no } set {} }
    var autocapitalizationType: UITextAutocapitalizationType { get { .none } set {} }
    var spellCheckingType: UITextSpellCheckingType { get { .no } set {} }
    var smartQuotesType: UITextSmartQuotesType { get { .no } set {} }
    var smartDashesType: UITextSmartDashesType { get { .no } set {} }
    var smartInsertDeleteType: UITextSmartInsertDeleteType { get { .no } set {} }
    var keyboardType: UIKeyboardType { get { .asciiCapable } set {} }
    var inlinePredictionType: UITextInlinePredictionType { get { .no } set {} }

    /// The key bar shows over the on-screen keyboard only: with a hardware keyboard the keys
    /// are on it.
    override var inputAccessoryView: UIView? {
        if GCKeyboard.coalesced != nil || Self.hardware { return nil }
        return makeBar()
    }

    override func becomeFirstResponder() -> Bool {
        let ok = super.becomeFirstResponder()
        if ok { design?.keyboardUp = true }
        return ok
    }

    override func resignFirstResponder() -> Bool {
        let ok = super.resignFirstResponder()
        if ok { design?.keyboardUp = false }
        return ok
    }

    // MARK: The key bar

    private func makeBar() -> UIToolbar {
        if let bar { return bar }
        let bar = UIToolbar(frame: CGRect(x: 0, y: 0, width: 400, height: 50))
        bar.accessibilityIdentifier = "key-bar"
        func key(_ title: String, _ id: String, _ action: Selector) -> UIBarButtonItem {
            let item = UIBarButtonItem(title: title, style: .plain, target: self, action: action)
            item.accessibilityIdentifier = id
            return item
        }
        func glyph(_ name: String, _ label: String, _ action: Selector) -> UIBarButtonItem {
            let item = UIBarButtonItem(image: UIImage(named: "glyph-\(name)"), style: .plain, target: self, action: action)
            item.accessibilityLabel = label
            item.accessibilityIdentifier = label
            return item
        }
        let ctrl = key("ctrl", "ctrl", #selector(ctrlKey))
        let opt = key("opt", "opt", #selector(optKey))
        let cmd = key("cmd", "cmd", #selector(cmdKey))
        let prefix = key("⌃G", "prefix", #selector(prefixKey))
        modItems = [.ctrl: ctrl, .opt: opt, .cmd: cmd]
        prefixItem = prefix
        let compact = traitCollection.horizontalSizeClass == .compact
        var items: [UIBarButtonItem] = [key("esc", "esc", #selector(escKey)), .fixedSpace(0), ctrl, opt, cmd, .fixedSpace(0), prefix]
        if !compact { items += [.fixedSpace(0), key("tab", "tab", #selector(tabKey))] }
        items += [.flexibleSpace()]
        items += [
            glyph("arrow-left", "Left", #selector(arrowKey(_:))),
            glyph("arrow-up", "Up", #selector(arrowKey(_:))),
            glyph("arrow-down", "Down", #selector(arrowKey(_:))),
            glyph("arrow-right", "Right", #selector(arrowKey(_:))),
            .flexibleSpace(),
            pasteItem(),
            glyph("keyboard-off", "Hide Keyboard", #selector(hideKeyboard)),
        ]
        if compact { items.insert(contentsOf: [.fixedSpace(0), key("tab", "tab", #selector(tabKey))], at: 7) }
        bar.items = items
        bar.sizeToFit()
        self.bar = bar
        refreshBar()
        return bar
    }

    /// The system's paste button: it pastes without the "Allow Paste" prompt, as the edit
    /// menu's Paste does.
    private func pasteItem() -> UIBarButtonItem {
        let config = UIPasteControl.Configuration()
        config.displayMode = .iconOnly
        config.cornerStyle = .capsule
        config.baseBackgroundColor = .clear
        config.baseForegroundColor = .label
        let control = UIPasteControl(configuration: config)
        control.target = self
        control.accessibilityIdentifier = "Paste"
        let item = UIBarButtonItem(customView: control)
        item.accessibilityIdentifier = "Paste"
        return item
    }

    /// A pending (one-shot) modifier shows selected; a latched one is filled (prominent).
    func refreshBar() {
        guard keys != nil else { return }
        for (m, item) in modItems {
            switch keys.level(m) {
            case .off:
                item.isSelected = false
                item.style = .plain
            case .once:
                item.isSelected = true
                item.style = .plain
            case .latched:
                item.isSelected = false
                item.style = .prominent
            }
            item.accessibilityValue = "\(keys.level(m))"
        }
        prefixItem?.isSelected = design?.prefixPending ?? false
    }

    @objc private func escKey() { send(special: "esc") }
    @objc private func tabKey() { send(special: "tab") }
    @objc private func arrowKey(_ item: UIBarButtonItem) { send(special: item.accessibilityLabel ?? "") }
    @objc private func ctrlKey() { keys.tap(.ctrl); refreshBar() }
    @objc private func optKey() { keys.tap(.opt); refreshBar() }
    @objc private func cmdKey() { keys.tap(.cmd); refreshBar() }
    @objc private func prefixKey() { design.prefixPending.toggle(); refreshBar() }
    /// Hide takes the keyboard and the key bar away; a tap on the terminal brings both back.
    @objc private func hideKeyboard() { _ = resignFirstResponder() }

    // MARK: Typing

    var hasText: Bool { true }

    func insertText(_ text: String) {
        let mods = keys.consume()
        defer { refreshBar() }
        if design.jumping {
            design.jump(key: text)
            return
        }
        if design.prefixPending {
            design.prefixPending = false
            return
        }
        if mods.contains(.ctrl) {
            switch text.lowercased() {
            case "b": design.toggleSidebar()
            case ";": design.startJump()
            case "g": design.prefixPending = true
            default: break
            }
            return
        }
        if mods.contains(.cmd) || mods.contains(.opt) { return }
        if text == "\n" {
            design.inputs[design.focusedPane] = ""
            return
        }
        design.inputs[design.focusedPane, default: ""] += text
    }

    func deleteBackward() {
        _ = keys.consume()
        refreshBar()
        if !(design.inputs[design.focusedPane] ?? "").isEmpty {
            design.inputs[design.focusedPane]?.removeLast()
        }
    }

    private func send(special: String) {
        _ = keys.consume()
        refreshBar()
        if special == "esc" {
            if design.jumping { design.jumping = false }
            design.prefixPending = false
            if design.popup != nil { design.popup = nil }
        }
    }

    /// Hardware keys: the desktop keymap. ctrl-b shows and hides the Agents list, ctrl-; shows
    /// the jump keys, ctrl-g is the prefix, cmd-p the agents popup.
    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        var handled = false
        for press in presses {
            guard let key = press.key else { continue }
            let chars = key.charactersIgnoringModifiers
            if key.keyCode == .keyboardEscape {
                send(special: "esc")
                handled = true
            } else if key.modifierFlags.contains(.control) {
                switch chars {
                case "b": design.toggleSidebar(); handled = true
                case ";": design.startJump(); handled = true
                case "g": design.prefixPending = true; refreshBar(); handled = true
                default: break
                }
            } else if key.modifierFlags.contains(.command), chars == "p" {
                design.popup = .goTo
                handled = true
            }
        }
        if !handled { super.pressesBegan(presses, with: event) }
    }

    // MARK: Paste

    override func paste(_ sender: Any?) {
        if let s = UIPasteboard.general.string {
            design.inputs[design.focusedPane, default: ""] += s
        }
    }

    /// The paste button's paste.
    override func paste(itemProviders: [NSItemProvider]) {
        for p in itemProviders where p.canLoadObject(ofClass: NSString.self) {
            _ = p.loadObject(ofClass: NSString.self) { [weak self] s, _ in
                guard let s = s as? String else { return }
                DispatchQueue.main.async { self?.design.inputs[self?.design.focusedPane ?? "", default: ""] += s }
            }
        }
    }

    override func selectAll(_ sender: Any?) {
        (superview as? TerminalSurface)?.selectAllText()
    }

    override func copy(_ sender: Any?) {
        if let s = (superview as? TerminalSurface)?.selectedText { UIPasteboard.general.string = s }
    }

    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        switch action {
        case #selector(copy(_:)): return (superview as? TerminalSurface)?.selectedText != nil
        case #selector(paste(_:)): return UIPasteboard.general.hasStrings
        case #selector(selectAll(_:)): return true
        default: return false
        }
    }
}

/// The pane's surface: it selects the screen's text the system way (`UITextInteraction`:
/// handles, the loupe, Copy), shows the system edit menu with Paste on a tap, and changes the
/// font size on a pinch. A tap brings up the keyboard through `input`. Selecting takes the
/// focus, as selecting read-only text does anywhere in iOS; the next tap gives it back.
final class TerminalSurface: UIView, UITextInput, UIEditMenuInteractionDelegate {
    var design: Design!
    let input = InputView()
    var grid = Grid() { didSet { text = grid.lines.joined(separator: "\n") } }
    private var text = ""
    private var selected = GridRange(0, 0)
    private lazy var editMenu = UIEditMenuInteraction(delegate: self)
    private var pinchStart: Double = 13

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .clear
        isAccessibilityElement = true
        accessibilityIdentifier = "terminal"
        accessibilityLabel = "Terminal"
        addSubview(input)
        let selection = UITextInteraction(for: .nonEditable)
        selection.textInput = self
        addInteraction(selection)
        addInteraction(editMenu)
        addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tapped(_:))))
        addGestureRecognizer(UIPinchGestureRecognizer(target: self, action: #selector(pinched(_:))))
    }

    required init?(coder: NSCoder) { fatalError() }

    /// The keys keep the focus (and the keyboard stays up) while text is selected: Copy and
    /// Paste in the selection's menu go to `input`, which forwards Copy here.
    override var canBecomeFirstResponder: Bool { false }

    var selectedText: String? { selected.isEmpty ? nil : text(in: selected) }

    // Typing goes to the terminal.
    var hasText: Bool { true }
    func insertText(_ text: String) { input.insertText(text) }
    func deleteBackward() { input.deleteBackward() }

    /// A tap brings up the keyboard; a tap while it's up shows the edit menu with Paste, as a
    /// tap on a text field's caret does.
    @objc private func tapped(_ g: UITapGestureRecognizer) {
        if !selected.isEmpty { setSelection(GridRange(0, 0)) }
        if !input.isFirstResponder {
            _ = input.becomeFirstResponder()
            return
        }
        editMenu.presentEditMenu(with: UIEditMenuConfiguration(identifier: nil, sourcePoint: g.location(in: self)))
    }

    func editMenuInteraction(
        _ interaction: UIEditMenuInteraction,
        menuFor configuration: UIEditMenuConfiguration,
        suggestedActions: [UIMenuElement]
    ) -> UIMenu? {
        // The system's own Paste and Select All, which the input view performs.
        UIMenu(children: suggestedActions)
    }

    override func copy(_ sender: Any?) {
        guard let s = text(in: selected), !s.isEmpty else { return }
        UIPasteboard.general.string = s
    }

    override func paste(_ sender: Any?) { input.paste(sender) }

    override func selectAll(_ sender: Any?) { selectAllText() }

    func selectAllText() {
        setSelection(GridRange(0, text.count))
        showSelectionMenu()
    }

    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        switch action {
        case #selector(copy(_:)): return !selected.isEmpty
        case #selector(paste(_:)): return UIPasteboard.general.hasStrings
        case #selector(selectAll(_:)): return true
        default: return false
        }
    }

    private func setSelection(_ r: GridRange) {
        inputDelegate?.selectionWillChange(self)
        selected = r
        inputDelegate?.selectionDidChange(self)
    }

    // MARK: UITextInput over the pane's grid

    func text(in range: UITextRange) -> String? {
        guard let r = range as? GridRange else { return nil }
        let a = text.index(text.startIndex, offsetBy: min(r.a.i, text.count))
        let b = text.index(text.startIndex, offsetBy: min(r.b.i, text.count))
        return String(text[a..<b])
    }

    func replace(_ range: UITextRange, withText text: String) {}

    var selectedTextRange: UITextRange? {
        get { selected }
        set {
            guard let r = newValue as? GridRange else { return }
            selected = r
            showSelectionMenu()
        }
    }

    /// The selection's menu (Copy, Paste, Select All), over the selection once it settles.
    private func showSelectionMenu() {
        NSObject.cancelPreviousPerformRequests(withTarget: self, selector: #selector(presentSelectionMenu), object: nil)
        if !selected.isEmpty { perform(#selector(presentSelectionMenu), with: nil, afterDelay: 0.35) }
    }

    @objc private func presentSelectionMenu() {
        guard let rect = selectionRects(for: selected).first?.rect else { return }
        editMenu.presentEditMenu(with: UIEditMenuConfiguration(identifier: nil, sourcePoint: CGPoint(x: rect.midX, y: rect.minY)))
    }

    var markedTextRange: UITextRange? { nil }
    var markedTextStyle: [NSAttributedString.Key: Any]? { get { nil } set {} }
    func setMarkedText(_ markedText: String?, selectedRange: NSRange) {}
    func unmarkText() {}

    var beginningOfDocument: UITextPosition { GridPosition(0) }
    var endOfDocument: UITextPosition { GridPosition(text.count) }

    func textRange(from fromPosition: UITextPosition, to toPosition: UITextPosition) -> UITextRange? {
        guard let a = fromPosition as? GridPosition, let b = toPosition as? GridPosition else { return nil }
        return GridRange(a.i, b.i)
    }

    func position(from position: UITextPosition, offset: Int) -> UITextPosition? {
        guard let p = position as? GridPosition else { return nil }
        let i = p.i + offset
        return (0...text.count).contains(i) ? GridPosition(i) : nil
    }

    func position(from position: UITextPosition, in direction: UITextLayoutDirection, offset: Int) -> UITextPosition? {
        guard let p = position as? GridPosition else { return nil }
        let (row, col) = rowCol(p.i)
        switch direction {
        case .left: return self.position(from: p, offset: -offset)
        case .right: return self.position(from: p, offset: offset)
        // Past the first or last row there's no position: the tokenizer stops there.
        case .up: return row - offset < 0 ? nil : GridPosition(index(row: row - offset, col: col))
        case .down: return row + offset >= grid.lines.count ? nil : GridPosition(index(row: row + offset, col: col))
        @unknown default: return nil
        }
    }

    func compare(_ position: UITextPosition, to other: UITextPosition) -> ComparisonResult {
        let a = (position as? GridPosition)?.i ?? 0, b = (other as? GridPosition)?.i ?? 0
        return a < b ? .orderedAscending : a > b ? .orderedDescending : .orderedSame
    }

    func offset(from: UITextPosition, to toPosition: UITextPosition) -> Int {
        ((toPosition as? GridPosition)?.i ?? 0) - ((from as? GridPosition)?.i ?? 0)
    }

    weak var inputDelegate: UITextInputDelegate?
    lazy var tokenizer: UITextInputTokenizer = UITextInputStringTokenizer(textInput: self)

    func position(within range: UITextRange, farthestIn direction: UITextLayoutDirection) -> UITextPosition? {
        guard let r = range as? GridRange else { return nil }
        return direction == .left || direction == .up ? r.a : r.b
    }

    func characterRange(byExtending position: UITextPosition, in direction: UITextLayoutDirection) -> UITextRange? {
        guard let p = position as? GridPosition else { return nil }
        if direction == .left || direction == .up { return p.i == 0 ? nil : GridRange(p.i - 1, p.i) }
        return p.i >= text.count ? nil : GridRange(p.i, p.i + 1)
    }

    func baseWritingDirection(for position: UITextPosition, in direction: UITextStorageDirection) -> NSWritingDirection { .leftToRight }
    func setBaseWritingDirection(_ writingDirection: NSWritingDirection, for range: UITextRange) {}

    func firstRect(for range: UITextRange) -> CGRect {
        guard let r = range as? GridRange else { return .zero }
        return selectionRects(for: r).first?.rect ?? .zero
    }

    func caretRect(for position: UITextPosition) -> CGRect {
        let (row, col) = rowCol((position as? GridPosition)?.i ?? 0)
        return CGRect(x: grid.origin.x + CGFloat(col) * grid.cell, y: grid.origin.y + CGFloat(row) * grid.lineHeight, width: 2, height: grid.lineHeight)
    }

    func selectionRects(for range: UITextRange) -> [UITextSelectionRect] {
        guard let r = range as? GridRange, !r.isEmpty else { return [] }
        let (r0, c0) = rowCol(r.a.i), (r1, c1) = rowCol(r.b.i)
        var out: [UITextSelectionRect] = []
        for row in r0...r1 {
            let start = row == r0 ? c0 : 0
            let end = row == r1 ? c1 : (row < grid.lines.count ? grid.lines[row].count : 0)
            let rect = CGRect(
                x: grid.origin.x + CGFloat(start) * grid.cell,
                y: grid.origin.y + CGFloat(row) * grid.lineHeight,
                width: max(CGFloat(end - start), 0.5) * grid.cell,
                height: grid.lineHeight
            )
            out.append(GridSelectionRect(rect, starts: row == r0, ends: row == r1))
        }
        return out
    }

    func closestPosition(to point: CGPoint) -> UITextPosition? {
        let row = Int((point.y - grid.origin.y) / max(grid.lineHeight, 1))
        let col = Int(((point.x - grid.origin.x) / max(grid.cell, 1)).rounded())
        return GridPosition(index(row: row, col: col))
    }

    func closestPosition(to point: CGPoint, within range: UITextRange) -> UITextPosition? {
        guard let r = range as? GridRange, let p = closestPosition(to: point) as? GridPosition else { return nil }
        return GridPosition(min(max(p.i, r.a.i), r.b.i))
    }

    func characterRange(at point: CGPoint) -> UITextRange? {
        guard let p = closestPosition(to: point) as? GridPosition else { return nil }
        return GridRange(p.i, min(p.i + 1, text.count))
    }

    /// Row and column of a text index.
    private func rowCol(_ i: Int) -> (Int, Int) {
        var left = i
        for (row, line) in grid.lines.enumerated() {
            if left <= line.count { return (row, left) }
            left -= line.count + 1
        }
        return (max(grid.lines.count - 1, 0), grid.lines.last?.count ?? 0)
    }

    private func index(row: Int, col: Int) -> Int {
        guard !grid.lines.isEmpty else { return 0 }
        let row = min(max(row, 0), grid.lines.count - 1)
        var i = 0
        for r in 0..<row { i += grid.lines[r].count + 1 }
        return i + min(max(col, 0), grid.lines[row].count)
    }

    // MARK: Pinch

    @objc private func pinched(_ g: UIPinchGestureRecognizer) {
        switch g.state {
        case .began: pinchStart = design.fontSize
        case .changed:
            let size = (pinchStart * g.scale * 2).rounded() / 2
            design.fontSize = min(max(size, 8), 32)
        default: break
        }
    }
}

extension Markup {
    /// A markup line's text without its markup, cut to `cols`.
    static func plain(_ line: String, cols: Int = .max) -> String {
        String(runs(line, input: "", cursor: false).map(\.text).joined().prefix(cols))
    }
}
