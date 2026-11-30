import SwiftUI

/// What a pretend pane shows: lines of markup, laid out for the pane's grid (columns, rows).
/// `{k|text}` colors `text` with key `k` (see `Markup.color`); `{_}` is the cursor, where typed
/// text goes.
struct Screen {
    let title: String
    let program: Program
    let lines: (_ cols: Int, _ rows: Int) -> [String]
}

enum Screens {
    static func rule(_ cols: Int, _ ch: Character = "─") -> String { String(repeating: ch, count: max(cols, 0)) }

    /// Claude Code's input box, `cols` wide, with the cursor in it.
    static func claudeBox(_ cols: Int, hint: String) -> [String] {
        let inner = max(cols - 2, 4)
        return [
            "{d|╭\(rule(inner))╮}",
            "{d|│} > {_}\(String(repeating: " ", count: max(inner - 4, 0))){d|│}",
            "{d|╰\(rule(inner))╯}",
            "  {d|\(hint)}",
        ]
    }

    static let all: [String: Screen] = [
        "review": Screen(title: "review", program: .codex) { cols, _ in
            [
                "{d|›} Review PR #92: the sidebar rows",
                "",
                "{g|•} Ran {b|git diff main...HEAD --stat}",
                "  {d|└} crates/app/src/view/sidebar.rs | 212 {g|+++++++}{r|----}",
                "    docs/sidebar.md               |  41 {g|++}{r|-}",
                "",
                "{g|•} The row keeps its 1 pt border, so nothing shifts when the",
                "  focus moves. Two notes before I approve:",
                "",
                "  1. {c|tree_line} draws the elbow 4 pt above the row; on a 2x",
                "     display that lands half a pixel off. Round it.",
                "  2. The PR chip truncates at 150 pt, but the tooltip still",
                "     says \"+1\".",
                "",
                "{y|Allow command?}",
                "",
                "  {b|$} gh pr review 92 --comment --body-file /tmp/review.md",
                "",
                "{w|›} {w|1. Yes, run it}",
                "  2. Yes, and don't ask again for {b|gh pr review}",
                "  3. No, and tell Codex what to do differently {d|(esc)}",
                "",
                "{d|Press enter to confirm or esc to cancel}{_}",
            ]
        },
        "port": Screen(title: "Port the agents sidebar", program: .claude) { cols, _ in
            [
                "{o|⏺} {w|Update}(crates/app/src/view/sidebar.rs)",
                "  {d|⎿}  Updated with {g|14 additions} and {r|3 removals}",
                "",
                "{o|⏺} {w|Bash}(cargo test -p herdr-frontend --test sidebar)",
                "  {d|⎿}  running 23 tests",
                "     test rows_keep_their_border ... {g|ok}",
                "     test fold_shows_the_count ... {g|ok}",
                "     test result: {g|ok}. 23 passed; 0 failed",
                "",
                "{o|⏺} The fold control now shows the folded count in its most",
                "  urgent sub-agent's color. Next: the tree lines under workers.",
                "",
                "{o|✳} {o|Wiring the tree lines…} {d|(2m 14s · ↑ 3.1k tokens · esc to interrupt)}",
                "",
            ] + claudeBox(cols, hint: "⏵⏵ accept edits on (shift+tab to cycle)")
        },
        "notes": Screen(title: "Meeting notes", program: .claude) { cols, _ in
            [
                "{o|⏺} Here's the summary of Thursday's planning call:",
                "",
                "  {w|Decisions}",
                "  • The iPad app ships before the iPhone layout.",
                "  • Machines connect directly or through another core.",
                "",
                "  {w|Follow-ups}",
                "  • Eli: review the iOS design doc.",
                "  • Check font licensing for the design build.",
                "",
            ] + claudeBox(cols, hint: "? for shortcuts")
        },
        "orch": Screen(title: "orchestrate", program: .pi) { cols, _ in
            [
                "{m|π} {w|orchestrate} {d|· ~/.dotfiles (main)}",
                "",
                "{d|you} Land HF-23: the sidebar rows and the fonts, one PR each.",
                "",
                "{m|pi}  Two workers are on it:",
                "    {c|sidebar rows}  PR #22 · CI running",
                "    {c|fonts}         done · waiting for review",
                "",
                "    I'll merge #22 once its checks pass and Eli approves.",
                "",
                "{d|\(rule(cols))}",
                "{m|›} {_}",
                "{d|\(rule(cols))}",
                "{d|~/.dotfiles · claude-opus-5-5 · 42% context}",
            ]
        },
        "rows": Screen(title: "sidebar rows", program: .pi) { cols, _ in
            [
                "{m|π} {w|sidebar rows} {d|· worker of orchestrate}",
                "",
                "{m|pi}  Pushed {c|a41f9e0}. Waiting for CI on PR #22…",
                "    {y|⠹} linux · test",
                "    {g|✓} macos · test",
                "",
                "{d|\(rule(cols))}",
                "{m|›} {_}",
                "{d|\(rule(cols))}",
            ]
        },
        "fonts": Screen(title: "fonts", program: .pi) { cols, _ in
            [
                "{m|pi}  Done. Operator Mono loads from the app's container,",
                "    and SF Mono is the default until one is picked.",
                "",
                "{d|\(rule(cols))}",
                "{m|›} {_}",
                "{d|\(rule(cols))}",
            ]
        },
        "prompt": Screen(title: "fish prompt tweaks", program: .pi) { cols, _ in
            [
                "{m|pi}  The prompt now shortens paths like {c|~/c/herdr-frontend}.",
                "",
                "{d|\(rule(cols))}",
                "{m|›} {_}",
                "{d|\(rule(cols))}",
            ]
        },
        "flaky": Screen(title: "fix flaky checkout test", program: .pi) { cols, _ in
            [
                "{m|pi}  Fixed: the checkout test waited on a timer instead of the",
                "    order event. It passed 200 runs in a row. PR #1901 is open.",
                "",
                "{d|\(rule(cols))}",
                "{m|›} {_}",
                "{d|\(rule(cols))}",
            ]
        },
        "api": Screen(title: "api migration", program: .codex) { cols, _ in
            [
                "{d|›} Move the orders table to the new schema",
                "",
                "{g|•} Ran {b|bin/migrate --dry-run}",
                "  {d|└} 14 statements, 0 destructive",
                "{g|•} Editing {c|db/migrations/0042_orders.sql}",
                "",
                "{y|⠼} Working {d|(1m 03s · esc to interrupt)}",
                "",
                "{d|›} {_}",
            ]
        },
        "nvim": Screen(title: "nvim", program: .nvim) { cols, rows in
            let code = [
                "{b|use} crate::world::World;", "", "{d|/// The peek: a live terminal in a dialog.}",
                "{b|pub struct} {c|Peek} {", "    {b|pub} address: {c|String},", "    {b|pub} from: {c|Option}<{c|String}>,", "}", "",
                "{b|impl} {c|Peek} {", "    {b|pub fn} {y|open}(world: &{c|World}, at: &{b|str}) -> {c|Option}<{b|Self}> {",
                "        {b|let} t = world.terminal(at)?;", "        {c|Some}({c|Peek} {", "            address: t.address.clone(),",
                "            from: t.parent.clone(),", "        })", "    }", "}",
            ]
            var out: [String] = []
            for i in 0..<max(rows - 1, 1) {
                let n = String(i + 1).leftPad(3)
                out.append("{d|\(n)} " + (i < code.count ? code[i] : "{d|~}"))
            }
            out.append("{S| NORMAL }{s| model/src/peek.rs  rust  12:9 \(String(repeating: " ", count: max(cols - 38, 0)))}")
            return out
        },
        "hf-shell": Screen(title: "fish", program: .shell) { _, _ in
            ["{d|# cargo watch is idle}", "{c|~/c/herdr-frontend} {m|main} {g|❯} {_}"]
        },
        "hf-fish": Screen(title: "fish", program: .shell) { _, _ in
            [
                "{c|~/c/herdr-frontend} {m|main} {g|❯} just test",
                "    {g|Finished} `test` profile in 4.12s",
                "     {g|Running} 412 tests",
                "test result: {g|ok}. 412 passed; 0 failed",
                "{c|~/c/herdr-frontend} {m|main} {g|❯} {_}",
            ]
        },
        "dot-fish": Screen(title: "fish", program: .shell) { _, _ in ["{c|~/.dotfiles} {m|main} {g|❯} {_}"] },
        "ffs-fish": Screen(title: "fish", program: .shell) { _, _ in ["{c|~/c/ffs-mono-repo} {m|fix-checkout} {g|❯} {_}"] },
        "api-fish": Screen(title: "fish", program: .shell) { _, _ in ["dev@devbox {c|~/src/api} {m|migrate} {g|❯} {_}"] },
    ]
}

extension String {
    func leftPad(_ n: Int) -> String {
        count >= n ? self : String(repeating: " ", count: n - count) + self
    }
}

/// Turns a markup line into styled text, cut to `cols` cells.
enum Markup {
    struct Cell {
        var text: String
        var color: Color
        var background: Color?
        var bold: Bool
    }

    static func color(_ key: Character) -> (Color, Color?, Bool) {
        let a = Arctic.ansi
        switch key {
        case "d": return (a[8], nil, false)
        case "r": return (a[1], nil, false)
        case "g": return (a[2], nil, false)
        case "y": return (a[3], nil, false)
        case "b": return (a[4], nil, false)
        case "m": return (a[5], nil, false)
        case "c": return (a[6], nil, false)
        case "w": return (a[15], nil, true)
        case "o": return (Color(hex: 0xD97757), nil, false)
        case "S": return (a[0], a[4], true)
        case "s": return (Arctic.foreground, Color(hex: 0x2A2D2E), false)
        default: return (Arctic.foreground, nil, false)
        }
    }

    /// Splits a line into runs; `input` is typed at the cursor, which is drawn after it.
    static func runs(_ line: String, input: String, cursor: Bool) -> [Cell] {
        var out: [Cell] = []
        var plain = ""
        var i = line.startIndex
        func flush() {
            if !plain.isEmpty { out.append(Cell(text: plain, color: Arctic.foreground, background: nil, bold: false)) }
            plain = ""
        }
        while i < line.endIndex {
            let c = line[i]
            if c == "{", let close = line[i...].firstIndex(of: "}") {
                let body = line[line.index(after: i)..<close]
                if body == "_" {
                    flush()
                    if !input.isEmpty { out.append(Cell(text: input, color: Arctic.foreground, background: nil, bold: false)) }
                    if cursor { out.append(Cell(text: " ", color: Arctic.canvas, background: Arctic.foreground, bold: false)) }
                    i = line.index(after: close)
                    continue
                }
                if let bar = body.firstIndex(of: "|"), body.distance(from: body.startIndex, to: bar) == 1 {
                    flush()
                    let (fg, bg, bold) = color(body.first!)
                    out.append(Cell(text: String(body[body.index(after: bar)...]), color: fg, background: bg, bold: bold))
                    i = line.index(after: close)
                    continue
                }
            }
            plain.append(c)
            i = line.index(after: i)
        }
        flush()
        return out
    }

    static func attributed(_ line: String, cols: Int, input: String, cursor: Bool, font: UIFont, bold: UIFont) -> AttributedString {
        var out = AttributedString()
        var used = 0
        for run in runs(line, input: input, cursor: cursor) {
            guard used < cols else { break }
            let text = String(run.text.prefix(cols - used))
            used += text.count
            var piece = AttributedString(text)
            piece.foregroundColor = run.color
            piece.uiKit.font = run.bold ? bold : font
            piece.font = Font(run.bold ? bold : font)
            if let bg = run.background { piece.backgroundColor = bg }
            out += piece
        }
        return out
    }
}
