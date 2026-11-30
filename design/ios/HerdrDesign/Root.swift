import SwiftUI

/// iPad: a three-column system split view, as Mail is laid out. The sidebar lists the app's
/// areas; the Agents list (or Spaces, Machines, Settings) is the middle column; the terminal is
/// the detail. In landscape the Agents list and the terminal show side by side, as on the
/// desktop; ctrl-b hides the list (the system's sidebar button and edge swipe do too).
struct PadRoot: View {
    @Environment(Design.self) private var d

    var body: some View {
        @Bindable var d = d
        NavigationSplitView(columnVisibility: $d.columns) {
            List(selection: $d.padSection) {
                Label("Agents", glyph: "bot")
                    .badge(d.hasMachines ? d.needsYou : 0)
                    .tag(PadSection.agents)
                    .accessibilityIdentifier("section-agents")
                Label("Spaces", glyph: "layout-grid")
                    .tag(PadSection.spaces)
                    .accessibilityIdentifier("section-spaces")
                Label("Machines", glyph: "server")
                    .badge(d.machines.filter { !$0.state.isConnected }.count)
                    .tag(PadSection.machines)
                    .accessibilityIdentifier("section-machines")
                Label("Settings", glyph: "settings")
                    .tag(PadSection.settings)
                    .accessibilityIdentifier("section-settings")
            }
            .navigationTitle("herdr")
        } content: {
            NavigationStack {
                switch d.padSection ?? .agents {
                case .agents: AgentsColumn()
                case .spaces: SpacesView()
                case .machines: MachinesList()
                case .settings: SettingsView()
                }
            }
            .navigationSplitViewColumnWidth(min: 300, ideal: 330, max: 420)
        } detail: {
            NavigationStack {
                if d.padSection == .machines, let m = d.selectedMachine {
                    MachineDetail(name: m).id(m)
                } else if d.hasMachines, let tab = d.shownTab {
                    TerminalPage(tabID: tab)
                } else {
                    Color(Arctic.canvas).ignoresSafeArea()
                }
            }
        }
        .navigationSplitViewStyle(.balanced)
        .overlay { PopupHost(pad: true) }
        .onChange(of: d.padSection) { old, new in
            // Desktop-popup machines (variant A) open over the screen instead of a column.
            if new == .machines, d.machinesStyle == .popups {
                d.padSection = old
                d.popup = .machines
            }
        }
    }
}

/// iPhone: a system tab bar over Agents, Spaces, Machines and Settings. Opening an agent or a
/// tab pushes its terminal, which hides the tab bar to give the terminal the screen.
struct PhoneRoot: View {
    @Environment(Design.self) private var d
    @State private var machinesPath: [String] = []

    var body: some View {
        @Bindable var d = d
        TabView(selection: $d.phoneTab) {
            Tab("Agents", image: "glyph-bot", value: PhoneTab.agents) {
                NavigationStack(path: $d.phonePath) {
                    AgentsColumn()
                        .navigationDestination(for: String.self) { tab in
                            TerminalPage(tabID: tab).toolbar(.hidden, for: .tabBar)
                        }
                }
            }
            .badge(d.hasMachines ? d.needsYou : 0)
            .accessibilityIdentifier("tab-agents")

            Tab("Spaces", image: "glyph-layout-grid", value: PhoneTab.spaces) {
                NavigationStack(path: $d.spacesPath) {
                    SpacesView()
                        .navigationDestination(for: String.self) { tab in
                            TerminalPage(tabID: tab).toolbar(.hidden, for: .tabBar)
                        }
                }
            }

            if d.machinesStyle == .native {
                Tab("Machines", image: "glyph-server", value: PhoneTab.machines) {
                    NavigationStack(path: $machinesPath) {
                        MachinesList()
                            .navigationDestination(for: String.self) { MachineDetail(name: $0) }
                    }
                }
                .badge(d.machines.filter { !$0.state.isConnected }.count)
            }

            Tab("Settings", image: "glyph-settings", value: PhoneTab.settings) {
                NavigationStack {
                    SettingsView()
                }
            }
        }
        .overlay { PopupHost(pad: false) }
        .onChange(of: d.selectedMachine) {
            if let m = d.selectedMachine { machinesPath = [m] }
        }
    }
}
