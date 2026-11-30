import CoreText
import SwiftUI

/// The design build of herdr-frontend for iPhone and iPad: every screen and state of the
/// proposed app, built from system components, over a pretend herd. It never connects to
/// anything and installs beside the real app (`dev.herdr.frontend.design`, "herdr design").
///
/// Launch arguments, for the screenshots (`scripts/ios-design-shots`):
/// `-scenario <empty|connecting|connected|reconnecting|offline|error>`, `-hardwareKeyboard`,
/// `-fontSize <pt>`, `-section <agents|spaces|machines|settings>`, `-open <agent>`,
/// `-hideAgents`, `-jump`, `-prefix`, `-focusAddress`, `-slowConnect`.
@main
struct HerdrDesignApp: App {
    @State private var design: Design

    init() {
        let args = ProcessInfo.processInfo.arguments
        func value(_ flag: String) -> String? {
            args.firstIndex(of: flag).flatMap { $0 + 1 < args.count ? args[$0 + 1] : nil }
        }
        let pad = UIDevice.current.userInterfaceIdiom == .pad
        let d = Design(scenario: value("-scenario").flatMap(Scenario.init) ?? .connected, pad: pad)
        Self.restoreFonts(d)
        if let size = value("-fontSize").flatMap(Double.init) { d.fontSize = size }
        if let section = value("-section").flatMap(PadSection.init) {
            d.padSection = section
            d.phoneTab = [.agents: .agents, .spaces: .spaces, .machines: .machines, .settings: .settings][section]!
        }
        if let agent = value("-open") {
            d.open(agent: agent)
            if !pad, args.contains("-stayOnList") { d.phonePath = [] }
        }
        if let machine = value("-machine") { d.selectedMachine = machine }
        if args.contains("-hideAgents") { d.columns = .detailOnly }
        if args.contains("-sidebar") { d.columns = .all }
        if args.contains("-jump") { d.startJump() }
        if args.contains("-prefix") { d.prefixPending = true }
        if let style = value("-machines") { d.machinesStyle = style == "native" ? .native : .popups }
        if args.contains("-addMachine") { d.addMachine() }
        if args.contains("-machinesPopup") { d.popup = .machines }
        if let popup = value("-popup") {
            d.popup = ["goto": .goTo, "filter": .machineFilter, "sort": .sort, "machines": .machines, "add": .addMachine][popup]
        }
        _design = State(initialValue: d)
    }

    var body: some Scene {
        WindowGroup {
            Group {
                if UIDevice.current.userInterfaceIdiom == .pad {
                    PadRoot()
                } else {
                    PhoneRoot()
                }
            }
            // Sheets come from the window, so on iPad they're centered over the whole app.
            .sheet(isPresented: $design.addingMachine) { AddMachineView().environment(design) }
            .environment(design)
            .tint(Arctic.working)
            .preferredColorScheme(.dark)
        }
        .commands {
            // A hardware keyboard: the desktop keymap, listed where iPadOS shows an app's keys.
            CommandGroup(replacing: .sidebar) {
                Button("Show or Hide Agents") { design.toggleSidebar() }
                    .keyboardShortcut("b", modifiers: .control)
            }
            CommandMenu("Agents") {
                Button("Jump to Agent…") { design.startJump() }
                    .keyboardShortcut(";", modifiers: .control)
                Button("Go to…") { design.popup = .goTo }
                    .keyboardShortcut("p", modifiers: .command)
                Button("Prefix") { design.prefixPending = true }
                    .keyboardShortcut("g", modifiers: .control)
                // While the jump keys show, a label opens its agent and Esc leaves, wherever
                // the keyboard focus is.
                if design.jumping {
                    ForEach(Fixtures.labelOrder, id: \.self) { label in
                        Button("Jump to \(label)") { design.jump(key: label) }
                            .keyboardShortcut(KeyEquivalent(Character(label)), modifiers: [])
                    }
                }
                if design.jumping || design.popup != nil || design.prefixPending {
                    Button("Cancel") {
                        design.jumping = false
                        design.popup = nil
                        design.prefixPending = false
                    }
                    .keyboardShortcut(.escape, modifiers: [])
                }
                Button("Next Agent") {}
                    .keyboardShortcut("]", modifiers: .command)
                Button("Previous Agent") {}
                    .keyboardShortcut("[", modifiers: .command)
            }
        }
    }

    /// Fonts added from Files stay added: they're registered again at launch.
    private static func restoreFonts(_ d: Design) {
        let dir = URL.applicationSupportDirectory.appending(path: "Fonts")
        var families: [String: [(ps: String, style: String)]] = [:]
        // `-resetState`: start as a fresh install (the screenshots do).
        if ProcessInfo.processInfo.arguments.contains("-resetState") {
            try? FileManager.default.removeItem(at: dir)
            UserDefaults.standard.removeObject(forKey: "font")
        }
        let urls = (try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)) ?? []
        for url in urls {
            CTFontManagerRegisterFontsForURL(url as CFURL, .process, nil)
            for desc in (CTFontManagerCreateFontDescriptorsFromURL(url as CFURL) as? [CTFontDescriptor]) ?? [] {
                let family = CTFontDescriptorCopyAttribute(desc, kCTFontFamilyNameAttribute) as? String ?? ""
                let ps = CTFontDescriptorCopyAttribute(desc, kCTFontNameAttribute) as? String ?? ""
                let style = CTFontDescriptorCopyAttribute(desc, kCTFontStyleNameAttribute) as? String ?? ""
                families[family, default: []].append((ps, style))
            }
        }
        for (family, faces) in families.sorted(by: { $0.key < $1.key }) {
            let regular = TerminalFont.regularFace(faces)
            d.importedFonts.append(TerminalFont(id: "file-\(family)", family: family, postScript: regular.ps, styles: faces.count, imported: true))
        }
        if let chosen = UserDefaults.standard.string(forKey: "font"),
           let font = d.allFonts.first(where: { $0.family == chosen }) {
            d.font = font
        }
    }
}
