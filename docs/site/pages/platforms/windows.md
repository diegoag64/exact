# Run an app on Windows

The Windows preview opens a compiled Contract plan in one resizable Win32 window. It uses the same engine as the other platforms and draws with Exact's CPU painter. Use `exact dev windows` to watch Contract edits or open a compiled plan with `exact-windows`.

## Install the tools

On Windows x64, install [Git](https://git-scm.com), [rustup](https://rustup.rs/), [Bun](https://bun.com/) and the [Visual Studio C++ build tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/). Include the Windows SDK. Follow [Install Exact](../start.md#install-exact) to build `exact` from source, then run `cargo fetch --locked` in the checkout. Keep the checkout so the CLI can build the preview runner offline.

## Preview edits

Start in the directory containing `app.contract`. If `app.ts` is present, even if it is empty, [use a dedicated Windows host](#build-an-app-with-its-own-windows-host).

```powershell
exact setup --check
exact dev windows --once
exact dev windows
```

Setup looks for the checkout and for `cargo.exe` and `rustc.exe` on `PATH`. It does not look for the C++ build tools or the Windows SDK. The first preview builds the runner and needs both. Use `--once` to compile and validate the plan without opening a window.

When an edit changes the plan and the runner accepts it, the window restarts with fresh state. If compilation or validation fails, the terminal shows the error and the current window stays open. When you restore the previous plan, the terminal confirms the preview is up to date and the window keeps its state. Close the window to stop watching.

## Build Hello from source

Use the CLI built from the same checkout on Windows x64 with MSVC and the Windows SDK. Start in the root of the checkout.

```powershell
cargo fetch --locked
cd apps/hello
exact build windows --plan --json
exact build windows
.\.exact\build\windows\Hello.exe
```

The plan checks the source and host. The build also checks that the executable can load its embedded plan. If that check fails, fix the reported error in `app.contract` and build again. The previous executable stays in place.

Copy just `Hello.exe` to try it elsewhere. This unsigned development build supports only Hello. Release builds and toolchains selected through `EXACT_TOOLCHAIN_ROOT` remain blocked.

## Run the app

To run a plan directly, install the compiler and runner from the checkout. Skip this step for `exact dev windows`, which builds its own runner with the same features.

```sh
cargo install --locked --path contract/cli
cargo install --locked --path host/windows --features directwrite,web-pictures,fields
```

`directwrite` draws text with Windows fonts, `web-pictures` loads data and pictures over HTTP and `fields` enables one text field. For data without pictures, substitute `reads` for `web-pictures`.

In the app's directory, compile `app.contract` to a plan for Windows and open it.

```sh
contract build app.contract --target windows -o app.plan
exact-windows app.plan
```

Use `exact-windows --check app.plan` to validate a compiled plan. Recompile it and reopen the window after each change. To open a route other than `/`, pass its path after the plan, as in `exact-windows app.plan /items/a`. Alt+Left returns to the previous route.

## What the preview runs

These limits apply to `exact dev windows` and the runner built above. For packaged images, files, sound, collections or TypeScript, [build an app with its own Windows host](#build-an-app-with-its-own-windows-host).

`exact-windows` checks the whole plan, including controls behind conditions and routes not yet opened, before it opens a window. It refuses a plan that uses something the preview lacks and shows the reason.

- **Runs:** views, text, scroll views, lists, buttons, checkboxes, routes and navigation history. An action can call `focus(id)`, `scrollIntoView(id)` and `preventDefault()`. Scrolling to a list row by key requires a host built with the `list-seek` feature. Without `directwrite`, text uses a bitmap font that lacks many symbols.
- **Data over HTTP:** a `source` or `resource` can load with `GET` over HTTPS, or over HTTP from `127.0.0.1` or `[::1]`. Requests with a body or custom headers, and paths relative to your own server, are refused.
- **Pictures over HTTP:** an `image` can show a PNG, JPEG or static WebP of up to 8 MiB and 4 megapixels, from the same kinds of address. A picture that fails to load leaves its space empty.
- **One text field:** declare a single `input` or `textarea` with an `aria-label`. It holds up to 4,096 UTF-16 code units, or fewer with `maxlength`. It can sit in a tab or behind an `if`, outside lists and scroll views. Its text survives a tab change when the state it is bound to does. Its cursor position and undo history start again.
- **Not yet:** a second text field, sliders, pictures packaged with the app, TypeScript functions, native modules, links with a `target`, resources such as `exactTime()` and `exactViewport()`, and every other host command, such as `copyText` and `openURL`.
- **Data:** the app keeps its state in memory. Closing the window discards it.

## Build an app with its own Windows host

These five apps build their own executables with the `exact-windows` crate. Each embeds its plan, enables the Cargo features it needs and supplies its own functions. To try Files, run these commands from the root of the clone on Windows.

```powershell
cargo build --release -p exact-windows --features files --bin exact-files
.\target\release\exact-files.exe
```

| Example | Feature | Binary | What it adds |
| --- | --- | --- | --- |
| Files | `files` | `exact-files` | A folder picker, a text filter, picture previews and `copyText` |
| Player | `player` | `exact-player` | WAV, MP3 and MP4 playback, sliders and Windows media controls |
| Sheet | `sheet` | `exact-sheet` | Text fields, TypeScript functions, saving a text file and a warning before closing unsaved work |
| Chat | `chat` | `exact-chat` | A text field, TypeScript functions and pictures inside the conversation |
| Local Chat | `local-chat` | `exact-local-chat` | HTTP requests to a model server on the same computer |

These examples draw text with DirectWrite. To build Sheet, Chat or Local Chat, follow the [Windows TypeScript build setup](https://github.com/expo/exact/blob/main/host/windows/README.md#calculate-a-table) for the pinned tools (`EXACT_TS_TOOLS_DIR`) and LLVM's `clang-cl` (`CC_x86_64_pc_windows_msvc=clang-cl`). In these examples HTTP reaches only `127.0.0.1`.

The [Windows notes](https://github.com/expo/exact/blob/main/host/windows/README.md) describe each feature, a separate forms runner with native text fields and how to write a host for your own app.

## Before you ship

Windows installers and signed releases are unavailable. DirectWrite text, text services, UI Automation, GPU composition and signed delivery are still being qualified. Direct3D 12 is [out of scope for the beta](index.md#not-in-the-beta).
