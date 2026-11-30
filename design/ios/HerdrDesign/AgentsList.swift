import SwiftUI

/// The Agents list, drawn as the desktop sidebar draws it (`crates/app/src/view/sidebar.rs`):
/// the same sections, rows, marks, edges, chips and jump labels, at the same sizes, in the
/// terminal's font as the desktop's panels use Eli's `ui_font`. It sits in a system `List`, so
/// scrolling, swipe actions, context menus and VoiceOver are the system's.
struct AgentsList: View {
    @Environment(Design.self) private var d

    var body: some View {
        List {
            ForEach(Fixtures.rows(d)) { row in
                rowView(row)
                    .listRowInsets(EdgeInsets(top: 0, leading: 8, bottom: 0, trailing: 8))
                    .listRowBackground(Arctic.canvas)
                    .listRowSeparator(.hidden)
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(Arctic.canvas)
        .environment(\.defaultMinListRowHeight, 1)
    }

    @ViewBuilder
    private func rowView(_ row: Row) -> some View {
        switch row {
        case .header(let label, let status, let count):
            HeaderRow(label: label, status: status, count: count, first: isFirst(row))
        case .agent(let agent, let label, let branch):
            AgentRow(agent: agent, label: label, branch: branch)
                .contentShape(Rectangle())
                .onTapGesture { d.open(agent: agent.id) }
                .swipeActions(edge: .leading, allowsFullSwipe: true) {
                    Button { } label: { Label(agent.pinned ? "Unpin" : "Pin", glyph: "pin") }
                        .tint(Color(.systemOrange))
                    if agent.unseen || agent.status == .done {
                        Button { } label: { Label("Mark as Read", glyph: "check-check") }
                            .tint(.accentColor)
                    }
                }
                .swipeActions(edge: .trailing) {
                    Button { } label: { Text("Esc") }
                        .tint(Color(.systemGray))
                }
                .contextMenu {
                    Button { d.open(agent: agent.id) } label: { Label("Open", glyph: "terminal") }
                    Button { } label: { Label(agent.pinned ? "Unpin" : "Pin", glyph: "pin") }
                    Button { } label: { Label("Mark as Read", glyph: "check-check") }
                    Button { } label: { Label("Send Esc", glyph: "x") }
                }
                .accessibilityIdentifier("agent-\(agent.id)")
        case .sub(let sub, _):
            SubRow(sub: sub)
        }
    }

    private func isFirst(_ row: Row) -> Bool {
        Fixtures.rows(d).first?.id == row.id
    }
}

/// The list's text, in the terminal's font as the desktop's panels use `ui_font`.
private struct ListFont {
    let d: Design
    func callAsFunction(_ size: CGFloat, _ weight: UIFont.Weight = .regular) -> Font {
        let base = d.font.uiFont(size: size, bold: weight >= .semibold)
        return Font(base)
    }
}

private struct HeaderRow: View {
    @Environment(Design.self) private var d
    let label: String
    let status: Status?
    let count: Int?
    let first: Bool

    var body: some View {
        let font = ListFont(d: d)(11, .medium)
        HStack(spacing: 6) {
            Text(label).foregroundStyle(status.map(Arctic.tone) ?? Arctic.dim)
            if let count { Text("\(count)").foregroundStyle(Arctic.dim) }
            Spacer()
        }
        .font(font)
        .padding(.horizontal, 8)
        .padding(.top, first ? 4 : 12)
        .padding(.bottom, 4)
        .accessibilityAddTraits(.isHeader)
    }
}

/// A status mark: a spinner, "Needs you" (or a compact "!"), a done dot, an idle ring.
struct Mark: View {
    let status: Status
    var compact = true

    var body: some View {
        switch status {
        case .working:
            Spinner(size: 12).padding(.horizontal, 1)
        case .blocked:
            Text("!")
                .font(.system(size: 10.5, weight: .bold))
                .foregroundStyle(Arctic.blocked)
                .frame(width: 14, height: 14)
                .background(Arctic.blocked.opacity(0x26 / 255), in: RoundedRectangle(cornerRadius: 4))
        case .done:
            Circle().fill(Arctic.done).frame(width: 7, height: 7).padding(.horizontal, 3)
        case .idle:
            Circle().strokeBorder(Arctic.dim, lineWidth: 1.5).frame(width: 7, height: 7).padding(.horizontal, 3)
        }
    }
}

/// The working ring: one turn every 900 ms, in 12 steps (`view::spinner`). The only motion in
/// the app.
struct Spinner: View {
    var size: CGFloat = 12
    var color: Color = Arctic.working

    var body: some View {
        TimelineView(.periodic(from: .now, by: 0.075)) { context in
            let step = Int(context.date.timeIntervalSinceReferenceDate / 0.075) % 12
            Circle()
                .trim(from: 0, to: 0.72)
                .stroke(color, style: StrokeStyle(lineWidth: 1.6, lineCap: .round))
                .rotationEffect(.degrees(Double(step) * 30))
                .frame(width: size - 2, height: size - 2)
                .frame(width: size, height: size)
        }
        .accessibilityLabel("Working")
    }
}

struct ProgramIcon: View {
    let program: Program
    var size: CGFloat = 16

    var body: some View {
        if let tint = program.tint {
            Image(program.asset).resizable().renderingMode(.template).foregroundStyle(tint)
                .frame(width: size, height: size)
        } else {
            Image(program.asset).resizable().renderingMode(.original).frame(width: size, height: size)
        }
    }
}

private struct Chip<Content: View>: View {
    @ViewBuilder let content: Content
    var body: some View {
        HStack(spacing: 4) { content }
            .padding(.horizontal, 5)
            .frame(height: 17)
            .background(Arctic.chip, in: RoundedRectangle(cornerRadius: 4))
    }
}

/// A worker's tree line: an elbow to its first line, going on for all but the last.
private struct TreeLine: Shape {
    let goesOn: Bool
    func path(in r: CGRect) -> Path {
        var p = Path()
        p.move(to: CGPoint(x: r.minX, y: r.minY - 4))
        p.addLine(to: CGPoint(x: r.minX, y: 14 - 6))
        p.addQuadCurve(to: CGPoint(x: r.minX + 6, y: 14), control: CGPoint(x: r.minX, y: 14))
        p.addLine(to: CGPoint(x: r.maxX, y: 14))
        if goesOn {
            p.move(to: CGPoint(x: r.minX, y: 8))
            p.addLine(to: CGPoint(x: r.minX, y: r.maxY + 4))
        }
        return p
    }
}

private struct AgentRow: View {
    @Environment(Design.self) private var d
    let agent: Agent
    let label: String
    let branch: Row.Branch?

    var body: some View {
        let f = ListFont(d: d)
        let live = agent.status != .idle
        let own = live ? Arctic.tone(agent.status) : nil
        let quiet = Arctic.dim.opacity(0xD9 / 255)
        let focused = d.shownTab != nil && d.focusedPane == agent.id
        let space = d.space(agent.space)

        HStack(alignment: .top, spacing: 0) {
            if let branch {
                TreeLine(goesOn: branch == .middle)
                    .stroke(Arctic.dim, lineWidth: 1.5)
                    .frame(width: 9)
                    .padding(.leading, 8)
                    .padding(.trailing, 4)
            }
            VStack(spacing: 0) {
                HStack(spacing: 9) {
                    ProgramIcon(program: agent.program)
                    Text(agent.title)
                        .font(f(14.5))
                        .foregroundStyle(live || focused ? Arctic.liveTitle : Arctic.foreground.opacity(0xE6 / 255))
                        .lineLimit(1)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    if !agent.subs.isEmpty {
                        Glyph("chevron-down", size: 11).foregroundStyle(Arctic.dim)
                    }
                    Mark(status: agent.status)
                    Text(label)
                        .font(f(12, d.jumping ? .semibold : .regular))
                        .foregroundStyle(d.jumping ? Arctic.working : Arctic.dim.opacity(0xB3 / 255))
                        .frame(width: 11, alignment: .trailing)
                }
                .frame(height: 22)
                HStack(spacing: 6) {
                    HStack(spacing: 0) {
                        if branch == nil, let space {
                            Text(space.name).foregroundStyle(space.color)
                        }
                        if let ticket = agent.ticket {
                            Text(branch == nil ? " · \(ticket)" : ticket).foregroundStyle(Arctic.dim)
                        }
                    }
                    .font(f(12.5))
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    if agent.workers > 0 {
                        Chip { Text("\(agent.workers) workers").font(f(11.5)).foregroundStyle(Arctic.foreground.opacity(0xC0 / 255)) }
                    }
                    if let pr = agent.pr {
                        Chip {
                            Glyph("git-pull-request", size: 11).foregroundStyle(Arctic.foreground.opacity(0xB3 / 255))
                            Text(pr).font(f(11.5)).foregroundStyle(Arctic.foreground.opacity(0xB3 / 255))
                            if agent.morePRs > 0 { Text("+\(agent.morePRs)").font(f(11.5)).foregroundStyle(Arctic.dim) }
                        }
                    }
                    if let machine = agent.machine {
                        Text(machine).font(f(11.5)).foregroundStyle(quiet)
                    }
                    Text(agent.ago).font(f(12.5)).foregroundStyle(own ?? quiet)
                }
                .frame(height: 19)
            }
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 5)
        .background {
            if focused {
                RoundedRectangle(cornerRadius: 8).fill(Arctic.working.opacity(0x12 / 255))
                    .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Arctic.working.opacity(0x73 / 255), lineWidth: 1))
            }
        }
        .overlay(alignment: .leading) {
            if let edge = agent.edge, branch == nil {
                RoundedRectangle(cornerRadius: 2).fill(Arctic.tone(edge)).frame(width: 2.5).padding(.vertical, 8)
            }
        }
        .padding(.vertical, 1)
    }
}

private struct SubRow: View {
    @Environment(Design.self) private var d
    let sub: Sub

    var body: some View {
        HStack(spacing: 0) {
            Path { p in
                p.move(to: CGPoint(x: 0, y: -4))
                p.addLine(to: CGPoint(x: 0, y: 7))
                p.addQuadCurve(to: CGPoint(x: 6, y: 13), control: CGPoint(x: 0, y: 13))
                p.addLine(to: CGPoint(x: 9, y: 13))
            }
            .stroke(Color(hex: 0xA9A9A9), lineWidth: 1.5)
            .frame(width: 9, height: 26)
            .padding(.trailing, 4)
            ProgramIcon(program: sub.program, size: 14).padding(.trailing, 8)
            Text(sub.title)
                .font(ListFont(d: d)(12.5))
                .foregroundStyle(Arctic.dim)
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
            Mark(status: sub.status)
        }
        .padding(.leading, 47 + CGFloat(sub.depth) * 13)
        .padding(.trailing, 8 + 11 + 9)
        .frame(height: 26)
    }
}
