# KalaSuite

Ten small, offline creative apps for Windows, macOS and Linux, written in Rust. Each one has an AI assistant that does the work inside the app, using a model on your own computer.

By [Kanak Prabhakar](https://kanakprabhakar.online).

## Download all ten

| Windows | macOS | Ubuntu, Debian, Mint | Fedora, Arch, others |
|---|---|---|---|
| [Setup.exe](https://github.com/Kanak234/KalaSuite/releases/latest/download/KalaSuite-Windows-Setup.exe) | [.dmg](https://github.com/Kanak234/KalaSuite/releases/latest/download/KalaSuite-macOS.dmg) | [.deb](https://github.com/Kanak234/KalaSuite/releases/latest/download/KalaSuite-Linux.deb) | [.tar.gz](https://github.com/Kanak234/KalaSuite/releases/latest/download/KalaSuite-Linux.tar.gz) |

Windows and macOS show a warning the first time, because the files are not signed with a paid certificate. The [release page](https://github.com/Kanak234/KalaSuite/releases/latest) says what to press.

![Rekha Vector with the AI Assistant panel open](docs/images/rekha-ai.png)

| App | What it does | Saves as |
|---|---|---|
| **Prakash Photo** | Light, colour, crop and rotate for photos, always exported at full size | JPG, PNG |
| **Rekha Vector** | Shapes, lines and text for logos and graphics | SVG |
| **Prastuti Slides** | Slides with a full-screen show | one HTML file |
| **Lekh Writer** | Quiet Markdown writing with find and replace | MD, TXT, HTML |
| **Naad Beats** | 16-step loops with tanpura, sitar and tabla style sounds | WAV |
| **Chitra Canvas** | Painting with layers, on a blank page or a photo | PNG |
| **Chala Flipbook** | Animation drawn frame by frame | GIF |
| **Roop Layout** | A4 posters, notices and newsletters | print-ready HTML |
| **Sthapati CAD** | 2D plans with grid snap and measurements | DXF |
| **Patra PDF** | Join, split, reorder, turn and watermark PDF pages | PDF |

![Chitra Canvas](docs/images/chitra.png)
![Patra PDF](docs/images/patra.png)

## The AI assistant

1. Install [Ollama](https://ollama.com) and get a model: `ollama pull llama3.2`
2. Open any app and press **AI Assistant**.
3. Write what you want, for example *"Make 5 slides on saving water"*.
4. Read the plan and press **Apply**. One **Undo** takes all of it back.

Any OpenAI-compatible server works too: choose **Other AI** and enter its address.

Two agents work on each request. The **Planner** writes a list of commands, and the **Checker** looks for mistakes in it. The AI can use only the commands an app offers. It cannot open files, run programs or save anything.

Your document's text goes only to the server address you entered, and only when you press **Ask**. There is no account, no tracking and no other network use.

## KalaKit: make your own app agent-ready

The assistant is a small kit in [`crates/kala-core/src/agent.rs`](crates/kala-core/src/agent.rs). An app joins by writing four functions:

```rust
impl AgentApp for MyApp {
    fn agent_spec(&self) -> &'static str { r#"{"do":"add","text":"..."}"# } // commands the AI may use
    fn agent_state(&self) -> String { self.items.join("\n") }               // what the AI can see
    fn agent_run(&mut self, c: &Value) -> Result<(), String> { /* do one command */ Ok(()) }
    fn agent_checkpoint(&mut self) { self.history.push(self.items.clone()); } // one Undo for the whole plan
}
```

## Build

You need [Rust](https://rustup.rs).

```
cargo run --release -p prakash    # or any other folder name in apps/
cargo test
```

`BUILD_STORE.bat` makes the Microsoft Store packages. It needs the Windows SDK.

## Known limits

- On Linux, Naad Beats needs one of `paplay`, `pw-play` or `aplay` to play sound.
- Hindi can be typed and exported, but some joined letters do not look right on screen, because the UI library does not shape them.
- Watermarks in Patra PDF use English letters only. PDFs with a password must be unlocked first.
- Patra PDF makes a new document from the pages, so bookmarks and fillable forms may not come along.
- Small models make more mistakes. Keep the second agent on, and read the plan.

## Licence and credit

Apache-2.0. The app ideas come from the open-source [Crafting Apps](https://github.com/storytold) by the ArtCraft team. KalaSuite is an independent project, not made or endorsed by them.
