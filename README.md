# ANYBENTO

ANYBENTO is a lightweight, local-first desktop application for converting, manipulating and processing images, video, audio, PDFs and archives.

The architecture is Rust-first. There is no database, no backend server and no cloud dependency. The focus is on fast local processing, modularity and maintainability.

> **Status:** First version in progress. All 19 operations from the design references are implemented in the Rust crates and the React UI. The Tauri shell is written but has not been compiled on the development machine (see Development).

## Goals

- **Fast local processing.** All work happens on the user's machine.
- **Modularity.** Each processing capability is an independent crate behind a common interface.
- **Maintainability.** Clear boundaries between the UI, application logic, processing engines and external integrations.
- **Extensibility.** New tools can be registered without changing the UI code.

## Technology stack

### Frontend

| Component | Technology | Purpose |
| --- | --- | --- |
| UI | React + TypeScript | User interface |
| Build tool | Vite | Development server and bundling |
| Styling | Tailwind CSS | UI styling |
| Components | shadcn/ui | Reusable UI components |
| Icons | Lucide | Iconography |

### Backend (Rust)

| Component | Technology | Purpose |
| --- | --- | --- |
| Core language | Rust | Application logic and processing |
| Desktop framework | Tauri 2 | Native desktop application shell |
| Async runtime | Tokio | Asynchronous orchestration |
| Serialization | Serde | Data serialization |
| Error handling | thiserror + anyhow | Typed library errors and application errors |
| Logging | tracing | Application logging |
| Native dialogs | Tauri Dialog Plugin | Native file selection |

### Processing

| Domain | Technology |
| --- | --- |
| Images | image, libvips |
| Video | FFmpeg |
| Audio | FFmpeg, Symphonia |
| PDF | PDFium, lopdf |
| Archives | zip, tar, zstd |
| File type detection | infer |

### Testing

| Layer | Technology |
| --- | --- |
| Rust | `cargo test` (unit and integration tests) |
| Frontend | Vitest |
| End-to-end | Playwright (planned) |

## Architecture

### Execution model

```
             React Frontend
                   |
                   v
             Tauri Commands
                   |
                   v
             Rust Application
                   |
          +--------+--------+
          |                 |
      Tool Registry     Job Manager
          |                 |
          +--------+--------+
                   |
            Processing Queue
                   |
          +--------+--------+
          |        |        |
        Image    Video    Audio
        Worker   Worker   Worker
          |        |        |
          +--------+--------+
                   |
             File Manager
                   |
             Output Files
```

- **Tokio** handles orchestration.
- **Dedicated worker threads** run CPU-heavy operations.
- **Managed subprocesses** run FFmpeg.

### Key design decisions

- **Tauri commands** expose only application-level operations to the frontend.
- **Rust traits** standardize how individual tools execute.
- **Tokio channels** connect the job manager and workers.
- **Progress events** push real-time processing updates to React.
- **FFmpeg adapters** isolate FFmpeg integration from the rest of the codebase.
- **Temporary filesystem storage** holds intermediate processing files.
- **Tool registry** registers tools dynamically, so the UI is not hardcoded to each tool.

### Workspace layout

The project is a Cargo workspace with independent crates.

```
anybento/
│
├── apps/
│   └── desktop/
│       ├── src/              # React frontend
│       └── src-tauri/        # Tauri / Rust shell
│
├── crates/
│   ├── core/                 # Shared types and core logic
│   ├── tool-registry/        # Dynamic tool registration
│   ├── job-manager/          # Job lifecycle and queueing
│   ├── workflow-engine/      # Multi-step processing workflows
│   ├── file-manager/         # Input/output and temp file handling
│   ├── metadata/             # File metadata extraction
│   ├── cache/                # Local caching
│   │
│   ├── engines/
│   │   ├── image/
│   │   ├── video/
│   │   ├── audio/
│   │   ├── pdf/
│   │   ├── archive/
│   │   └── document/
│   │
│   └── integrations/
│       ├── ffmpeg/
│       ├── libvips/
│       └── pdfium/
│
├── assets/
├── tests/
└── Cargo.toml
```

## Configuration and state

- **Settings and preferences:** lightweight configuration files.
- **Job history:** kept in memory until persistent storage is introduced.
- **Persistent storage:** SQLite, added when history and settings require it.

## Prerequisites

Planned requirements for building the project (not yet verified):

- Rust (stable toolchain)
- Node.js and a package manager for the frontend
- Tauri 2 system dependencies for your platform
- FFmpeg, libvips and PDFium available to the build

## Development

Run these from the repository root unless noted.

```bash
cargo test                       # Rust crates: operation tests on real sample files
cd apps/desktop
npm install
npm test                         # Vitest: tile grouping and form logic
npm run build                    # type-check and build the React frontend
npm run tauri dev                # run the desktop app (needs the Tauri 2 system libraries)
```

Requirements:

- Rust stable, with rustfmt and clippy for linting.
- FFmpeg and ffprobe on `PATH` (or set `ANYBENTO_FFMPEG` and `ANYBENTO_FFPROBE`). The FFmpeg tests are skipped when they are missing.
- Optional: `vips` on `PATH` (or `ANYBENTO_VIPS`). Without it, image scaling uses the `image` crate.
- Tauri 2 system libraries for your platform (WebKitGTK and related packages on Linux). `cargo test` does not need them, because the Tauri shell is not a default workspace member.

## Testing

```bash
cargo test                       # all Rust tests
cargo test -p anybento-tool-registry   # the 19 operations, end to end
npm --prefix apps/desktop test   # frontend tests
```

## Roadmap

1. Build and run the Tauri desktop shell on a machine with the Tauri 2 system libraries.
2. Add a job-manager test suite (cancellation and event order).
3. Introduce SQLite for persistent job history and settings, when needed.