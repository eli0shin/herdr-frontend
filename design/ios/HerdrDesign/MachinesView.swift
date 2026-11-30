import SwiftUI

/// Machines, listed as prototype B lists them: a status dot, the machine's own name (never
/// "This computer"), then how it's reached and its version or what's wrong. A system list;
/// Add Machine is the toolbar's.
struct MachinesList: View {
    @Environment(Design.self) private var d

    var body: some View {
        @Bindable var d = d
        Group {
            if !d.hasMachines {
                ContentUnavailableView {
                    Label("No Machines", glyph: "server")
                } description: {
                    Text("Add a machine that runs herdr-core. The machines it already reaches come with it.")
                } actions: {
                    Button("Add Machine") { d.addMachine() }
                        .buttonStyle(.borderedProminent)
                }
            } else {
                let pad = UIDevice.current.userInterfaceIdiom == .pad
                List(selection: pad ? $d.selectedMachine : .constant(nil)) {
                    Section {
                        ForEach(d.machines) { m in
                            if pad {
                                // The detail column shows the selected machine.
                                MachineRow(machine: m)
                                    .tag(m.name)
                                    .accessibilityIdentifier("machine-\(m.name)")
                            } else {
                                NavigationLink(value: m.name) {
                                    MachineRow(machine: m)
                                }
                                .accessibilityIdentifier("machine-\(m.name)")
                            }
                        }
                    } footer: {
                        Text("Relayed machines are reached through another machine's core, with its SSH setup. The others connect straight from this \(UIDevice.current.userInterfaceIdiom == .pad ? "iPad" : "iPhone").")
                    }
                }
            }
        }
        .navigationTitle("Machines")
        .columnTitleStyle()
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button { d.addingMachine = true } label: { Label("Add Machine", glyph: "plus") }
                    .accessibilityIdentifier("add-machine")
            }
        }
    }
}

struct MachineRow: View {
    let machine: Machine

    var body: some View {
        HStack(spacing: 12) {
            Circle().fill(machine.dot).frame(width: 9, height: 9)
            VStack(alignment: .leading, spacing: 2) {
                Text(machine.name)
                Text(machine.detail)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            }
        }
        .padding(.vertical, 2)
    }
}

/// One machine: its state, how it's reached, what to do when it isn't connected, rename and
/// remove. A system form.
struct MachineDetail: View {
    @Environment(Design.self) private var d
    let name: String
    @State private var editedName = ""
    @State private var confirmRemove = false
    @State private var copied = false

    var body: some View {
        if let m = d.machines.first(where: { $0.name == name }) {
            Form {
                Section {
                    LabeledContent("Status") {
                        HStack(spacing: 6) {
                            Circle().fill(m.dot).frame(width: 8, height: 8)
                            Text(status(m))
                        }
                    }
                    if case .connected(let v) = m.state { LabeledContent("herdr-core", value: v) }
                    if case .offline(let why) = m.state { LabeledContent("Reason", value: why) }
                }

                if case .failed(let why, let fix) = m.state {
                    switch fix {
                    case .addKey?:
                        Section {
                            Text(d.addKeyCommand)
                                .font(.system(.footnote, design: .monospaced))
                                .textSelection(.enabled)
                            Button {
                                UIPasteboard.general.string = d.addKeyCommand
                                copied = true
                            } label: {
                                Label(copied ? "Copied" : "Copy Command", glyph: copied ? "check" : "copy")
                            }
                            .accessibilityIdentifier("copy-command")
                            ShareLink(item: d.addKeyCommand) { Label("Share Command", glyph: "share") }
                        } header: {
                            Text("Add This Device's Key")
                        } footer: {
                            Text("\(why): \(m.name) doesn't have this device's key yet. Run the command once on \(m.name), then tap Try Again.")
                        }
                    case .hostKeyChanged(let old, let new)?:
                        Section {
                            LabeledContent("Pinned", value: old)
                            LabeledContent("Presented", value: new)
                            Button("Trust the New Key", role: .destructive) {}
                        } header: {
                            Text("Host Key Changed")
                        } footer: {
                            Text("\(m.name) presented a different host key than the one pinned when it was added. If it wasn't reinstalled, don't trust the new key: someone may be posing as it. Compare with `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub` run on \(m.name).")
                        }
                    case nil:
                        EmptyView()
                    }
                }

                Section {
                    TextField("Name", text: $editedName)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                    switch m.route {
                    case .direct(let target):
                        LabeledContent("Reached", value: "Directly")
                        LabeledContent("Address", value: target)
                        LabeledContent("Host Key", value: "ED25519 · SHA256:3J0q…uE5A")
                    case .relayed(let by, let target):
                        LabeledContent("Reached", value: "Through \(by)")
                        LabeledContent("Host on \(by)", value: target)
                    }
                } header: {
                    Text("Connection")
                }

                Section {
                    switch m.state {
                    case .connected:
                        Button("Reconnect") {}
                    case .failed:
                        Button("Try Again") {}
                    default:
                        Button("Connect Now") {}
                    }
                }

                Section {
                    Button("Remove Machine", role: .destructive) { confirmRemove = true }
                } footer: {
                    Text("Its terminals keep running on \(m.name).")
                }
            }
            .navigationTitle(m.name)
            .navigationBarTitleDisplayMode(.inline)
            .onAppear { editedName = m.name }
            .confirmationDialog("Remove \(m.name)?", isPresented: $confirmRemove, titleVisibility: .visible) {
                Button("Remove Machine", role: .destructive) {}
            } message: {
                Text("Its agents leave this list. Its terminals keep running there.")
            }
        } else {
            ContentUnavailableView("No Machine Selected", image: "glyph-server")
        }
    }

    private func status(_ m: Machine) -> String {
        switch m.state {
        case .connected: "Connected"
        case .connecting: "Connecting…"
        case .reconnecting(let n): "Reconnecting (attempt \(n))…"
        case .offline: "Offline"
        case .failed: "Can't connect"
        }
    }
}
