import SwiftUI

/// Spaces, as prototype B sets them up: a card per space (its color, name and machine), with
/// each tab drawn as a small map of its panes, then New Tab. Cards are system group boxes and
/// the tiles system buttons, in the system's colors.
struct SpacesView: View {
    @Environment(Design.self) private var d

    var body: some View {
        Group {
            if !d.hasMachines {
                ContentUnavailableView {
                    Label("No Spaces", glyph: "layout-grid")
                } description: {
                    Text("Spaces come from the machines you add.")
                }
            } else {
                ScrollView {
                    LazyVStack(spacing: 12) {
                        ForEach(d.spaces) { space in
                            SpaceCard(space: space)
                        }
                    }
                    .padding(.horizontal)
                    .padding(.bottom)
                }
            }
        }
        .navigationTitle("Spaces")
        .columnTitleStyle()
    }
}

private struct SpaceCard: View {
    @Environment(Design.self) private var d
    let space: Space

    var body: some View {
        GroupBox {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 92, maximum: 140), spacing: 10, alignment: .top)], alignment: .leading, spacing: 12) {
                ForEach(d.tabs.filter { $0.space == space.id }) { tab in
                    TabTile(tab: tab)
                }
                Button {} label: {
                    VStack(alignment: .leading, spacing: 5) {
                        RoundedRectangle(cornerRadius: 6)
                            .fill(Color(.tertiarySystemFill))
                            .frame(height: 54)
                            .overlay(Glyph("plus", size: 18).foregroundStyle(.secondary))
                        Text("New Tab").font(.caption).foregroundStyle(.secondary)
                    }
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("new-tab-\(space.id)")
            }
            .padding(.top, 4)
        } label: {
            HStack(spacing: 8) {
                RoundedRectangle(cornerRadius: 3).fill(space.color).frame(width: 12, height: 12)
                Text(space.name).font(.headline)
                Spacer()
                Label(space.machine, glyph: "server")
                    .labelStyle(.titleOnly)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }
        }
        .contextMenu {
            Button {} label: { Label("New Tab", glyph: "plus") }
            Button {} label: { Text("Rename…") }
        }
    }
}

private struct TabTile: View {
    @Environment(Design.self) private var d
    let tab: TermTab

    var body: some View {
        let shown = d.shownTab == tab.id
        let agent = d.agent(tab.agent)
        Button {
            d.open(tab: tab.id)
        } label: {
            VStack(alignment: .leading, spacing: 5) {
                PaneMap(tab: tab, shown: shown, focused: d.focusedPane)
                    .frame(height: 54)
                HStack(spacing: 4) {
                    if let agent { ProgramIcon(program: agent.program, size: 11) }
                    Text(d.title(of: tab)).font(.caption).lineLimit(1)
                    if let agent { Mark(status: agent.status) }
                }
                .foregroundStyle(.primary)
            }
        }
        .buttonStyle(.plain)
        .contextMenu {
            Button { d.open(tab: tab.id) } label: { Label("Open", glyph: "terminal") }
            Button {} label: { Text("Rename…") }
            Button(role: .destructive) {} label: { Label("Close Tab", glyph: "x") }
        }
        .accessibilityIdentifier("tab-\(tab.id)")
    }
}

/// A tab as a small map of its panes.
struct PaneMap: View {
    let tab: TermTab
    let shown: Bool
    let focused: String

    var body: some View {
        let layout = tab.split == .down ? AnyLayout(VStackLayout(spacing: 3)) : AnyLayout(HStackLayout(spacing: 3))
        layout {
            ForEach(tab.panes, id: \.self) { pane in
                RoundedRectangle(cornerRadius: 3)
                    .fill(shown && pane == focused ? Color.accentColor.opacity(0.45) : Color(.tertiarySystemFill))
            }
        }
        .padding(3)
        .background(Color(.secondarySystemFill), in: RoundedRectangle(cornerRadius: 6))
        .overlay {
            if shown { RoundedRectangle(cornerRadius: 6).strokeBorder(Color.accentColor, lineWidth: 1.5) }
        }
    }
}
