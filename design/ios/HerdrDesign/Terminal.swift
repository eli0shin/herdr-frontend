import SwiftUI

/// One pane's screen: the pretend terminal, drawn in the terminal font at the pane's grid,
/// as libghostty-vt's screen is in the real app. Padding is balanced, as in Eli's Ghostty.
struct TerminalPane: View {
    @Environment(Design.self) private var d
    let pane: String
    let focused: Bool
    let keys: KeyBarState

    var body: some View {
        GeometryReader { geo in
            let font = d.font.uiFont(size: d.fontSize)
            let bold = d.font.uiFont(size: d.fontSize, bold: true)
            let cell = ("M" as NSString).size(withAttributes: [.font: font]).width
            let lineH = ceil(font.lineHeight)
            let cols = max(Int(geo.size.width / cell), 10)
            let rows = max(Int(geo.size.height / lineH), 1)
            let all = Fixtures.screens[pane]?.lines(cols, rows) ?? []
            let first = max(all.count - rows, 0)
            let shown = Array(all[first...])
            let padX = (geo.size.width - CGFloat(cols) * cell) / 2
            let padY = (geo.size.height - CGFloat(rows) * lineH) / 2
            ZStack(alignment: .topLeading) {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(Array(shown.enumerated()), id: \.offset) { i, line in
                        Text(Markup.attributed(
                            line, cols: cols, input: d.inputs[pane] ?? "",
                            cursor: focused, font: font, bold: bold
                        ))
                        .lineLimit(1)
                        .fixedSize()
                        .frame(width: CGFloat(cols) * cell, height: lineH, alignment: .leading)
                    }
                }
                .padding(.leading, padX)
                .padding(.top, padY)
                if focused {
                    TerminalInput(keys: keys, grid: Grid(
                        lines: shown.map { Markup.plain($0, cols: cols) },
                        cell: cell,
                        lineHeight: lineH,
                        origin: CGPoint(x: padX, y: padY)
                    ))
                }
            }
            .frame(width: geo.size.width, height: geo.size.height, alignment: .topLeading)
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("pane-\(pane)")
            .accessibilityValue("\(cols)x\(rows)")
        }
        .background(Arctic.canvas)
        .clipped()
    }
}

/// A tab's terminal page: its panes (side by side on iPad, the focused one on iPhone), under a
/// system navigation bar whose title menu switches tabs in the space. No split or new-tab
/// buttons: the keys do that, as on the desktop.
struct TerminalPage: View {
    @Environment(Design.self) private var d
    let tabID: String
    @State private var keys = KeyBarState()

    var body: some View {
        let tab = d.tab(tabID)
        let space = tab.flatMap { d.space($0.space) }
        let machine = d.machines.first { $0.name == space?.machine }
        let relayVia: Machine? = {
            if case .relayed(let by, _) = machine?.route { return d.machines.first { $0.name == by } }
            return nil
        }()
        let pad = UIDevice.current.userInterfaceIdiom == .pad
        let panes = pad ? (tab?.panes ?? []) : [d.focusedPane].filter { tab?.panes.contains($0) ?? false }

        Group {
            if let tab, let machine {
                ZStack {
                    HStack(spacing: 0) {
                        ForEach(Array(panes.enumerated()), id: \.element) { i, pane in
                            if i > 0 { Rectangle().fill(Color.white.opacity(0.12)).frame(width: 1) }
                            TerminalPane(pane: pane, focused: pane == d.focusedPane && machine.state.isConnected, keys: keys)
                                .onTapGesture { d.focusedPane = pane }
                        }
                    }
                    .opacity(machine.state.isConnected ? 1 : 0.35)
                    ConnectionOverlay(machine: machine, via: relayVia)
                }
                .navigationTitle(d.title(ofPane: d.focusedPane))
                .toolbar {
                    // The title opens the agents popup (the desktop's Go to…, cmd-p).
                    ToolbarItem(placement: .principal) {
                        Button { d.popup = .goTo } label: {
                            VStack(spacing: 1) {
                                HStack(spacing: 6) {
                                    ProgramIcon(program: d.program(ofPane: d.focusedPane), size: 14)
                                    Text(d.title(ofPane: d.focusedPane)).font(.headline).lineLimit(1)
                                    Glyph("chevron-down", size: 12).foregroundStyle(.secondary)
                                }
                                Text(subtitle(tab: tab, space: space, machine: machine))
                                    .font(.caption)
                                    .foregroundStyle(d.prefixPending ? Arctic.working : .secondary)
                                    .lineLimit(1)
                            }
                            .foregroundStyle(.primary)
                        }
                        .buttonStyle(.plain)
                        .simultaneousGesture(DragGesture(minimumDistance: 24).onEnded { g in
                            // A swipe on the title steps through a split tab's panes on iPhone.
                            guard abs(g.translation.width) > 40, let i = tab.panes.firstIndex(of: d.focusedPane) else { return }
                            let step = g.translation.width < 0 ? 1 : tab.panes.count - 1
                            d.focusedPane = tab.panes[(i + step) % tab.panes.count]
                        })
                        .accessibilityIdentifier("terminal-title")
                    }
                }
            } else {
                ContentUnavailableView {
                    Label("No Terminal", glyph: "terminal")
                } description: {
                    Text("Pick an agent or a tab.")
                }
            }
        }
        .background(Arctic.canvas)
        .navigationBarTitleDisplayMode(.inline)
        .toolbarBackground(Arctic.canvas, for: .navigationBar)
        .onChange(of: d.focusedPane) { keys.levels = [:] }
    }

    private func subtitle(tab: TermTab, space: Space?, machine: Machine) -> String {
        if d.prefixPending { return "⌃G: t new tab · v split right · h split down · q close tab" }
        switch machine.state {
        case .reconnecting: return "Reconnecting to \(machine.name)…"
        case .connecting: return "Connecting to \(machine.name)…"
        default: break
        }
        var parts = [space?.name ?? ""]
        if tab.agent == nil, let name = tab.name { parts[0] += " › \(name)" }
        parts.append(machine.name)
        if tab.panes.count > 1, UIDevice.current.userInterfaceIdiom == .phone {
            let i = (tab.panes.firstIndex(of: d.focusedPane) ?? 0) + 1
            parts.append("pane \(i) of \(tab.panes.count)")
        }
        return parts.joined(separator: " · ")
    }
}

/// What a terminal shows while its machine isn't connected: the last screen, dimmed, under the
/// system's unavailable view with what to do.
struct ConnectionOverlay: View {
    @Environment(Design.self) private var d
    let machine: Machine
    let via: Machine?

    var body: some View {
        switch machine.state {
        case .connected:
            EmptyView()
        case .connecting, .reconnecting:
            ProgressView {
                Text(machine.state == .connecting ? "Connecting to \(machine.name)…" : "Reconnecting to \(machine.name)…")
            }
            .controlSize(.large)
        case .offline(let why):
            ContentUnavailableView {
                Label("\(machine.name) Is Offline", glyph: "wifi-off")
            } description: {
                Text(via.map { "\($0.name) can't reach it: \(why)." } ?? "\(why). herdr keeps trying; the terminal comes back where it was.")
            } actions: {
                Button("Try Now") {}.buttonStyle(.borderedProminent)
                Button("Show Machines") { showMachines() }
            }
        case .failed(let why, _):
            ContentUnavailableView {
                Label("Can't Connect to \(machine.name)", glyph: "triangle-alert")
            } description: {
                Text("\(why). Open the machine to see what to do.")
            } actions: {
                Button("Show \(machine.name)") { showMachines() }.buttonStyle(.borderedProminent)
            }
        }
    }

    private func showMachines() {
        d.showMachines(machine.name)
    }
}
