# How KalaSuite is built

## Goal
Simple creative tools for students and creators who have little internet, with an AI that acts and does not only chat.
Not a goal: replacing professional suites feature by feature.

## Parts
- `crates/kala-core`: theme, KP logo header, undo/redo, file dialogs, and KalaKit (`agent.rs`).
- `apps/*`: one binary each. An app holds one document struct; the screen, the export and the AI all use that struct.

## One AI request
Ask -> Planner (JSON commands) -> Checker (corrected list) -> the person presses Apply -> `agent_run` for each command.

## Decisions
| Decision | Why |
|---|---|
| Commands, not generated code | An app can check and limit every value. Nothing the model writes is ever executed. |
| The person presses Apply | A wrong plan costs one click, not a lost document. |
| Ollama first | Works offline and without a paid key. |
| Prakash calculates on a small preview | Sliders stay fast; the full photo is processed only on export. |
| C runtime inside the .exe | The apps start on PCs without the Visual C++ package. |

## When things go wrong
- No AI server: a clear message; the rest of the app works.
- Broken answer from a model: it is rejected, and the document is not changed.
- A bad command in a plan: that one is skipped and named; the others run.
- A damaged project file: an error message, never a crash.
