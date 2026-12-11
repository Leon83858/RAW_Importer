# RAW Importer

<p align="center">
  <img src="src-tauri/icons/icon.png" width="120" alt="RAW Importer app icon">
</p>

<p align="center">
  **A safe, reliable and cross-platform desktop application for importing and organising RAW photos and image files.**
</p>

RAW Importer copies photos from camera cards, external drives and local folders into a clean, date-based directory structure. It provides a configurable import workflow with preview, duplicate detection, file verification and import history.

**Your original files are never modified or deleted.**

---

## Contents

- [Features](#features)
- [How It Works](#how-it-works)
- [Application Architecture](#application-architecture)
- [Supported File Formats](#supported-file-formats)
- [Installation](#installation)
- [First Import](#first-import)
- [Import Safety](#import-safety)
- [Development](#development)
- [Technology Stack](#technology-stack)
- [Supported Platforms](#supported-platforms)
- [License](#license)

---

## Features

### File Organisation

- Organise files automatically by year, month and day.
- Use EXIF capture dates or filesystem modification dates.
- Optionally preserve source subfolders.
- Organise files into separate folders by file type.
- Configure custom file extensions.

### Import Management

- Scan source folders recursively.
- Preview files and destination paths before importing.
- Detect filename conflicts and handle them by skipping or renaming.
- Optionally detect identical file contents using SHA-256.
- Pause, resume and cancel imports.
- Configure import performance and parallel processing.

### Safety & Reliability

- Original source files are never modified or deleted.
- Copy files through temporary destination files.
- Verify copied file sizes.
- Optionally verify file contents using SHA-256.
- Avoid overwriting existing destination files.
- Preserve file modification timestamps.
- Maintain import history and a recovery journal.

### User Experience

- Modern desktop interface.
- English, German, French, Dutch and Belgian Dutch.
- Light, dark and system appearance.
- Optional audio feedback for import results.
- Manual update checks and optional startup update checks.
- No automatic downloading or installation of updates.

---

## How It Works

RAW Importer follows a structured, preview-first workflow. Source files are scanned and destination paths are prepared before the actual import begins.

### Main Program Flow

The following flowchart illustrates the normal import process using conventional program flowchart symbols:

- **Terminator (oval):** Start and end.
- **Input/Output (parallelogram):** User input and displayed results.
- **Process (rectangle):** Processing operations.
- **Decision (diamond):** Conditional branches with explicit outcomes.
- **Arrows:** Direction of execution.

```mermaid
flowchart TD
    START([Start])
    SOURCE[/Select source directory/]
    DEST[/Select destination directory/]
    OPTIONS[Configure import settings]

    SOURCE_VALID{Is the source directory valid?}
    DEST_VALID{Is the destination directory valid?}

    SCAN[Scan source directory recursively]
    FILES_FOUND{Were supported files found?}

    METADATA[Read file metadata]
    PLAN[Calculate destination paths]
    PREVIEW[/Display import preview/]
    CONFIRM{Confirm import?}

    PREPARE[Prepare import session]
    IMPORT[Execute file import]
    FINALIZE[Finalize import session]
    HISTORY[Save import history and journal]

    RESULTS[/Display import results/]
    END([End])

    START --> SOURCE
    SOURCE --> SOURCE_VALID

    SOURCE_VALID -->|No| SOURCE
    SOURCE_VALID -->|Yes| DEST

    DEST --> DEST_VALID
    DEST_VALID -->|No| DEST
    DEST_VALID -->|Yes| OPTIONS

    OPTIONS --> SCAN
    SCAN --> FILES_FOUND

    FILES_FOUND -->|No| RESULTS
    FILES_FOUND -->|Yes| METADATA

    METADATA --> PLAN
    PLAN --> PREVIEW
    PREVIEW --> CONFIRM

    CONFIRM -->|No| OPTIONS
    CONFIRM -->|Yes| PREPARE

    PREPARE --> IMPORT
    IMPORT --> FINALIZE
    FINALIZE --> HISTORY
    HISTORY --> RESULTS
    RESULTS --> END
```

### 1. Source Scanning

The scanner recursively examines the selected source directory.

It identifies supported file formats and collects relevant information, including:

- File name and path
- File size
- Modification timestamp
- Available creation and capture date information

Unsupported files and inaccessible entries are handled separately.

### 2. Metadata Processing

RAW Importer determines the date used for folder organisation.

Depending on the selected settings, it can use:

- EXIF capture date
- Filesystem modification date

If the preferred date is unavailable, the configured fallback policy is applied.

### 3. Destination Planning

For each file, RAW Importer calculates the destination path.

Example:

```text
Photos/
├── 2026/
│   ├── 12/
│   │   ├── 09/
│   │   │   ├── DSC00001.ARW
│   │   │   └── DSC00002.ARW
│   │   └── 10/
│   │       └── DSC00003.ARW
│   └── 11/
│       └── 30/
│           └── DSC00004.ARW
```

Optional source subfolders and file-type folders can be included in the destination structure.

### 4. Duplicate Detection

Conflicts are checked as part of import planning and file processing.

RAW Importer supports:

- Filename-based conflict detection
- Configurable skip or rename behaviour
- Optional content-based duplicate detection using SHA-256

### 5. Safe File Copying

Files are copied individually using a temporary destination file.

The process includes:

1. Open the source file in read-only mode.
2. Create a temporary destination file.
3. Copy the file in chunks.
4. Verify the copied file size.
5. Optionally calculate and verify SHA-256.
6. Finalize the destination file without overwriting an existing file.
7. Clean up temporary files when necessary.

### 6. Finalization

After the transfer, RAW Importer finalizes the import session and saves the corresponding history and journal information.

The application reports the final result, including successful imports, skipped files and errors.

---

## Application Architecture

RAW Importer uses a layered architecture that separates the user interface, desktop integration and core import logic.

```mermaid
flowchart LR
    USER[User]

    subgraph FRONTEND["Frontend - React / TypeScript"]
        UI[User Interface]
        SETTINGS[Settings]
        PREVIEW[Import Preview]
        PROGRESS[Progress and Results]

        UI --> SETTINGS
        UI --> PREVIEW
        UI --> PROGRESS
    end

    subgraph BACKEND["Desktop Backend - Tauri 2"]
        COMMANDS[IPC Commands]
        HANDLER[Command Handler]
        EVENTS[Event System]

        COMMANDS --> HANDLER
        HANDLER --> EVENTS
    end

    subgraph CORE["Core Engine - Rust"]
        SESSION[Session Manager]
        STATE[State Machine]
        SCANNER[File Scanner]
        METADATA[Metadata Processor]
        DESTINATION[Destination Planner]
        DUPLICATES[Duplicate Detection]
        ENGINE[Import Engine]
        HISTORY[History and Recovery Journal]

        SESSION --> STATE
        SESSION --> SCANNER
        SCANNER --> METADATA
        METADATA --> DESTINATION
        DESTINATION --> DUPLICATES
        DUPLICATES --> ENGINE
        ENGINE --> HISTORY
    end

    STORAGE[(Local Files and Storage)]

    USER <--> UI
    UI <--> COMMANDS
    EVENTS --> UI
    HANDLER <--> SESSION
    ENGINE <--> STORAGE
    HISTORY <--> STORAGE
```

### Main Components

| Component | Responsibility |
|---|---|
| Frontend | User interface, settings, preview and progress |
| Tauri Backend | Native desktop integration and IPC communication |
| Session Manager | Controls import sessions and lifecycle |
| State Machine | Ensures valid import state transitions |
| File Scanner | Finds and collects supported source files |
| Metadata Processor | Extracts capture dates and filesystem metadata |
| Destination Planner | Calculates destination directory structures |
| Duplicate Detection | Detects filename and content conflicts |
| Import Engine | Coordinates file copying and verification |
| History & Journal | Stores import history and recovery information |

### Import State Machine

The import process is managed through explicit states.

```mermaid
stateDiagram-v2
    [*] --> Idle

    Idle --> Scanning
    Scanning --> ScanCompleted
    ScanCompleted --> PreviewReady

    PreviewReady --> PreparingImport
    PreparingImport --> Importing

    Importing --> Pausing
    Pausing --> Paused
    Paused --> Importing

    Importing --> Finalizing
    Finalizing --> Completed
    Finalizing --> CompletedWithErrors

    Importing --> Cancelling
    Cancelling --> Cancelled

    Scanning --> Failed
    Importing --> Failed
    Finalizing --> Failed
```

Progress and state changes are communicated between the Rust backend and the frontend through Tauri events.

---

## Supported File Formats

The built-in file extension registry includes:

| Category | Extensions |
|---|---|
| Sony RAW | `.ARW` |
| Canon RAW | `.CR2`, `.CR3` |
| Nikon RAW | `.NEF` |
| Fujifilm RAW | `.RAF` |
| OM System / Olympus RAW | `.ORF` |
| Panasonic RAW | `.RW2` |
| Adobe RAW | `.DNG` |
| Standard Images | `.JPG`, `.JPEG`, `.PNG` |
| Other Images | `.TIFF`, `.TIF`, `.HEIC`, `.HEIF` |

Additional file extensions can be configured manually.

---

## Installation

Choose the instructions for your operating system.

All downloads are available on the [latest GitHub release page](https://github.com/Leon83858/RAW_Importer/releases/latest).

### macOS 11 or later - Apple Silicon

**Install using Homebrew**

```sh
brew tap Leon83858/homebrew-raw-importer
brew trust --cask leon83858/raw-importer/raw-importer
brew install --cask raw-importer
```

The Homebrew cask points to the newest release and is updated automatically shortly after each release.

To update:

```sh
brew update && brew upgrade --cask raw-importer
```

**Manual installation**

1. Download `RAW.Importer_<version>_Mac.dmg` from the [latest release page](https://github.com/Leon83858/RAW_Importer/releases/latest).
2. Open the DMG file.
3. Drag **RAW Importer** into your Applications folder.

**First launch**

The application is currently unsigned and not notarized. macOS may therefore block the first launch.

If you trust the downloaded application:

1. Try opening RAW Importer from Applications.
2. Open **System Settings → Privacy & Security**.
3. Check whether **Open Anyway** is available.

If macOS still blocks the application, you can remove the quarantine attribute from this application bundle:

```sh
sudo xattr -rd com.apple.quarantine "/Applications/RAW Importer.app"
```

Only run this command for an application you trust. It bypasses Gatekeeper's quarantine check for RAW Importer.

### Windows 10/11 - x64

1. Download `RAW.Importer_<version>_windows_x64-setup.exe`.
2. Run the installer.
3. Follow the installation instructions.

The installer installs the application for your user account and does not require administrator access.

If Windows SmartScreen appears, select **More info → Run anyway** only if you trust the downloaded file.

### Debian / Ubuntu - x86_64

Download the latest package and its checksum, then verify and install it:

```sh
VER=$(curl -fsSL https://api.github.com/repos/Leon83858/RAW_Importer/releases/latest | sed -n 's/.*"tag_name": *"v\([^"]*\)".*/\1/p')
BASE="https://github.com/Leon83858/RAW_Importer/releases/download/v$VER"

curl -fLO "$BASE/raw-importer_${VER}_amd64.deb"
curl -fLO "$BASE/raw-importer_${VER}_amd64.deb.sha256"

sha256sum -c "raw-importer_${VER}_amd64.deb.sha256"
sudo apt install "./raw-importer_${VER}_amd64.deb"
```

The package is installed locally. No APT repository is configured.

### Arch Linux - x86_64

```sh
VER=$(curl -fsSL https://api.github.com/repos/Leon83858/RAW_Importer/releases/latest | sed -n 's/.*"tag_name": *"v\([^"]*\)".*/\1/p')
BASE="https://github.com/Leon83858/RAW_Importer/releases/download/v$VER"

curl -fLO "$BASE/raw-importer-${VER}-1-x86_64.pkg.tar.zst"
curl -fLO "$BASE/raw-importer-${VER}-1-x86_64.pkg.tar.zst.sha256"

sha256sum -c "raw-importer-${VER}-1-x86_64.pkg.tar.zst.sha256"
sudo pacman -U "./raw-importer-${VER}-1-x86_64.pkg.tar.zst"
```

The package is installed locally. No Pacman repository is configured.

### Other Linux Distributions - x86_64

1. Download `RAW-Importer_<version>_linux_x86_64.zip` from the [latest release page](https://github.com/Leon83858/RAW_Importer/releases/latest).
2. Install WebKitGTK 4.1 and GTK 3 using your distribution's package manager.
3. On Debian/Ubuntu, install:

```sh
sudo apt install libwebkit2gtk-4.1-0 libgtk-3-0
```

4. Extract the archive, open a terminal in the extracted directory and run:

```sh
./install.sh
```

The installer installs the application for your user account without requiring `sudo`.

To install for all users:

```sh
sudo ./install.sh --system
```

---

## First Import

Follow these steps to import your first set of photos:

1. **Select Source** - Choose your camera card, external drive or local folder.
2. **Select Destination** - Choose where the imported files should be stored.
3. **Configure Options** - Select file formats, folder structure, date source and conflict handling.
4. **Scan Files** - Let RAW Importer examine the source directory.
5. **Review Preview** - Check the files and their planned destination paths.
6. **Start Import** - Confirm the import and let RAW Importer copy the files.
7. **Review Results** - Check successful, skipped and failed files.

Always review the import preview before starting a transfer.

---

## Import Safety

RAW Importer is designed to protect your original photographs.

- Source files are opened read-only.
- Original files are never modified or deleted.
- Files are copied to temporary destination files first.
- Existing destination files are not silently overwritten.
- File size verification is performed after copying.
- Optional SHA-256 verification provides an additional integrity check.
- Import history and recovery journal information help manage interrupted sessions.

**Important:** Always keep a separate backup of important photographs. RAW Importer is an import tool, not a replacement for a backup strategy.

---

## Development

### Requirements

- Node.js and npm
- Rust toolchain
- Tauri 2 development dependencies for your operating system

### Run Locally

Install frontend dependencies:

```sh
npm install
```

Start the development application:

```sh
npm run tauri dev
```

### Quality Checks

**Rust**

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo audit
```

**Frontend**

```sh
npm test
npm run lint
npm run build
npm audit
```

**End-to-end tests**

```sh
npm run test:e2e
```

The native end-to-end import tests use the real Rust backend and temporary directories. They are designed to run on Linux, Windows and macOS.

On macOS, the tests build an embedded WebDriver server behind the test-only `e2e-webdriver` feature. Release builds do not enable this feature.

### Performance Benchmark

Run the synthetic import benchmark:

```sh
cargo run --release -p raw-importer-core --example performance -- --help
```

The benchmark reports per-phase statistics, throughput and a durability probe. Available workloads and options are documented in its help output.

---

## Technology Stack

| Technology | Purpose |
|---|---|
| Rust | Core import engine |
| Tauri 2 | Native desktop framework |
| React 19 | Frontend user interface |
| TypeScript | Frontend application logic |
| Vite | Frontend build tooling |
| Tauri Commands & Events | Frontend/backend communication |
| Vitest / Rust Tests / E2E | Automated testing |

---

## Supported Platforms

| Operating System | Architecture | Distribution |
|---|---|---|
| macOS 11 or later | Apple Silicon | DMG / Homebrew |
| Windows 10/11 | x64 | EXE Installer |
| Debian / Ubuntu | x86_64 | DEB |
| Arch Linux | x86_64 | PKG.TAR.ZST |
| Other Linux distributions | x86_64 | ZIP Installer |

Release installers are currently not code-signed or notarized.

---

## License

RAW Importer is distributed under the **GNU General Public License v3.0 only (GPL-3.0-only)**.

See the [LICENSE](LICENSE) file for the full license text.

---

<p align="center">
  **RAW Importer** - Import your photos. Keep your originals safe.
</p>
