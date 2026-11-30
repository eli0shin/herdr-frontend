import Observation
import SwiftUI

// The design build's pretend herd: the machines, agents, spaces and terminals every screen
// shows. Nothing connects anywhere; `Scenario` picks which machine and connection states the
// screens show, so each one can be tapped through.

enum Status { case working, blocked, done, idle }

enum Program: String {
    case claude, codex, pi, nvim, shell

    var asset: String { "prog-\(rawValue)" }
    /// Pi's glyph is drawn in its color, the others as they are (`assets/programs`).
    var tint: Color? {
        switch self {
        case .pi: Arctic.pi
        case .shell: Arctic.foreground
        default: nil
        }
    }
}

/// How the app reaches a machine: its own SSH connection, or another machine's core.
enum Route: Hashable {
    case direct(target: String)
    case relayed(by: String, target: String)
}

enum MachineState: Hashable {
    case connected(version: String)
    case connecting
    case reconnecting(attempt: Int)
    case offline(why: String)
    case failed(why: String, fix: Fix?)

    enum Fix: Hashable {
        /// The app's key isn't in the machine's `authorized_keys` yet.
        case addKey
        /// The machine's host key isn't the one pinned when it was added.
        case hostKeyChanged(old: String, new: String)
    }

    var isConnected: Bool {
        if case .connected = self { return true }
        return false
    }
}

struct Machine: Identifiable, Hashable {
    var id: String { name }
    var name: String
    var route: Route
    var state: MachineState

    var how: String {
        switch route {
        case .direct(let target): "ssh \(target)"
        case .relayed(let by, _): "relayed by \(by)"
        }
    }

    /// The second line in the Machines list, as prototype B has it: how it's reached, then its
    /// version or what's wrong.
    var detail: String {
        switch state {
        case .connected(let version): "\(how) · hc \(version)"
        case .connecting: "\(how) · connecting…"
        case .reconnecting(let attempt): "\(how) · reconnecting (attempt \(attempt))…"
        case .offline(let why): "\(how) · \(why)"
        case .failed(let why, _): "\(how) · \(why)"
        }
    }

    var dot: Color {
        switch state {
        case .connected: Arctic.done
        case .connecting, .reconnecting: Arctic.blocked
        case .offline: Color(.systemGray)
        case .failed: Color(hex: 0xF48771)
        }
    }
}

enum Scenario: String, CaseIterable, Identifiable {
    case empty, connecting, connected, reconnecting, offline, error
    var id: String { rawValue }
    var title: String {
        switch self {
        case .empty: "No machines (first launch)"
        case .connecting: "Connecting"
        case .connected: "Connected"
        case .reconnecting: "Reconnecting"
        case .offline: "MacBook offline"
        case .error: "MacBook host key changed"
        }
    }
}

struct Space: Identifiable, Hashable {
    let id: String
    let name: String
    let color: Color
    let machine: String
    let folder: String
}

enum Split { case right, down }

struct TermTab: Identifiable, Hashable {
    let id: String
    let space: String
    /// A named tab's name; an agent's tab goes by the agent's title.
    let name: String?
    let panes: [String]
    var split: Split? = nil
    var agent: String? = nil
}

struct Sub: Identifiable, Hashable {
    let id: String
    let program: Program
    let title: String
    let status: Status
    /// The tree lines before the icon (`Tree`): true for a pipe that goes on, false for blank.
    var depth: Int = 0
    var last: Bool = false
}

struct Agent: Identifiable, Hashable {
    let id: String
    let program: Program
    let title: String
    let space: String
    let status: Status
    let ago: String
    var pinned = false
    var unseen = false
    var ticket: String? = nil
    var workers = 0
    var pr: String? = nil
    var morePRs = 0
    var machine: String? = nil
    var subs: [Sub] = []
    /// Its orchestrator, for a Pi worker.
    var worker: String? = nil
    /// The status-colored left edge: its own, or an orchestrator's section's.
    var edge: Status? = nil
}

/// A row of the Agents list, as `Tracker::build` lays it out on the desktop.
enum Row: Identifiable {
    case header(label: String, status: Status?, count: Int?)
    case agent(Agent, label: String, branch: Branch?)
    case sub(Sub, parent: String)

    enum Branch { case middle, last }

    var id: String {
        switch self {
        case .header(let label, _, _): "h-\(label)"
        case .agent(let a, _, _): "a-\(a.id)"
        case .sub(let s, _): "s-\(s.id)"
        }
    }
}

enum Sort: String, CaseIterable, Identifiable {
    case priority = "Priority"
    case grouped = "Grouped by Space"
    var id: String { rawValue }
}

enum PadSection: String, Hashable, CaseIterable {
    case agents, spaces, machines, settings
}

enum PhoneTab: Hashable { case agents, spaces, machines, settings }

/// A font the terminal can draw in: the system's monospaced faces, or one added from Files.
struct TerminalFont: Identifiable, Hashable {
    let id: String
    let family: String
    /// The face's PostScript name; nil for SF Mono, the system's own monospaced font.
    let postScript: String?
    let styles: Int
    let imported: Bool

    static let sfMono = TerminalFont(id: "sf-mono", family: "SF Mono", postScript: nil, styles: 4, imported: false)
    static let menlo = TerminalFont(id: "menlo", family: "Menlo", postScript: "Menlo-Regular", styles: 4, imported: false)
    static let courier = TerminalFont(id: "courier", family: "Courier New", postScript: "CourierNewPSMT", styles: 4, imported: false)

    /// A family's regular face: Book, Regular or Roman, else the first upright one.
    static func regularFace(_ faces: [(ps: String, style: String)]) -> (ps: String, style: String) {
        faces.first { ["Book", "Regular", "Roman"].contains($0.style) }
            ?? faces.first { !$0.style.localizedCaseInsensitiveContains("italic") }
            ?? faces[0]
    }

    /// Where fonts added from Files are kept.
    static var directory: URL { URL.applicationSupportDirectory.appending(path: "Fonts") }

    func uiFont(size: CGFloat, bold: Bool = false) -> UIFont {
        if let postScript, let font = UIFont(name: postScript, size: size) {
            if bold, let d = font.fontDescriptor.withSymbolicTraits(.traitBold) {
                return UIFont(descriptor: d, size: size)
            }
            return font
        }
        return .monospacedSystemFont(ofSize: size, weight: bold ? .semibold : .regular)
    }
}

@Observable
final class Design {
    var scenario: Scenario { didSet { applyScenario() } }
    var machines: [Machine] = []
    let agents: [Agent] = Fixtures.agents
    let spaces: [Space] = Fixtures.spaces
    let tabs: [TermTab] = Fixtures.tabs

    // Where the user is.
    var padSection: PadSection? = .agents
    var columns: NavigationSplitViewVisibility = .doubleColumn
    var phoneTab: PhoneTab = .agents
    var phonePath: [String] = []
    var spacesPath: [String] = []
    var shownTab: String? = "hf-review"
    var focusedPane: String = "review"
    var selectedMachine: String?
    var addingMachine = false
    /// The popup showing, in the desktop's popup language (`Popups.swift`).
    var popup: Popup?
    /// Machines and Add Machine: desktop popups (A) or native screens (B), for Eli to compare.
    var machinesStyle: MachinesStyle = .popups

    // The Agents list.
    var sort: Sort = .priority
    var hiddenMachines: Set<String> = []
    var query = ""
    var jumping = false
    var jumpTyped = ""

    // The terminal.
    var font: TerminalFont = .sfMono {
        didSet { UserDefaults.standard.set(font.family, forKey: "font") }
    }
    var importedFonts: [TerminalFont] = []
    var fontSize: Double
    var inputs: [String: String] = [:]
    var keyboardUp = false
    var prefixPending = false

    init(scenario: Scenario, pad: Bool) {
        self.scenario = scenario
        fontSize = pad ? 13 : 12.5
        applyScenario()
    }

    var allFonts: [TerminalFont] { importedFonts + [.sfMono, .menlo, .courier] }

    var needsYou: Int { agents.filter { $0.status == .blocked }.count + 1 }

    var hasMachines: Bool { !machines.isEmpty }

    var mainMachine: Machine? { machines.first }

    func space(_ id: String) -> Space? { spaces.first { $0.id == id } }
    func tab(_ id: String?) -> TermTab? { tabs.first { $0.id == id } }
    func agent(_ id: String?) -> Agent? { agents.first { $0.id == id } }
    func tab(ofAgent id: String) -> TermTab? { tabs.first { $0.agent == id || $0.panes.contains(id) } }

    /// What a pane shows as its title: the agent's, else the tab's name, else the program.
    func title(ofPane pane: String) -> String {
        if let a = agent(pane) { return a.title }
        return Fixtures.screens[pane]?.title ?? pane
    }

    func title(of tab: TermTab) -> String {
        if let a = agent(tab.agent) { return a.title }
        return tab.name ?? "fish"
    }

    func program(ofPane pane: String) -> Program {
        agent(pane)?.program ?? Fixtures.screens[pane]?.program ?? .shell
    }

    /// Add Machine, in the style being compared.
    func addMachine() {
        if machinesStyle == .popups { popup = .addMachine } else { addingMachine = true }
    }

    /// The machines, in the style being compared; `name` is the one to show.
    func showMachines(_ name: String? = nil) {
        if machinesStyle == .popups {
            popup = .machines
            return
        }
        selectedMachine = name
        if UIDevice.current.userInterfaceIdiom == .pad {
            padSection = .machines
            columns = .doubleColumn
        } else {
            phoneTab = .machines
        }
    }

    func open(agent id: String) {
        guard let tab = tab(ofAgent: id) else { return }
        shownTab = tab.id
        focusedPane = id
        jumping = false
        jumpTyped = ""
        if UIDevice.current.userInterfaceIdiom == .phone {
            phoneTab = .agents
            phonePath = [tab.id]
        }
    }

    func open(tab id: String) {
        guard let tab = tab(id) else { return }
        shownTab = id
        focusedPane = tab.panes[0]
        if UIDevice.current.userInterfaceIdiom == .phone {
            if phoneTab == .spaces { spacesPath = [id] } else { phonePath = [id] }
        }
    }

    /// ctrl-b: shows or hides the Agents list beside the terminal, as on the desktop.
    func toggleSidebar() {
        if UIDevice.current.userInterfaceIdiom == .pad {
            columns = columns == .detailOnly ? .doubleColumn : .detailOnly
        } else if !phonePath.isEmpty {
            phonePath = []
        } else if let shownTab {
            phonePath = [shownTab]
        }
    }

    /// ctrl-;: the jump keys show on the Agents list's rows, and the next label focuses one.
    func startJump() {
        jumping = true
        jumpTyped = ""
        if UIDevice.current.userInterfaceIdiom == .pad {
            padSection = .agents
            if columns == .detailOnly { columns = .doubleColumn }
        } else {
            phoneTab = .agents
            phonePath = []
        }
    }

    func jump(key: String) {
        guard jumping else { return }
        if key == "\u{1B}" {
            jumping = false
            return
        }
        let labels = Fixtures.labels(agents: agents)
        if let hit = labels.first(where: { $0.value == key }) {
            open(agent: hit.key)
        }
    }

    func applyScenario() {
        switch scenario {
        case .empty:
            machines = []
            shownTab = nil
        case .connecting:
            machines = [Fixtures.macbook(.connecting)]
        case .connected:
            machines = Fixtures.machines()
        case .reconnecting:
            machines = Fixtures.machines(main: .reconnecting(attempt: 3), relayed: .reconnecting(attempt: 3))
        case .offline:
            machines = Fixtures.machines(
                main: .offline(why: "Operation timed out · retrying in 8 s"),
                relayed: .offline(why: "MacBook is offline")
            )
        case .error:
            machines = Fixtures.machines(
                main: .failed(
                    why: "Host key changed",
                    fix: .hostKeyChanged(
                        old: "SHA256:3J0q9cTnU2Rk8dZp1mVx7wYeLh4sQbNaKf6oGiCuE5A",
                        new: "SHA256:Zt8vX1nP0aQ2wErTyUiOp9LkJhGfDsA3S4d5F6g7H8j"
                    )
                ),
                relayed: .offline(why: "MacBook is unavailable")
            )
        }
        if scenario != .empty, shownTab == nil { shownTab = "hf-review" }
    }

    /// The app's public key, as the machines it signs in to see it.
    let publicKey = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOq7cJ0bWl9mE3tq4X3s2rY8HnZk1Vd5uPfGh6aLwQe herdr-frontend@iPad-mini"
    var keyFingerprint: String { "SHA256:k3Yp7Qe1sWn0vR8tLmA2cXj5gHb9dFi4oUz6yNq0TE" }

    /// The command that adds the app's key to a machine's `authorized_keys`, as Herdr app shows.
    var addKeyCommand: String {
        "mkdir -p ~/.ssh && chmod 700 ~/.ssh && echo '\(publicKey)' >> ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys"
    }
}

enum Fixtures {
    static func macbook(_ state: MachineState) -> Machine {
        Machine(name: "MacBook", route: .direct(target: "dev@macbook.local"), state: state)
    }

    static func machines(
        main: MachineState = .connected(version: "0.1.22"),
        relayed: MachineState = .connected(version: "0.1.22")
    ) -> [Machine] {
        [
            macbook(main),
            Machine(name: "devbox", route: .relayed(by: "MacBook", target: "devbox"), state: relayed),
            Machine(
                name: "omarchy",
                route: .relayed(by: "MacBook", target: "omarchy"),
                state: main.isConnected ? .offline(why: "no route to host") : relayed
            ),
            Machine(
                name: "buildbox",
                route: .direct(target: "dev@buildbox.lan:2222"),
                state: .failed(why: "Permission denied (publickey)", fix: .addKey)
            ),
        ]
    }

    static let spaces: [Space] = [
        Space(id: "hf", name: "herdr-frontend", color: Color(hex: 0x4EC9B0), machine: "MacBook", folder: "~/code/herdr-frontend"),
        Space(id: "dot", name: "dotfiles", color: Color(hex: 0xE8A16B), machine: "MacBook", folder: "~/.dotfiles"),
        Space(id: "ffs", name: "ffs-mono-repo", color: Color(hex: 0xC586C0), machine: "MacBook", folder: "~/code/ffs-mono-repo"),
        Space(id: "notes", name: "notes", color: Color(hex: 0x6FABDC), machine: "MacBook", folder: "~/notes"),
        Space(id: "api", name: "api", color: Color(hex: 0x8B7CF6), machine: "devbox", folder: "~/src/api"),
    ]

    static let tabs: [TermTab] = [
        TermTab(id: "hf-1", space: "hf", name: "nvim", panes: ["nvim", "hf-shell"], split: .right),
        TermTab(id: "hf-2", space: "hf", name: "fish", panes: ["hf-fish"]),
        TermTab(id: "hf-review", space: "hf", name: nil, panes: ["review"], agent: "review"),
        TermTab(id: "hf-port", space: "hf", name: nil, panes: ["port"], agent: "port"),
        TermTab(id: "dot-1", space: "dot", name: "fish", panes: ["dot-fish"]),
        TermTab(id: "dot-orch", space: "dot", name: nil, panes: ["orch"], agent: "orch"),
        TermTab(id: "dot-rows", space: "dot", name: nil, panes: ["rows"], agent: "rows"),
        TermTab(id: "dot-fonts", space: "dot", name: nil, panes: ["fonts"], agent: "fonts"),
        TermTab(id: "dot-prompt", space: "dot", name: nil, panes: ["prompt"], agent: "prompt"),
        TermTab(id: "ffs-1", space: "ffs", name: "fish", panes: ["ffs-fish"]),
        TermTab(id: "ffs-flaky", space: "ffs", name: nil, panes: ["flaky"], agent: "flaky"),
        TermTab(id: "notes-1", space: "notes", name: nil, panes: ["notes"], agent: "notes"),
        TermTab(id: "api-1", space: "api", name: "fish", panes: ["api-fish"]),
        TermTab(id: "api-mig", space: "api", name: nil, panes: ["api"], agent: "api"),
    ]

    static let agents: [Agent] = [
        Agent(id: "notes", program: .claude, title: "Meeting notes", space: "notes", status: .idle, ago: "3d", pinned: true),
        Agent(id: "review", program: .codex, title: "review", space: "hf", status: .blocked, ago: "3m", edge: .blocked),
        Agent(
            id: "port", program: .claude, title: "Port the agents sidebar", space: "hf", status: .working, ago: "12m",
            subs: [
                Sub(id: "explore", program: .claude, title: "explore", status: .working),
                Sub(id: "tests", program: .claude, title: "tests", status: .idle, last: true),
                Sub(id: "fixtures", program: .claude, title: "fixtures", status: .blocked, depth: 1, last: true),
            ],
            edge: .working
        ),
        Agent(
            id: "orch", program: .pi, title: "orchestrate", space: "dot", status: .idle, ago: "2h",
            ticket: "HF-23", workers: 2, pr: "#21", edge: .working
        ),
        Agent(id: "rows", program: .pi, title: "sidebar rows", space: "dot", status: .working, ago: "25m", pr: "#22", morePRs: 1, worker: "orch"),
        Agent(id: "fonts", program: .pi, title: "fonts", space: "dot", status: .done, ago: "40m", worker: "orch"),
        Agent(id: "api", program: .codex, title: "api migration", space: "api", status: .working, ago: "3m", machine: "devbox", edge: .working),
        Agent(id: "flaky", program: .pi, title: "fix flaky checkout test", space: "ffs", status: .done, ago: "6m", unseen: true, pr: "#1901", edge: .done),
        Agent(id: "prompt", program: .pi, title: "fish prompt tweaks", space: "dot", status: .idle, ago: "3h"),
    ]

    static let labelOrder = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "a", "s", "d", "f"]

    /// Each listed agent's jump label, in the rows' order.
    static func labels(agents: [Agent]) -> [String: String] {
        var out: [String: String] = [:]
        for (i, a) in agents.enumerated() where i < labelOrder.count {
            out[a.id] = labelOrder[i]
        }
        return out
    }

    /// The priority view: Pinned, then Needs you, Working, Done and Idle, each with its count.
    static func rows(_ d: Design) -> [Row] {
        let labels = labels(agents: d.agents)
        let visible = d.agents.filter { a in
            guard let m = d.space(a.space)?.machine else { return true }
            guard !d.hiddenMachines.contains(m) else { return false }
            guard !d.query.isEmpty else { return true }
            return a.title.localizedCaseInsensitiveContains(d.query)
                || (d.space(a.space)?.name.localizedCaseInsensitiveContains(d.query) ?? false)
        }
        func agentRows(_ list: [Agent]) -> [Row] {
            var out: [Row] = []
            for a in list where a.worker == nil {
                out.append(.agent(a, label: labels[a.id] ?? "", branch: nil))
                for s in a.subs { out.append(.sub(s, parent: a.id)) }
                let workers = visible.filter { $0.worker == a.id }
                for (i, w) in workers.enumerated() {
                    out.append(.agent(w, label: labels[w.id] ?? "", branch: i == workers.count - 1 ? .last : .middle))
                }
            }
            return out
        }
        if d.sort == .grouped {
            var out: [Row] = []
            for space in d.spaces {
                let list = visible.filter { $0.space == space.id }
                guard !list.isEmpty else { continue }
                out.append(.header(label: space.name, status: nil, count: nil))
                out += agentRows(list)
            }
            return out
        }
        let sections: [(String, Status?, [Agent])] = [
            ("Pinned", nil, visible.filter { $0.pinned }),
            ("Needs you", .blocked, visible.filter { !$0.pinned && ["review", "port"].contains($0.id) }),
            ("Working", .working, visible.filter { !$0.pinned && ["orch", "rows", "fonts", "api"].contains($0.id) }),
            ("Done", .done, visible.filter { !$0.pinned && $0.id == "flaky" }),
            ("Idle", nil, visible.filter { !$0.pinned && $0.id == "prompt" }),
        ]
        var out: [Row] = []
        for (label, status, list) in sections where !list.isEmpty {
            out.append(.header(label: label, status: status, count: list.filter { $0.worker == nil }.count))
            out += agentRows(list)
        }
        return out
    }

    /// What each pane shows.
    static let screens: [String: Screen] = Screens.all
}
