# RAW Importer – Program Architecture & Workflow

## 1. Overview

RAW Importer is a cross-platform desktop application designed to safely copy RAW and image files from camera cards, storage devices, and local folders into an organised, date-based directory structure.

The application uses a modular architecture built around three main components:

- **Frontend:** React and TypeScript provide the graphical user interface.
- **Backend:** Tauri handles communication between the frontend and the native application.
- **Core Engine:** Rust handles file scanning, metadata processing, duplicate detection, file copying, and import management.

The original source files are never modified or deleted.

---

## 2. Application Architecture

```mermaid
flowchart TB
    USER["User"]

    subgraph FRONTEND["Frontend – React / TypeScript"]
        UI["User Interface"]
        SETTINGS_UI["Settings"]
        PREVIEW["Import Preview"]
        PROGRESS["Progress & Results"]
    end

    subgraph BACKEND["Backend – Tauri"]
        IPC["IPC Commands & Events"]
        COMMANDS["Command Handler"]
    end

    subgraph CORE["Core Engine – Rust"]
        SESSION["Session Manager"]
        STATE["Import State Machine"]
        SCANNER["File Scanner"]
        METADATA["Metadata Processor"]
        DESTINATION["Destination Planner"]
        DUPLICATES["Duplicate Detection"]
        ENGINE["Import Engine"]
        COPIER["Safe File Copier"]
        HISTORY["Import History"]
        JOURNAL["Recovery Journal"]
    end

    STORAGE["Local File System"]
    SOURCE["Source Files"]
    DATABASE["Local Database"]

    USER --> UI
    UI --> SETTINGS_UI
    UI --> PREVIEW
    UI --> PROGRESS

    UI <--> IPC
    IPC <--> COMMANDS
    COMMANDS <--> SESSION

    SESSION --> STATE
    SESSION --> SCANNER
    SESSION --> ENGINE

    SCANNER --> SOURCE
    SCANNER --> METADATA
    ENGINE --> METADATA
    ENGINE --> DESTINATION
    ENGINE --> DUPLICATES
    ENGINE --> COPIER

    COPIER --> STORAGE
    HISTORY --> DATABASE
    JOURNAL --> STORAGE
    SESSION --> HISTORY
    SESSION --> JOURNAL
```

---

## 3. Application Startup

When the application starts, the frontend and native backend are initialised.

1. Start the Tauri application.
2. Initialise the React interface.
3. Load application settings.
4. Load supported file formats.
5. Apply language and appearance preferences.
6. Restore the current session state.
7. Register event listeners.
8. Display the main interface.

---

## 4. Import Workflow

The import process follows a structured sequence of steps.

```mermaid
flowchart TD
    START(["Start Application"])

    A["Select Source Folder"]
    B["Select Destination Folder"]
    C["Configure Import Options"]
    D["Validate Paths"]
    E{"Paths Valid?"}
    F["Scan Source Files"]
    G["Filter Supported Formats"]
    H["Read File Metadata"]
    I["Generate Import Preview"]
    J{"Confirm Import?"}
    K["Prepare Import Session"]
    L["Process Files"]
    M["Finalize Import"]
    N["Save Import History"]
    O["Display Results"]
    END(["Import Completed"])

    START --> A --> B --> C --> D --> E
    E -->|No| D
    E -->|Yes| F --> G --> H --> I --> J
    J -->|No| C
    J -->|Yes| K --> L --> M --> N --> O --> END
```

### 4.1 Source Scanning

The scanner recursively searches the selected source directory.

It identifies supported image formats and collects relevant file information:

- File name and extension
- File size
- Source path
- Relative directory structure
- File modification date
- File creation date

Unsupported, hidden, and unreadable entries are handled separately.

### 4.2 Metadata Processing

The application determines the appropriate date for each image.

Depending on the selected settings, it can use:

- EXIF capture date
- File modification date
- Filesystem creation date

The selected date is used to determine the destination folder.

### 4.3 Destination Planning

Files are organised into a configurable directory structure.

Example:

```text
Photo Archive/
├── 2025/
│   ├── 06/
│   │   ├── 14/
│   │   │   ├── DSC00001.ARW
│   │   │   └── DSC00002.ARW
│   │   └── 15/
│   └── 07/
└── 2026/
    └── 12/
        └── 10/
```

Optional organisation features include:

- Year, month, and day folders
- Preserving source subdirectories
- Separating files by type

---

## 5. Duplicate Detection & Conflict Handling

Before copying a file, the application checks whether the destination already contains a file with the same name.

Depending on the configured conflict policy, it can:

- Skip existing files.
- Rename incoming files to avoid conflicts.
- Detect identical file contents using SHA-256 hashing.

Duplicate detection can also consider files from previous imports.

Existing destination files are never silently overwritten.

---

## 6. File Copying Process

The Rust Core Engine performs the actual file transfer.

Each file is processed using a safe temporary-file approach.

```mermaid
flowchart TD
    A["Open Source File (Read-Only)"]
    B["Record Source Identity"]
    C["Create Temporary Destination File"]
    D["Copy File in Chunks"]
    E{"Cancellation Requested?"}
    F["Synchronise Temporary File"]
    G["Verify File Size"]
    H["Check Source Integrity"]
    I{"Hash Verification Enabled?"}
    J["Calculate SHA-256"]
    K["Verify Hash"]
    L["Preserve Modification Time"]
    M["Finalise Without Overwriting"]
    N["Remove Temporary File"]
    O["Report Result"]

    A --> B --> C --> D --> E
    E -->|Yes| N
    E -->|No| D
    D --> F --> G --> H --> I
    I -->|Yes| J --> K
    I -->|No| L
    K --> L --> M --> O
    K -->|Mismatch| N
```

The copying process includes:

- Read-only access to source files.
- Chunk-based file transfer.
- Optional SHA-256 verification.
- File size verification.
- Source modification detection.
- Preservation of modification timestamps.
- Safe finalisation without replacing existing files.
- Cleanup of temporary files after failures.

---

## 7. Import Management

The Session Manager controls the complete import lifecycle.

The application uses a dedicated state machine to ensure that operations happen in the correct order.

Supported states include:

- Idle
- Scanning
- Preview Ready
- Preparing Import
- Importing
- Pausing
- Paused
- Cancelling
- Finalizing
- Completed
- Completed With Errors
- Cancelled
- Failed

Users can pause, resume, or cancel an active import.

The engine supports configurable parallel processing:

| Mode | Workers |
|---|---:|
| Sequential | 1 |
| Automatic | 2 |
| Manual | 1–8 |

---

## 8. Progress Reporting

The backend continuously communicates with the frontend through Tauri events.

The interface receives information about:

- Scanning progress
- Current import state
- Processed files
- Successfully imported files
- Skipped files
- Failed files
- Transferred bytes
- Overall import results

Progress events are throttled to avoid unnecessary UI updates.

---

## 9. Finalization & Recovery

After all files have been processed, the application enters a dedicated finalization phase.

During this phase:

1. Collect file processing results.
2. Update the recovery journal.
3. Save the import history.
4. Determine the final session status.
5. Send the final status to the frontend.

The application only reports a completed import after the finalization process has succeeded.

The recovery journal helps identify incomplete operations and temporary files left behind by interrupted imports.

---

## 10. Settings & Preferences

The application provides configurable settings for:

- Supported file formats
- Custom file extensions
- Destination folder structure
- Date selection strategy
- Duplicate detection
- File conflict handling
- Parallel processing
- Language preferences
- Light, dark, and system themes
- Reduced motion
- Audio feedback
- Optional startup update checks

Settings are stored locally and persist between application launches.

---

## 11. Additional Features

### Import History
Stores information about previous import sessions and supports duplicate detection across imports.

### Internationalisation
Supports English, German, French, Dutch, and Belgian Dutch.

### Audio Feedback
Provides optional audio notifications for successful, partially failed, failed, and cancelled imports.

### Update Checking
Checks GitHub Releases for newer stable versions. Updates are never downloaded or installed automatically.

### Cross-Platform Support
The application supports:

- Windows 10/11 (x64)
- macOS 11 or later (Apple Silicon)
- Linux (x86_64)

---

## 12. Error Handling

The Core Engine uses structured error codes to identify problems consistently.

Examples include:

- Missing or inaccessible source directories
- Invalid destination paths
- Unsupported file extensions
- Insufficient storage space
- Permission errors
- Missing or changed source files
- File size mismatches
- SHA-256 verification failures
- Database errors
- Interrupted imports

Errors are passed to the frontend and displayed using the currently selected language.

---

## 13. Testing & Quality Assurance

The project uses multiple testing layers:

| Test Layer | Purpose |
|---|---|
| Rust Unit Tests | Core logic and file operations |
| Frontend Tests | UI components and application logic |
| TypeScript Checks | Type safety |
| ESLint | Code quality |
| End-to-End Tests | Full application import workflows |
| Performance Benchmarks | Throughput and performance measurements |
| Dependency Audits | Dependency security checks |

End-to-end tests use isolated temporary directories and exercise the real Rust backend.

---

## 14. Design Principles

RAW Importer is built around the following principles:

1. **Data Safety:** Source files are never modified or deleted.
2. **Reliability:** File transfers use temporary files and verification mechanisms.
3. **Transparency:** Users can preview the import structure before execution.
4. **Predictability:** Explicit state transitions prevent invalid operations.
5. **Performance:** Controlled parallel processing balances throughput and storage limitations.
6. **Recoverability:** Import history and recovery journals help manage interrupted operations.
7. **Cross-Platform Compatibility:** A shared Rust Core Engine provides consistent behaviour across supported operating systems.
8. **Modularity:** Frontend, native backend, and core processing logic remain clearly separated.

---

## 15. Technology Stack

| Component | Technology |
|---|---|
| Desktop Framework | Tauri 2 |
| Frontend | React 19 |
| Programming Language | TypeScript |
| Core Engine | Rust |
| Build Tool | Vite |
| Serialization | Serde / JSON |
| IPC | Tauri Commands & Events |
| Testing | Vitest / Rust Tests / E2E |
| Version Control | Git / GitHub |

---

**RAW Importer** focuses on safe, reliable, and efficient photo imports, providing photographers with a structured way to organise their image files without risking the integrity of their original data.
