import SwiftUI

// The desktop's popup language (`crates/app/src/view/overlay.rs`, `list.rs`, `popup.rs`): a box
// in the popover color with a 1 pt border and radius 8, a title with its keys at the right, a
// dim description, and rows whose cursor is the selection blue. Eli wants it through the app.
// Text fields inside stay system text fields, styled to match, so selecting, pasting and
// dictation are the system's.

enum Popup: Equatable {
    /// The agents popup: the desktop's `cmd-p` picker over tabs, spaces and agents.
    case goTo
    /// Which machines' agents show (`ctrl-g /`).
    case machineFilter
    /// The Agents header's sort button.
    case sort
    /// Machines and Add Machine, desktop style (variant A).
    case machines
    case addMachine
}

enum MachinesStyle: String, CaseIterable, Identifiable {
    case popups = "Desktop popups"
    case native = "Native"
    var id: String { rawValue }
}

/// The popups' text, in the terminal font as the desktop's panels use `ui_font`.
struct PopupFont {
    let d: Design
    func callAsFunction(_ size: CGFloat, _ weight: UIFont.Weight = .regular) -> Font {
        Font(d.font.uiFont(size: size, bold: weight >= .semibold))
    }
}

enum PopupStyle {
    static let border = Color(hex: 0x858585).opacity(0.55)
    static let title = Color(hex: 0xF2F2F2)
}

/// The frame: title and keys, an optional description, then the body.
struct PopupFrame<Content: View>: View {
    @Environment(Design.self) private var d
    let title: String
    var keys: String = "Esc"
    var description: String? = nil
    var width: CGFloat = 520
    @ViewBuilder let content: Content

    var body: some View {
        let f = PopupFont(d: d)
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .firstTextBaseline) {
                Text(title).font(f(15, .semibold)).foregroundStyle(PopupStyle.title)
                Spacer()
                Button {
                    d.popup = nil
                } label: {
                    Text(keys).font(f(11.5)).foregroundStyle(Arctic.dim)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Close")
            }
            .padding(.horizontal, 16)
            .padding(.top, 14)
            .padding(.bottom, description == nil ? 8 : 6)
            if let description {
                Text(description)
                    .font(f(13))
                    .foregroundStyle(Arctic.dim)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.horizontal, 16)
                    .padding(.bottom, 10)
            }
            content
                .padding(.horizontal, 8)
                .padding(.bottom, 10)
        }
        .frame(maxWidth: width, alignment: .leading)
        .background(Arctic.canvas, in: RoundedRectangle(cornerRadius: 8))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(PopupStyle.border, lineWidth: 1))
        .shadow(color: .black.opacity(0.45), radius: 18, y: 8)
        .environment(\.colorScheme, .dark)
    }
}

/// A list row: the cursor's row is filled with the selection blue.
struct PopupRow<Content: View>: View {
    var selected = false
    var action: () -> Void = {}
    @ViewBuilder let content: Content

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) { content }
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(selected ? Arctic.selection : .clear, in: RoundedRectangle(cornerRadius: 6))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

/// A system text field in the desktop's field: a 1 pt border, radius 8.
struct PopupField: View {
    @Environment(Design.self) private var d
    let placeholder: String
    @Binding var text: String
    var glyph: String? = nil
    var keyboard: UIKeyboardType = .URL
    var id: String = ""

    var body: some View {
        HStack(spacing: 8) {
            if let glyph { Glyph(glyph, size: 15).foregroundStyle(Arctic.dim) }
            TextField("", text: $text, prompt: Text(placeholder).foregroundStyle(Arctic.dim))
                .textFieldStyle(.plain)
                .font(PopupFont(d: d)(14.5))
                .foregroundStyle(Arctic.foreground)
                .keyboardType(keyboard)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .accessibilityIdentifier(id)
        }
        .padding(.horizontal, 12)
        .frame(height: 40)
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(PopupStyle.border, lineWidth: 1))
    }
}

/// Where popups show: dialogs centered over the dimmed app (Machines, Add Machine), pickers
/// centered across near the top (Go to…), the Agents header's popups under it.
struct PopupHost: View {
    @Environment(Design.self) private var d
    let pad: Bool

    var body: some View {
        if let popup = d.popup {
            ZStack(alignment: .top) {
                Color.black.opacity(popup == .machines || popup == .addMachine ? 0.35 : 0.001)
                    .ignoresSafeArea()
                    .onTapGesture { d.popup = nil }
                    .accessibilityIdentifier("popup-scrim")
                Group {
                    switch popup {
                    case .goTo: GoToPopup()
                    case .machineFilter: MachineFilterPopup()
                    case .sort: SortPopup()
                    case .machines: MachinesPopup()
                    case .addMachine: AddMachinePopup()
                    }
                }
                .padding(.horizontal, pad ? 24 : 10)
                .padding(.top, topOffset(popup))
                .frame(maxWidth: .infinity, alignment: alignment(popup))
            }
        }
    }

    private func topOffset(_ p: Popup) -> CGFloat {
        switch p {
        case .machineFilter, .sort: pad ? 4 : 2
        case .goTo: pad ? 70 : 8
        case .machines, .addMachine: pad ? 110 : 8
        }
    }

    private func alignment(_ p: Popup) -> Alignment {
        switch p {
        case .machineFilter, .sort: pad ? .leading : .center
        default: .center
        }
    }
}

// MARK: The agents popup (Go to…)

struct GoToPopup: View {
    @Environment(Design.self) private var d
    @State private var query = ""

    var body: some View {
        let f = PopupFont(d: d)
        PopupFrame(title: "Go to…", width: 600) {
            PopupField(placeholder: "Go to a tab, space or agent…", text: $query, glyph: "search", keyboard: .default, id: "goto-field")
                .padding(.horizontal, 8)
                .padding(.bottom, 8)
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(d.spaces) { space in
                        let tabs = d.tabs.filter { $0.space == space.id }.filter {
                            query.isEmpty || d.title(of: $0).localizedCaseInsensitiveContains(query) || space.name.localizedCaseInsensitiveContains(query)
                        }
                        if !tabs.isEmpty {
                            HStack(spacing: 8) {
                                Text(String(space.name.prefix(1)).uppercased())
                                    .font(f(11, .semibold))
                                    .foregroundStyle(.white)
                                    .frame(width: 18, height: 18)
                                    .background(space.color, in: RoundedRectangle(cornerRadius: 4))
                                Text(space.name).font(f(12.5, .medium)).foregroundStyle(Arctic.dim)
                                Spacer()
                                Text(space.machine).font(f(11.5)).foregroundStyle(Arctic.dim)
                            }
                            .padding(.horizontal, 10)
                            .padding(.top, 10)
                            .padding(.bottom, 4)
                            ForEach(tabs) { tab in
                                let agent = d.agent(tab.agent)
                                PopupRow(selected: tab.id == d.shownTab) {
                                    d.popup = nil
                                    d.open(tab: tab.id)
                                } content: {
                                    Group {
                                        if let agent { Mark(status: agent.status) } else { Circle().fill(Arctic.dim).frame(width: 3, height: 3).frame(width: 13) }
                                    }
                                    .frame(width: 14)
                                    Text(d.title(of: tab)).font(f(14.5)).foregroundStyle(Arctic.foreground).lineLimit(1)
                                    Spacer()
                                    if agent?.status == .blocked {
                                        Text("needs you").font(f(12)).foregroundStyle(Arctic.blocked)
                                    }
                                    if let agent { ProgramIcon(program: agent.program, size: 13) }
                                }
                            }
                        }
                    }
                }
            }
            .frame(maxHeight: 360)
            Divider().overlay(PopupStyle.border).padding(.vertical, 6)
            PopupRow {} content: {
                Glyph("plus", size: 14).foregroundStyle(Arctic.dim)
                Text("new tab").font(f(14)).foregroundStyle(Arctic.dim)
            }
            PopupRow {} content: {
                Glyph("plus", size: 14).foregroundStyle(Arctic.dim)
                Text("new space").font(f(14)).foregroundStyle(Arctic.dim)
            }
        }
        .accessibilityIdentifier("goto-popup")
    }
}

// MARK: The machine filter

struct MachineFilterPopup: View {
    @Environment(Design.self) private var d

    var body: some View {
        let f = PopupFont(d: d)
        PopupFrame(title: "Agents from", keys: "Esc", width: 340) {
            PopupRow {
                d.hiddenMachines = []
            } content: {
                CheckBox(on: d.hiddenMachines.isEmpty)
                Text("All machines").font(f(14.5)).foregroundStyle(Arctic.dim)
                Spacer()
            }
            ForEach(d.machines) { m in
                let count = d.agents.filter { d.space($0.space)?.machine == m.name }.count
                PopupRow {
                    if d.hiddenMachines.contains(m.name) { d.hiddenMachines.remove(m.name) } else { d.hiddenMachines.insert(m.name) }
                } content: {
                    CheckBox(on: !d.hiddenMachines.contains(m.name))
                    Text(m.name).font(f(14.5)).foregroundStyle(Arctic.foreground)
                    Spacer()
                    if !m.state.isConnected { Text("offline").font(f(12)).foregroundStyle(Arctic.dim) }
                    Text("\(count) agent\(count == 1 ? "" : "s")").font(f(12)).foregroundStyle(Arctic.dim)
                }
                .accessibilityIdentifier("filter-\(m.name)")
            }
        }
        .accessibilityIdentifier("machine-filter-popup")
    }
}

struct CheckBox: View {
    let on: Bool
    var body: some View {
        RoundedRectangle(cornerRadius: 4)
            .strokeBorder(on ? Arctic.working : Arctic.dim, lineWidth: 1.5)
            .background(on ? Arctic.working.opacity(0.18) : .clear, in: RoundedRectangle(cornerRadius: 4))
            .overlay { if on { Glyph("check", size: 12).foregroundStyle(Arctic.working) } }
            .frame(width: 18, height: 18)
    }
}

// MARK: The sort menu

struct SortPopup: View {
    @Environment(Design.self) private var d

    var body: some View {
        let f = PopupFont(d: d)
        PopupFrame(title: "Sort agents", width: 240) {
            ForEach(Sort.allCases) { sort in
                PopupRow(selected: d.sort == sort) {
                    d.sort = sort
                    d.popup = nil
                } content: {
                    Text(sort == .priority ? "Priority" : "Grouped by space").font(f(14.5)).foregroundStyle(Arctic.foreground)
                    Spacer()
                    if d.sort == sort { Glyph("check", size: 14).foregroundStyle(Arctic.foreground) }
                }
            }
        }
    }
}

// MARK: Machines, desktop style (variant A)

struct MachinesPopup: View {
    @Environment(Design.self) private var d
    @State private var open: String?
    @State private var copied: String?

    var body: some View {
        let f = PopupFont(d: d)
        PopupFrame(
            title: "Machines",
            description: "Your computers, reached over SSH. Their terminals keep running when you disconnect."
        ) {
            ScrollView {
                VStack(alignment: .leading, spacing: 2) {
                    ForEach(d.machines) { m in
                        PopupRow(selected: open == m.name) {
                            open = open == m.name ? nil : m.name
                        } content: {
                            Circle().fill(m.dot).frame(width: 8, height: 8)
                            Glyph("server", size: 16).foregroundStyle(Arctic.dim)
                            VStack(alignment: .leading, spacing: 3) {
                                Text(m.name).font(f(14.5)).foregroundStyle(Arctic.foreground)
                                Text(m.detail).font(f(12.5)).foregroundStyle(Arctic.dim)
                                if case .failed(_, .addKey?) = m.state {
                                    Text("needs this device's key: run this there once").font(f(12.5)).foregroundStyle(Arctic.blocked)
                                    Text(d.addKeyCommand).font(f(12)).foregroundStyle(Arctic.foreground).textSelection(.enabled)
                                }
                                if case .failed(_, .hostKeyChanged?) = m.state {
                                    Text("its host key changed: check it on \(m.name) before trusting the new one").font(f(12.5)).foregroundStyle(Arctic.blocked)
                                }
                            }
                            Spacer(minLength: 0)
                        }
                        .accessibilityIdentifier("pmachine-\(m.name)")
                        if open == m.name { menu(m) }
                    }
                    PopupRow {
                        d.popup = .addMachine
                    } content: {
                        Glyph("plus", size: 16).foregroundStyle(Arctic.dim).frame(width: 34, alignment: .trailing)
                        Text("Add a machine").font(f(14.5)).foregroundStyle(Arctic.foreground)
                        Spacer()
                    }
                    .accessibilityIdentifier("padd-machine")
                }
            }
            .frame(maxHeight: 520)
            .fixedSize(horizontal: false, vertical: true)
        }
        .accessibilityIdentifier("machines-popup")
    }

    /// A machine's menu, as the desktop opens it on Enter or a click.
    private func menu(_ m: Machine) -> some View {
        let f = PopupFont(d: d)
        var items: [(String, () -> Void)] = []
        items.append((m.state.isConnected ? "Reconnect" : "Connect now", {}))
        if case .failed(_, .addKey?) = m.state {
            items.append((copied == m.name ? "Copied" : "Copy the command", {
                UIPasteboard.general.string = d.addKeyCommand
                copied = m.name
            }))
        }
        items.append(("Rename…", {}))
        items.append(("Remove…", {}))
        return VStack(alignment: .leading, spacing: 0) {
            ForEach(items.indices, id: \.self) { i in
                PopupRow(action: items[i].1) {
                    Text(items[i].0).font(f(13.5)).foregroundStyle(i == items.count - 1 ? Color(hex: 0xF48771) : Arctic.foreground)
                    Spacer()
                }
            }
        }
        .padding(4)
        .background(Color(hex: 0x252526), in: RoundedRectangle(cornerRadius: 6))
        .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(PopupStyle.border, lineWidth: 1))
        .padding(.leading, 44)
        .padding(.trailing, 8)
        .padding(.bottom, 4)
    }
}

/// Add a machine, desktop style: the desktop's dialog, with the same choices as the native
/// form (directly, or through a machine) and the key step.
struct AddMachinePopup: View {
    @Environment(Design.self) private var d
    @State private var how = "direct"
    @State private var address = ""
    @State private var name = ""
    @State private var via = "MacBook"
    @State private var copied = false
    @State private var phase = "editing"
    @State private var tries = 0

    private var device: String { UIDevice.current.userInterfaceIdiom == .pad ? "iPad" : "iPhone" }

    var body: some View {
        let f = PopupFont(d: d)
        // A machine is reached through one this device connects to directly.
        let relays = d.machines.filter {
            guard $0.state.isConnected, case .direct = $0.route else { return false }
            return true
        }
        PopupFrame(
            title: "Add a machine",
            description: "A VPS, a Mac mini, a box at home: anything that runs herdr-core and SSH reaches."
        ) {
            VStack(alignment: .leading, spacing: 8) {
                if !relays.isEmpty {
                    HStack(spacing: 6) {
                        choice("Directly from this \(device)", "direct")
                        ForEach(relays) { m in choice("Through \(m.name)", "via-\(m.name)") }
                    }
                    .padding(.horizontal, 8)
                }
                PopupField(
                    placeholder: how == "direct" ? "user@host, a host name or a Tailscale name" : "a Host from \(via)'s ~/.ssh/config, or user@host",
                    text: $address,
                    glyph: "server",
                    id: "paddress"
                )
                .padding(.horizontal, 8)
                PopupField(placeholder: "Name (optional)", text: $name, keyboard: .default)
                    .padding(.horizontal, 8)

                if how == "direct" {
                    Text("Let this \(device) sign in: run this once on the machine")
                        .font(f(12.5))
                        .foregroundStyle(Arctic.dim)
                        .padding(.horizontal, 10)
                        .padding(.top, 6)
                    Text(d.addKeyCommand)
                        .font(f(12))
                        .foregroundStyle(Arctic.foreground)
                        .textSelection(.enabled)
                        .padding(10)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(Color.white.opacity(0.04), in: RoundedRectangle(cornerRadius: 6))
                        .padding(.horizontal, 8)
                    PopupRow {
                        UIPasteboard.general.string = d.addKeyCommand
                        copied = true
                    } content: {
                        Glyph(copied ? "check" : "copy", size: 15).foregroundStyle(Arctic.dim)
                        Text(copied ? "Copied" : "Copy the command").font(f(14)).foregroundStyle(Arctic.foreground)
                        Spacer()
                    }
                    .accessibilityIdentifier("pcopy")
                }
                switch phase {
                case "connecting":
                    HStack(spacing: 8) {
                        Spinner(size: 12)
                        Text("Connecting to \(address)…").font(f(13)).foregroundStyle(Arctic.dim)
                    }
                    .padding(.horizontal, 10)
                case "failed":
                    Text("Couldn't sign in to \(address): it doesn't have this \(device)'s key yet. Run the command above there, then add it again.")
                        .font(f(13))
                        .foregroundStyle(Arctic.blocked)
                        .padding(.horizontal, 10)
                        .accessibilityIdentifier("perror")
                default:
                    EmptyView()
                }
                PopupRow(selected: !address.isEmpty) {
                    add()
                } content: {
                    Text("↵").font(f(13)).foregroundStyle(Arctic.dim)
                    Text("Add \(address.isEmpty ? "the machine" : address)").font(f(14.5)).foregroundStyle(Arctic.foreground)
                    Spacer()
                }
                .disabled(address.isEmpty)
                .accessibilityIdentifier("padd")
            }
        }
        .accessibilityIdentifier("add-machine-popup")
    }

    private func choice(_ title: String, _ tag: String) -> some View {
        let f = PopupFont(d: d)
        let on = how == tag
        return Button {
            how = tag
            if tag.hasPrefix("via-") { via = String(tag.dropFirst(4)) }
        } label: {
            Text(title)
                .font(f(12.5))
                .foregroundStyle(on ? Arctic.foreground : Arctic.dim)
                .padding(.horizontal, 10)
                .frame(height: 28)
                .background(on ? Arctic.selection : .clear, in: RoundedRectangle(cornerRadius: 6))
                .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(on ? .clear : PopupStyle.border, lineWidth: 1))
        }
        .buttonStyle(.plain)
    }

    private func add() {
        phase = "connecting"
        tries += 1
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.2) {
            if how == "direct" && !copied && tries == 1 {
                phase = "failed"
                return
            }
            if d.scenario == .empty { d.scenario = .connected } else {
                let host = address.split(separator: "@").last.map(String.init) ?? address
                d.machines.append(Machine(
                    name: name.isEmpty ? String(host.split(separator: ".").first ?? "") : name,
                    route: how == "direct" ? .direct(target: address) : .relayed(by: via, target: address),
                    state: .connected(version: "0.1.22")
                ))
            }
            d.popup = .machines
        }
    }
}
