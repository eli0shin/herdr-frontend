//! The streams `just latency --idle <seconds> --stream <name>` measures the GPU under
//! (`docs/latency.md` "While streaming"): programs that print until they're interrupted, so a
//! phase lasts as long as it's measured. Three are the floods ([`FLOODS`](crate::FLOODS)) made
//! endless; two print at a person's pace, as an agent and a build do.

use std::path::Path;

/// The streams, in the order they run.
pub const STREAMS: [&str; 5] = ["yes", "cat", "tui", "agent", "cargo"];

/// What's typed into the shell to run `name` until Ctrl-C, with the files it needs written under
/// `dir`.
pub fn command(name: &str, dir: &Path) -> Result<String, String> {
    let write = |file: &str, body: &[u8]| -> Result<String, String> {
        let path = dir.join(file);
        std::fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(format!("'{}'", path.display()))
    };
    Ok(match name {
        // One line over and over, as fast as the pipe goes.
        "yes" => "yes 0123456789abcdefghijklmnopqrstuvwxyz".to_owned(),
        // The `cat` flood's numbered, colored lines, read over and over.
        "cat" => {
            let file = write("stream.txt", &crate::numbered_lines())?;
            format!("while :; do cat {file}; done")
        }
        // The `tui` flood's repaints, until interrupted.
        "tui" => format!(
            "perl {} 100000",
            write("repaint.pl", crate::REPAINT.as_bytes())?
        ),
        "agent" => format!("perl {}", write("agent.pl", AGENT.as_bytes())?),
        "cargo" => format!("perl {}", write("cargo.pl", CARGO.as_bytes())?),
        other => {
            return Err(format!(
                "no stream {other:?} (streams: {})",
                STREAMS.join(", ")
            ));
        }
    })
}

/// An agent answering, as Pi and Claude Code draw it: prose streamed a couple of words every
/// 30 ms (about 65 words a second), under it a status block of three lines whose spinner turns
/// every 80 ms. Each update repaints the partial line and the block inside synchronized output
/// (mode 2026); a finished line stays above, so the screen scrolls a line at a time.
const AGENT: &str = r#"$| = 1;
use Time::HiRes qw(time sleep);
my ($rows, $cols) = split ' ', `stty size`;
my $run = 1;
$SIG{INT} = sub { $run = 0 };
my @words = split ' ', "The renderer keeps a glyph atlas per face and draws each cell as an \
instance: the background in one pass, then the text, sampled from the atlas at whole pixels. \
A frame redraws only the rows that changed, and \e[1mthe cursor\e[0m is one more instance on \
top. Scrolling moves the rows already drawn and adds the new one at the bottom, so a busy \
program costs a row a line, not the whole screen. \e[36mcrates/app/src/view/terminal/rows.rs\e[0m \
builds each row once and hands back the same row while it doesn't change.";
my @spin = map { chr } (0x280B, 0x2819, 0x2839, 0x2838, 0x283C, 0x2834, 0x2826, 0x2827, 0x2807, 0x280F);
binmode STDOUT, ':utf8';
my $width = $cols - 4;
my ($line, $len, $w, $start, $spun) = ('', 0, 0, time, 0);
sub block {
    my $s = $spin[int((time - $start) / 0.08) % @spin];
    my $secs = int(time - $start);
    return "\e[2m" . ("\x{2500}" x $cols) . "\e[0m\n"
        . "\e[36m$s\e[0m Working ($secs s, esc to interrupt)\n"
        . "\e[2m~/code/herdr-frontend  claude-opus  42.1k tokens\e[0m";
}
print "\e[?25l\n" . block();
while ($run) {
    my $done = '';
    for (1 .. 2) {
        my $word = $words[$w++ % @words];
        (my $plain = $word) =~ s/\e\[[0-9;]*m//g;
        if ($len + length($plain) + 1 > $width) {
            $done .= "$line\n";
            ($line, $len) = ('', 0);
        }
        $line .= "$word ";
        $len += length($plain) + 1;
    }
    print "\e[?2026h\e[3A\r\e[J$done$line\n" . block() . "\e[?2026l";
    sleep 0.03;
}
print "\e[0m\e[?25h\n";
"#;

/// `cargo build` of a big workspace: a `Compiling` line every 30 to 200 ms (about nine a
/// second), each with the progress bar under it drawn again, as Cargo does.
const CARGO: &str = r#"$| = 1;
use Time::HiRes qw(sleep);
my ($rows, $cols) = split ' ', `stty size`;
my $run = 1;
$SIG{INT} = sub { $run = 0 };
srand(7);
my @parts = qw(serde tokio rune wgpu naga objc2 core text font image png zip async http hyper
    tower tracing regex syn quote proc macro util sys bindgen libc mio bytes futures);
my $total = 412;
my ($done, $n) = (0, 0);
while ($run) {
    my $name = $parts[rand @parts] . '-' . $parts[rand @parts];
    my $version = sprintf("v%d.%d.%d", rand 3, rand 40, rand 20);
    $done = ($done + 1) % $total;
    my $bar = 40;
    my $fill = int($bar * $done / $total);
    my $active = join(', ', map { $parts[rand @parts] } 1 .. 3);
    my $progress = sprintf("\e[1;36m    Building\e[0m [%s>%s] %d/%d: %s",
        '=' x $fill, ' ' x ($bar - $fill), $done, $total, $active);
    print "\r\e[K\e[1;32m   Compiling\e[0m $name $version\n" . substr($progress, 0, $cols + 20);
    sleep 0.03 + rand 0.17;
}
print "\r\e[K\n";
"#;
