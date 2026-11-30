import SwiftUI

/// Add Machine: a system form sheet. Directly needs the address and this device's key in the
/// machine's `authorized_keys` (the command to copy is right there); through a machine needs
/// only how that machine's own SSH reaches it. Every field is a system text field, so
/// selecting, copying, pasting and dictation are the system's.
struct AddMachineView: View {
    @Environment(Design.self) private var d
    @Environment(\.dismiss) private var dismiss

    enum How: String, Hashable { case direct, relayed }
    enum Phase: Equatable { case editing, connecting, failed(String) }

    @State private var how: How = .direct
    @State private var address = ""
    @State private var port = ""
    @State private var name = ""
    @State private var via = "MacBook"
    @State private var relayHost = ""
    @State private var phase: Phase = .editing
    @State private var copied = false
    @State private var attempts = 0
    @FocusState private var focus: Field?

    enum Field { case address, port, name, relayHost }

    private var device: String { UIDevice.current.userInterfaceIdiom == .pad ? "iPad" : "iPhone" }
    /// A machine is reached through one this device connects to directly.
    private var relays: [Machine] {
        d.machines.filter {
            guard $0.state.isConnected, case .direct = $0.route else { return false }
            return true
        }
    }

    /// The name it gets when none is typed: the host's first label.
    private var defaultName: String {
        let host = (how == .direct ? address : relayHost)
            .split(separator: "@").last.map(String.init) ?? ""
        return host.split(separator: ".").first.map(String.init) ?? ""
    }

    private var canAdd: Bool {
        phase != .connecting && !(how == .direct ? address : relayHost).trimmingCharacters(in: .whitespaces).isEmpty
    }

    var body: some View {
        NavigationStack {
            Form {
                if !relays.isEmpty {
                    Section {
                        Picker("Connect", selection: $how) {
                            Text("Directly").tag(How.direct)
                            Text("Through a Machine").tag(How.relayed)
                        }
                        .pickerStyle(.segmented)
                        .accessibilityIdentifier("how")
                    } footer: {
                        Text(how == .direct
                            ? "This \(device) connects to the machine over SSH. It stays reachable while other machines sleep."
                            : "Another machine's core reaches it with that machine's own SSH setup. Nothing to set up here.")
                    }
                }

                if how == .direct {
                    Section {
                        TextField("Address", text: $address, prompt: Text(verbatim: "user@host"))
                            .keyboardType(.URL)
                            .textContentType(.URL)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .focused($focus, equals: .address)
                            .submitLabel(.next)
                            .accessibilityIdentifier("address")
                        TextField("Port", text: $port, prompt: Text(verbatim: "22"))
                            .keyboardType(.numberPad)
                            .focused($focus, equals: .port)
                            .accessibilityIdentifier("port")
                        TextField("Name", text: $name, prompt: Text(defaultName.isEmpty ? "Name" : defaultName))
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .focused($focus, equals: .name)
                            .accessibilityIdentifier("name")
                    } header: {
                        Text("Machine")
                    } footer: {
                        Text("A host name, an IP address or a Tailscale name. herdr runs `hc connect` there.")
                    }
                switch phase {
                case .editing:
                    EmptyView()
                case .connecting:
                    Section {
                        HStack(spacing: 10) {
                            ProgressView()
                            Text("Connecting to \(how == .direct ? address : relayHost)…").foregroundStyle(.secondary)
                        }
                    }
                case .failed(let why):
                    Section {
                        Label {
                            Text(why)
                        } icon: {
                            Glyph("triangle-alert", size: 18).foregroundStyle(.red)
                        }
                        .accessibilityIdentifier("add-error")
                    } footer: {
                        Text("Copy the command above, run it on the machine, then tap Add again.")
                    }
                }

                    Section {
                        Text(d.addKeyCommand)
                            .font(.system(.footnote, design: .monospaced))
                            .textSelection(.enabled)
                            .accessibilityIdentifier("key-command")
                        Button {
                            UIPasteboard.general.string = d.addKeyCommand
                            copied = true
                        } label: {
                            Label(copied ? "Copied" : "Copy Command", glyph: copied ? "check" : "copy")
                        }
                        .accessibilityIdentifier("copy-command")
                        ShareLink(item: d.addKeyCommand) { Label("Share Command", glyph: "share") }
                    } header: {
                        Text("Let This \(device) Sign In")
                    } footer: {
                        Text("Run this once on the machine, in any terminal. It adds this \(device)'s key to ~/.ssh/authorized_keys. Skip it with Tailscale SSH.")
                    }
                } else {
                    Section {
                        Picker("Through", selection: $via) {
                            ForEach(relays) { Text($0.name).tag($0.name) }
                        }
                        TextField("Host", text: $relayHost, prompt: Text(verbatim: "devbox"))
                            .keyboardType(.URL)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .focused($focus, equals: .relayHost)
                            .accessibilityIdentifier("relay-host")
                        TextField("Name", text: $name, prompt: Text(defaultName.isEmpty ? "Name" : defaultName))
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                    } header: {
                        Text("Machine")
                    } footer: {
                        Text("How \(via)'s ssh reaches it: a host from \(via)'s ~/.ssh/config, or user@host. \(via) must be on for it to show.")
                    }
                    if phase == .connecting {
                        Section {
                            HStack(spacing: 10) {
                                ProgressView()
                                Text("Connecting to \(relayHost) through \(via)…").foregroundStyle(.secondary)
                            }
                        }
                    }
                }

            }
            .navigationTitle("Add Machine")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Add") { add() }
                        .disabled(!canAdd)
                        .accessibilityIdentifier("add")
                }
            }
            .onAppear {
                if ProcessInfo.processInfo.arguments.contains("-focusAddress") { focus = .address }
            }
        }
    }

    /// Pretends to connect: the first direct try fails as a machine without the key does,
    /// unless the command was copied; the next one works.
    private func add() {
        focus = nil
        phase = .connecting
        attempts += 1
        let delay = ProcessInfo.processInfo.arguments.contains("-slowConnect") ? 30.0 : 1.2
        DispatchQueue.main.asyncAfter(deadline: .now() + delay) {
            if how == .direct && !copied && attempts == 1 {
                phase = .failed("Permission denied (publickey): the machine doesn't have this \(device)'s key yet.")
                return
            }
            if d.scenario == .empty {
                // The first machine: its pretend herd (MacBook's, in the design) arrives with it.
                d.scenario = .connected
            } else {
                let machineName = name.isEmpty ? defaultName : name
                let route: Route = how == .direct
                    ? .direct(target: address + (port.isEmpty ? "" : ":\(port)"))
                    : .relayed(by: via, target: relayHost)
                d.machines.append(Machine(name: machineName, route: route, state: .connected(version: "0.1.22")))
            }
            dismiss()
        }
    }
}
