"""Draw an app's own surface in a GTK window on X11 (LLP 1231.000 D11).

    surface_test.py exact            the example, its wheel, keys and messages, and its rest
    surface_test.py --pace exact     the pictures a second of 200 by 60 changing cells

`exact` is the CLI beside presenters that have the `script-http` and `surfaces` features. The surfaces draw with the
Vulkan device of the machine, and their builds need `spirv-val` of SPIRV-Tools 2025.1.
"""
import json
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import pyatspi as spi
from Xlib import X, display

from desktop_test import interaction, request_close, until

ROOT = Path(__file__).resolve().parents[4]
CONTRACT = """
component App:
  state said = "nothing"
  state failure = ""
  state step = 1

  action heard(text: string):
    said = text
  action failed(reason: string):
    failure = reason
  action ask:
    postMessage("draws", "probe")
  action end:
    postMessage("fail", "probe")
  action grow:
    step = step + 1

  view:
    main height="100%" padding=40 box-sizing="border-box" gap=8 display="flex" flex-direction="column":
      canvas surface=probe(step=step) message=heard error=failed width=WIDE height=HIGH aria-label="Cells"
      text `Said ${said}`
      text `Failed ${failure}`
      button "Ask" press=ask
      button "Grow" press=grow
      button "End" press=end
"""
SCRIPT = """import { fetch } from "exact:http"
export const grants = "net.fetch https://example.invalid"
export function hello(): string { return "Hello from app.ts" }
export async function status(): Promise<number> {
  return (await fetch("https://example.invalid/", { method: "POST" })).status
}
"""
SCRIPT_STATE = """
  resource greeting = hello() as shape string else empty()
  mutation reply as shape number
  action call:
    send reply = status()
"""
MANIFEST = """[workspace]
[package]
name = "probe-view"
version = "0.1.0"
edition = "2024"
[dependencies]
exact-gpu-cells = { path = "ROOT/gpu/cells" }
exact-gpu-surface = { path = "ROOT/gpu/surface" }
"""
PROBE = """
use exact_gpu_cells::{Cell, Grid, PIPELINES};
use exact_gpu_surface::*;
use std::time::Duration;

/// Says each wheel turn, key and message, writes text in cells and counts its draws.
pub struct Probe {
    step: f64,
    draws: u32,
    size: [u32; 2],
    first: Option<Duration>,
    grid: Grid,
    glyphs: Box<dyn Glyphs>,
}
impl Probe {
    const RUNS: bool = PACE;
}
impl Surface for Probe {
    const ARGS: &'static [Arg] = &[Arg::number("step")];
    const PIPELINES: &'static [Pipeline] = &PIPELINES;
    fn new(cx: &mut Cx) -> Result<Self, Refusal> {
        Ok(Self {
            step: 0.0,
            draws: 0,
            size: [0; 2],
            first: None,
            grid: Grid::new(COLUMNS, ROWS),
            glyphs: cx.glyphs(),
        })
    }
    fn device(&mut self, _gpu: &mut Gpu<'_>) -> Result<(), Refusal> {
        Ok(())
    }
    fn args(&mut self, args: &Args, cx: &mut Cx) -> Result<(), Refusal> {
        self.step = args.number("step")?;
        cx.describe(format!("Step {}", self.step));
        Ok(())
    }
    fn input(&mut self, input: Input<'_>, cx: &mut Cx) {
        let said = match input {
            Input::Wheel(w) => format!("wheel {} {}", w.delta[1] > 0.0, w.precise),
            Input::Key(key) => format!("{} {}", key.code, key.down),
            Input::Pointer(p) if p.phase == Phase::Down => {
                format!("press {:.0} {:.0} {}", p.at[0], p.at[1], p.button)
            }
            Input::Message("draws") => {
                let [width, height] = self.size;
                format!("draws {} step {} size {width} {height}", self.draws, self.step)
            }
            Input::Message(_) => panic!("told to end"),
            _ => return,
        };
        cx.send(said).unwrap();
    }
    fn draw(&mut self, view: &View, gpu: &mut Gpu<'_>) -> Result<Next, Refusal> {
        self.draws += 1;
        self.size = view.size;
        let first = *self.first.get_or_insert(view.time);
        for row in 0..ROWS {
            let cells: Vec<Cell> = (0..COLUMNS)
                .map(|column| {
                    let letter = if Self::RUNS { row + column + self.draws as usize } else { 7 };
                    let foreground = [255; 4];
                    Cell { glyph: 65 + letter as u32 % 26, foreground, ..Cell::default() }
                })
                .collect();
            self.grid.set(row, 0, &cells);
        }
        let next = self.grid.upload(view, gpu, &mut *self.glyphs)?;
        gpu.pass([0.0, 0.0, 1.0, 1.0], |pass| self.grid.paint(pass))?;
        if Self::RUNS && view.time - first < Duration::from_secs(5) {
            return Ok(Next::Frame);
        }
        Ok(next)
    }
}
"""


def built(cli, folder):
    """Builds the app in `folder` and answers its program."""
    report = subprocess.run([cli, "build", "linux", "--json"], cwd=folder, text=True,
                            stdout=subprocess.PIPE)
    answer = json.loads(report.stdout)
    assert report.returncode == 0, answer
    return answer["result"]["product_path"]


def probe(cli, folder, columns, rows, size, pace):
    folder = Path(folder)
    (folder / "src").mkdir()
    (folder / "app.contract").write_text(
        CONTRACT.replace("WIDE", str(size[0])).replace("HIGH", str(size[1])))
    (folder / "app.json").write_text(json.dumps({
        "app": {"id": "org.exact3.probe", "name": "Probe"},
        "host": {"linux": {}}, "surfaces": {"probe": "probe_view::Probe"}}))
    (folder / "Cargo.toml").write_text(MANIFEST.replace("ROOT", str(ROOT)))
    source = PROBE.replace("COLUMNS", str(columns)).replace("ROWS", str(rows))
    (folder / "src/lib.rs").write_text(source.replace("PACE", str(pace).lower()))
    return built(cli, folder)


class Shown:
    """An app in a window of this size, whose controls are named and whose pixels are read."""

    def __init__(self, program, title, size):
        self.app = subprocess.Popen([program])
        self.get, self.click, self.send = interaction(self.app)
        self.display = display.Display()
        search = ["xdotool", "search", "--sync", "--onlyvisible", "--name", f"^{title}$"]
        found = subprocess.run(search, text=True, stdout=subprocess.PIPE, timeout=30, check=True)
        self.window = found.stdout.split()[0]
        self.send("windowsize", "--sync", self.window, *size)
        self.send("windowfocus", "--sync", self.window)

    def __enter__(self):
        return self

    def __exit__(self, kind, *_):
        if kind is None:
            request_close(self.display, self.window)
            assert self.app.wait(10) == 0
        elif self.app.poll() is None:
            self.app.kill()
        self.display.close()

    def until(self, what, read, timeout=20):
        return until(self.app, what, read, timeout)

    def bounds(self, name):
        return self.get(name).queryComponent().getExtents(spi.WINDOW_COORDS)

    def says(self, start):
        """The text of the label that starts so."""
        def read(node):
            if node.name.startswith(start):
                return node.name
            for child in node:
                if child and (name := read(child)):
                    return name

        return read(spi.Registry.getDesktop(0))

    def pixel(self, x, y):
        root = self.display.screen().root
        blue, green, red = root.get_image(x, y, 1, 1, X.ZPixmap, 0xFFFFFF).data[:3]
        return red, green, blue


def near(colour, wanted):
    return all(abs(a - b) <= 2 for a, b in zip(colour, wanted))


GREEN, GREY = (40, 180, 90), (204, 204, 204)


def meter(cli):
    """The bar fills 0.4 of the canvas and not of the window, and then 0.75."""
    with tempfile.TemporaryDirectory() as folder:
        for file in ("app.contract", "app.json", "Cargo.toml", "src/lib.rs", "src/bar.wgsl"):
            made = Path(folder) / file
            made.parent.mkdir(exist_ok=True)
            made.write_text((ROOT / "apps/surface-meter" / file).read_text()
                            .replace("../..", str(ROOT))
                            .replace(f'workspace = "{ROOT}/game"\n', ""))
        with (Path(folder) / "Cargo.toml").open("a") as manifest:
            manifest.write("\n[workspace]\n")
        with Shown(built(cli, folder), "Meter", (700, 500)) as shown:
            def bar(level):
                x, y, w, h = shown.bounds("Input level")
                rows = [y + 2, y + h // 2, y + h - 3]
                edge = x + int(w * level)
                return w < 700 and h == 48 and all(
                    near(shown.pixel(x + 2, row), GREEN)
                    and near(shown.pixel(edge - 4, row), GREEN)
                    and near(shown.pixel(edge + 4, row), GREY)
                    and near(shown.pixel(x + w - 3, row), GREY)
                    for row in rows)

            shown.until("a bar of 0.4", lambda: bar(0.4))
            assert shown.get("Input level").description == "40 percent"
            shown.click(shown.get("High"))
            shown.until("a bar of 0.75", lambda: bar(0.75))
            shown.click(shown.get("Input level"))
            shown.get("Taps 1")
            shown.send("windowsize", "--sync", shown.window, 500, 460)
            shown.until("a narrower canvas", lambda: shown.bounds("Input level")[2] < 500)
            shown.until("a bar of 0.75 there", lambda: bar(0.75))
    print("Meter passed")


def heard(cli):
    with tempfile.TemporaryDirectory() as folder:
        program = probe(cli, folder, 20, 4, (300, 120), False)
        with Shown(program, "Probe", (560, 420)) as shown:
            shown.until("the canvas laid out",
                        lambda: tuple(shown.bounds("Cells"))[2:] == (300, 120))
            x, y, w, h = shown.bounds("Cells")
            shown.until("the clear colour under the cells",
                        lambda: near(shown.pixel(x + w - 3, y + h - 3), (0, 0, 255)))
            assert not near(shown.pixel(x + w + 3, y + 3), (0, 0, 255))
            # The 20 letters of a line end past here, unless their picture was made for the window
            # and scaled down to the canvas.
            line = range(x + 110, x + 200)
            shown.until("letters in their size", lambda: any(
                sum(shown.pixel(at, y + 8)) > 500 for at in line))
            shown.send("mousemove", x + 30, y + 20)
            shown.send("click", 5)
            shown.get("Said wheel true false")
            shown.send("click", 4)
            shown.get("Said wheel false false")
            shown.send("click", 1)
            shown.get("Said press 30 20 0")
            shown.send("keydown", "a")
            shown.get("Said KeyA true")
            shown.send("keyup", "a")
            shown.get("Said KeyA false")
            shown.click(shown.get("Grow"))
            shown.click(shown.get("Ask"))
            before = shown.until("the draws", lambda: shown.says("Said draws"))
            assert before.endswith("step 2 size 300 120"), before
            # The rest is what this measures, so nothing can end the wait sooner.
            time.sleep(10)
            shown.click(shown.get("Ask"))
            after = shown.until("the draws after the rest",
                                lambda: (now := shown.says("Said draws")) != before and now)
            drawn = int(after.split()[2]) - int(before.split()[2])
            # The question itself asks for a draw.
            assert drawn == 1, (before, after)
            shown.click(shown.get("End"))
            shown.get("Failed The surface panicked: told to end")
            shown.click(shown.get("Grow"))
        scripted(cli, Path(folder))
    print("Probe passed")


def scripted(cli, folder):
    """The same surface in an app whose `app.ts` can send requests, which another program shows."""
    (folder / "app.ts").write_text(SCRIPT)
    contract = (folder / "app.contract").read_text()
    contract = contract.replace("component App:\n", "component App:" + SCRIPT_STATE, 1)
    contract = contract.replace("text `Failed", "text greeting\n      text `Failed")
    (folder / "app.contract").write_text(contract)
    program = built(cli, folder)
    library = Path(program).with_name("surface.so")
    whole = library.read_bytes()
    library.write_bytes(whole + b"x")
    refused = subprocess.run([program, "--verify"], text=True, stderr=subprocess.PIPE)
    assert "of another build" in refused.stderr, refused
    library.write_bytes(whole)
    with Shown(program, "Probe", (560, 420)) as shown:
        shown.get("Hello from app.ts")
        shown.click(shown.get("Ask"))
        shown.until("the draws", lambda: shown.says("Said draws"))


def pace(cli):
    with tempfile.TemporaryDirectory() as folder:
        program = probe(cli, folder, 200, 60, (1600, 1020), True)
        with Shown(program, "Probe", (1700, 1300)) as shown:
            time.sleep(8)
            shown.click(shown.get("Ask"))
            told = shown.until("the draws", lambda: shown.says("Said draws"))
            print(f"{int(told.split()[2]) / 5:.1f} pictures a second")


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--pace":
        pace(str(Path(sys.argv[2]).resolve()))
    elif len(sys.argv) == 2:
        cli = str(Path(sys.argv[1]).resolve())
        meter(cli)
        heard(cli)
    else:
        sys.exit("usage: surface_test.py [--pace] exact")
