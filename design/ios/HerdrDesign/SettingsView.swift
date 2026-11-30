import CoreText
import SwiftUI
import UniformTypeIdentifiers

/// Settings: a system form. The terminal's font and size, and this device's SSH key. The
/// design build adds a section to pick which states the screens show.
struct SettingsView: View {
    @Environment(Design.self) private var d
    @State private var copiedKey = false

    var body: some View {
        @Bindable var d = d
        Form {
            if d.machinesStyle == .popups {
                Section {
                    Button { d.popup = .machines } label: {
                        LabeledContent {
                            Text("\(d.machines.filter { $0.state.isConnected }.count) of \(d.machines.count) connected")
                        } label: {
                            Label("Machines", glyph: "server").foregroundStyle(.primary)
                        }
                    }
                    .accessibilityIdentifier("settings-machines")
                }
            }
            Section {
                NavigationLink {
                    FontList()
                } label: {
                    LabeledContent("Font", value: d.font.family)
                }
                .accessibilityIdentifier("font-row")
                Stepper(value: $d.fontSize, in: 8...32, step: 0.5) {
                    LabeledContent("Size", value: "\(d.fontSize.formatted(.number.precision(.fractionLength(0...1)))) pt")
                }
                .accessibilityIdentifier("font-size")
                FontPreview()
            } header: {
                Text("Terminal")
            } footer: {
                Text("Pinch a terminal to change the size there too.")
            }

            Section {
                LabeledContent("Type", value: "ED25519")
                LabeledContent("Fingerprint") {
                    Text(d.keyFingerprint).font(.system(.footnote, design: .monospaced)).textSelection(.enabled)
                }
                Button {
                    UIPasteboard.general.string = d.publicKey
                    copiedKey = true
                } label: {
                    Label(copiedKey ? "Copied" : "Copy Public Key", glyph: copiedKey ? "check" : "copy")
                }
                ShareLink(item: d.publicKey) { Label("Share Public Key", glyph: "share") }
            } header: {
                Text("This Device's SSH Key")
            } footer: {
                Text("Made on this device; the private key never leaves it. Machines you add directly need the public key in ~/.ssh/authorized_keys. Add Machine shows the command that puts it there.")
            }

            Section {
                LabeledContent("Version", value: "0.1 · design build")
            }

            Section {
                Picker("Show", selection: $d.scenario) {
                    ForEach(Scenario.allCases) { Text($0.title).tag($0) }
                }
                .accessibilityIdentifier("scenario")
                Picker("Machines", selection: $d.machinesStyle) {
                    ForEach(MachinesStyle.allCases) { Text($0.rawValue).tag($0) }
                }
                .accessibilityIdentifier("machines-style")
            } header: {
                Text("Design Build")
            } footer: {
                Text("Not part of the app. Picks the machine and connection states the screens show, and whether Machines and Add Machine are desktop popups (A) or native screens (B), so each can be looked at.")
            }
        }
        .navigationTitle("Settings")
        .columnTitleStyle()
    }
}

/// A few lines of terminal in the chosen font and size.
private struct FontPreview: View {
    @Environment(Design.self) private var d

    var body: some View {
        let font = Font(d.font.uiFont(size: d.fontSize))
        VStack(alignment: .leading, spacing: 2) {
            Text("~/c/herdr-frontend main ❯ just test").foregroundStyle(Arctic.foreground)
            Text("test result: ok. 412 passed; 0 failed").foregroundStyle(Arctic.ansi[2])
            Text("0O 1lI {} [] => != <= ~/ -- …").foregroundStyle(Arctic.dim)
        }
        .font(font)
        .lineLimit(1)
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Arctic.canvas, in: RoundedRectangle(cornerRadius: 8))
        .listRowInsets(EdgeInsets(top: 8, leading: 12, bottom: 8, trailing: 12))
        .accessibilityElement(children: .combine)
        .accessibilityLabel("Preview")
    }
}

/// The terminal font: fonts added from Files first, then the system's monospaced ones. A
/// system list with a checkmark on the chosen one; Add Font from Files opens the system's
/// document picker.
struct FontList: View {
    @Environment(Design.self) private var d
    @State private var importing = false
    @State private var importError: String?

    var body: some View {
        @Bindable var d = d
        List {
            if !d.importedFonts.isEmpty {
                Section("Added") {
                    ForEach(d.importedFonts) { row($0) }
                        .onDelete { idx in
                            let gone = idx.map { d.importedFonts[$0] }
                            d.importedFonts.remove(atOffsets: idx)
                            if gone.contains(d.font) { d.font = .sfMono }
                            removeFiles(of: Set(gone.map(\.family)))
                        }
                }
            }
            Section("System") {
                ForEach([TerminalFont.sfMono, .menlo, .courier]) { row($0) }
            }
            Section {
                Button {
                    importing = true
                } label: {
                    Label("Add Font from Files…", glyph: "file-plus")
                }
                .accessibilityIdentifier("add-font")
            } footer: {
                Text("Choose one or more .otf, .ttf or .ttc files, such as a family's regular, bold and italic. herdr keeps a copy; no font ships with the app.")
            }
            if let importError {
                Section { Text(importError).foregroundStyle(.red) }
            }
        }
        .navigationTitle("Font")
        .fileImporter(isPresented: $importing, allowedContentTypes: [.font], allowsMultipleSelection: true) { result in
            switch result {
            case .success(let urls):
                importFonts(urls)
            case .failure(let error):
                importError = error.localizedDescription
            }
        }
    }

    private func row(_ f: TerminalFont) -> some View {
        Button {
            d.font = f
        } label: {
            HStack {
                VStack(alignment: .leading, spacing: 3) {
                    Text(f.family).foregroundStyle(.primary)
                    Text("The quick brown fox · 0O 1lI {}")
                        .font(Font(f.uiFont(size: 14)))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                Spacer()
                if f == d.font {
                    Glyph("check", size: 18).foregroundStyle(Color.accentColor)
                        .accessibilityLabel("Selected")
                }
            }
        }
        .accessibilityIdentifier("font-\(f.family)")
    }

    /// Deletes a removed family's files, so it stays removed.
    private func removeFiles(of families: Set<String>) {
        let fm = FileManager.default
        let urls = (try? fm.contentsOfDirectory(at: TerminalFont.directory, includingPropertiesForKeys: nil)) ?? []
        for url in urls {
            let descs = (CTFontManagerCreateFontDescriptorsFromURL(url as CFURL) as? [CTFontDescriptor]) ?? []
            let names = descs.compactMap { CTFontDescriptorCopyAttribute($0, kCTFontFamilyNameAttribute) as? String }
            if names.contains(where: families.contains) {
                CTFontManagerUnregisterFontsForURL(url as CFURL, .process, nil)
                try? fm.removeItem(at: url)
            }
        }
    }

    /// Copies the picked files into the app's own storage, registers them for this process
    /// and lists each family once, with its regular face.
    private func importFonts(_ urls: [URL]) {
        let fm = FileManager.default
        let dir = TerminalFont.directory
        try? fm.createDirectory(at: dir, withIntermediateDirectories: true)
        var faces: [(family: String, ps: String, style: String)] = []
        for url in urls {
            let scoped = url.startAccessingSecurityScopedResource()
            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
            let dest = dir.appending(path: url.lastPathComponent)
            try? fm.removeItem(at: dest)
            do { try fm.copyItem(at: url, to: dest) } catch {
                importError = "Couldn't copy \(url.lastPathComponent): \(error.localizedDescription)"
                continue
            }
            CTFontManagerRegisterFontsForURL(dest as CFURL, .process, nil)
            let descs = (CTFontManagerCreateFontDescriptorsFromURL(dest as CFURL) as? [CTFontDescriptor]) ?? []
            for desc in descs {
                let family = CTFontDescriptorCopyAttribute(desc, kCTFontFamilyNameAttribute) as? String ?? ""
                let ps = CTFontDescriptorCopyAttribute(desc, kCTFontNameAttribute) as? String ?? ""
                let style = CTFontDescriptorCopyAttribute(desc, kCTFontStyleNameAttribute) as? String ?? ""
                faces.append((family, ps, style))
            }
        }
        for family in Set(faces.map(\.family)).sorted() {
            let mine = faces.filter { $0.family == family }
            let regular = TerminalFont.regularFace(mine.map { ($0.ps, $0.style) })
            let font = TerminalFont(id: "file-\(family)", family: family, postScript: regular.ps, styles: mine.count, imported: true)
            d.importedFonts.removeAll { $0.family == family }
            d.importedFonts.append(font)
            d.font = font
        }
    }
}
