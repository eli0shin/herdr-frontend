import SwiftUI

/// The Agents screen: the desktop-look list under a system navigation bar, with search, the
/// machine filter and the sort as system menus, and the connection status in the bottom
/// toolbar as Mail shows "Updated Just Now".
struct AgentsColumn: View {
    @Environment(Design.self) private var d

    var body: some View {
        @Bindable var d = d
        Group {
            if !d.hasMachines {
                ContentUnavailableView {
                    Label("No Machines", glyph: "server")
                } description: {
                    Text("Add a machine that runs herdr-core, and its agents show up here.")
                } actions: {
                    Button("Add Machine") { d.addMachine() }
                        .buttonStyle(.borderedProminent)
                        .accessibilityIdentifier("empty-add-machine")
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Arctic.canvas)
            } else {
                AgentsList()
                    .searchable(text: $d.query, prompt: "Agents and Spaces")
            }
        }
        .navigationTitle("Agents")
        .columnTitleStyle()
        .navigationSubtitle(d.jumping ? "Type a label to jump · esc cancels" : "")
        .toolbar {
            if d.hasMachines {
                ToolbarItemGroup(placement: .primaryAction) {
                    // The desktop header's two buttons, opening the desktop's popups.
                    Button { d.popup = d.popup == .machineFilter ? nil : .machineFilter } label: {
                        Label(d.hiddenMachines.isEmpty ? "Machines Shown" : "\(d.hiddenMachines.count) Hidden", glyph: "monitor")
                    }
                    .accessibilityIdentifier("machine-filter")
                    Button { d.popup = d.popup == .sort ? nil : .sort } label: {
                        Label("Sort", glyph: d.sort == .priority ? "clock" : "layers")
                    }
                    .accessibilityIdentifier("sort")
                }
                ToolbarItem(placement: .status) {
                    Button { d.showMachines() } label: { ConnectionStatus() }
                        .buttonStyle(.plain)
                }
            }
        }
        .toolbar(d.hasMachines ? .visible : .hidden, for: .bottomBar)
    }
}

/// The bottom toolbar's status line: every machine's state at a glance.
struct ConnectionStatus: View {
    @Environment(Design.self) private var d

    var body: some View {
        let main = d.mainMachine
        HStack(spacing: 6) {
            switch main?.state {
            case .connecting?:
                ProgressView().controlSize(.mini)
                Text("Connecting to \(main!.name)…")
            case .reconnecting?:
                ProgressView().controlSize(.mini)
                Text("Reconnecting to \(main!.name)…")
            case .offline?:
                Text("\(main!.name) is offline · retrying")
            case .failed?:
                Text("Can't connect to \(main!.name)")
            default:
                let down = d.machines.filter { !$0.state.isConnected }.count
                Text(down == 0 ? "All machines connected" : "\(d.machines.count - down) of \(d.machines.count) machines connected")
            }
        }
        .font(.caption)
        .foregroundStyle(.secondary)
        .accessibilityIdentifier("connection-status")
    }
}
