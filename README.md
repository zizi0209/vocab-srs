# vocab-srs

> Interactive terminal vocabulary trainer built in **Rust** — combining **Smart Flashcards**, **Active Recall Cloze Typing**, **Adaptive Spaced Repetition (SRS)**, and **Native Text-to-Speech (English & Japanese)** directly from Excel/CSV decks.

---

## Key Features

- **Flashcard-First → Active Recall Repetition**
  - Introduces unseen vocabulary in focused **5-card Smart Flashcard batches** before testing recall.
  - **Front:** Target word, part of speech, IPA / Furigana reading, topic badge, contextual sentence, and native audio.
  - **Back:** Vietnamese meaning, memory hooks / collocations / Kanji Hán-Việt breakdowns, highlighted example + translation, and 3-level self-grading (`[1]` Review again, `[2/Enter]` Practice via typing, `[3]` Space further).
- **Adaptive Spaced Repetition (Intra-Session + Long-Term SM-2)**
  - Missed words reappear automatically inside the same session with shrinking gaps (`3 → 2 → 1` turns) and require active retyping to reinforce spelling.
  - First-time recalls are re-verified after `6` turns, then scheduled across days (`1 → 3 → 7 → 15+` days) using an SM-2 ease factor.
- **Native Audio Pronunciation (Non-Blocking TTS)**
  - Persistent background speech worker on Windows (`System.Speech` SAPI5 — `en-US` Female/Male & `ja-JP` auto-switching) with macOS (`say`) and Linux (`espeak-ng`) support.
  - Pronounce words (`[p]` / `[F3]`), full example sentences (`[e]` / `[F4]`), toggle Auto-Audio (`[a]` / `[F5]`), or switch English voice (`[v]` / `[F6]`).
- **Japanese JLPT Support (Kanji · Katakana · Furigana · Romaji)**
  - Automatically strips inline `[furigana]` brackets for clean audio synthesis and Cloze masking.
  - Accepts **Kanji**, **Hiragana/Katakana**, or **Romaji** during typing repetition so you can practice smoothly even without toggling an IME.
- **Zero-Setup Excel / CSV Deck Loader**
  - Drop `.xlsx`, `.xls`, `.ods`, `.csv`, or `.tsv` files into `decks/`.
  - Flexible English/Vietnamese header mapping (`word`/`từ vựng`, `meaning`/`nghĩa`, `pos`/`từ loại`, `ipa`/`furigana`, `example`/`ví dụ`, `example_meaning`, `note`).
- **Atomic Local Persistence & Weak-Word Analytics**
  - Saves progress atomically per deck in `progress/<deck>.progress.json` and ranks frequently missed words for targeted review.

---

## Included Vocabulary Decks (`decks/`)

| Deck File | Entries | Scope |
| --- | ---: | --- |
| `toeic_study4_full.xlsx` | 2,152 | Complete Study4 TOEIC lists + 600 Essential TOEIC Words (IPA, POS, examples, memory tips) |
| `toeic_listening_paraphrase_ets.xlsx` | 259 | ETS TOEIC Listening Part 2/3/4 paraphrasing pairs (Audio ↔ Answer synonyms, hypernyms, traps) |
| `it_comprehensive_full.xlsx` | 1,774 | Software Engineering, Backend/Frontend, DevOps/Cloud, Security, Databases, AI/LLM, CS |
| `jlpt_n5_full.xlsx` | 1,656 | JLPT N5 Kanji (1,123), Katakana (228), Furigana + Romaji, Hán-Việt notes, and examples |
| `toeic_b2_800_starter.xlsx` | 30 | Curated TOEIC B2–800+ starter sample |
| `it_common_starter.xlsx` | 25 | Curated Software Engineering starter sample |

---

## Quick Start

### Prerequisites
- [Rust toolchain](https://rustup.rs/) (Edition 2021)
- **Windows:** Built-in PowerShell + `System.Speech` (English `en-US` and Japanese `ja-JP` voices if installed in Windows Settings)
- **macOS / Linux:** `say` (built-in) or `espeak-ng`

### Build & Run

```bash
# Run directly in release mode
cargo run --release

# Or build the standalone binary
cargo build --release
```

On Windows, run the compiled executable from the project root so it picks up `./decks/`:

```powershell
.\target\release\vocab-srs.exe
```

### Run Tests

```bash
cargo test
```

---

## Keyboard Shortcuts

### Deck Menu
| Key | Action |
| --- | --- |
| `↑` / `↓` (or `j` / `k`) | Select a deck |
| `Enter` | Start smart session (due SRS reviews or 5-card Flashcard batch) |
| `f` | Jump straight to a new Flashcard batch |
| `o` | Toggle new-word order (Sequential / Shuffled) |
| `a` | Toggle Auto-Pronounce |
| `v` | Switch English TTS voice (Female / Male) |
| `s` | View weak words & deck statistics |
| `r` | Reload decks from `./decks/` |
| `q` / `Esc` | Quit |

### Smart Flashcard Mode
| Key | Action |
| --- | --- |
| `Space` / `Enter` | Flip card (or accept `[2]` when flipped) |
| `1` | Need another look (re-queue at end of current batch) |
| `2` / `Enter` | Fairly familiar → queue for typing repetition |
| `3` | Well known → schedule longer repetition gap |
| `p` / `F3` | Pronounce word |
| `e` / `F4` | Pronounce example sentence |
| `a` / `v` | Toggle Auto-Audio / switch voice |
| `l` | Jump to typing repetition queue |
| `Esc` | Back to Deck Menu |

### Typing Repetition Mode
| Key | Action |
| --- | --- |
| `Enter` | Submit typed answer (or confirm retype after a miss) |
| `Tab` | Progressive hint (first letter + length → first/last + IPA/reading) |
| `F1` | Reveal answer |
| `F2` | Toggle example translation |
| `F3` / `Ctrl+P` | Pronounce target word (`p` also works after grading) |
| `F4` | Pronounce example sentence (`e` also works after grading) |
| `F5` / `F6` | Toggle Auto-Audio / switch voice |
| `Esc` | Back to Deck Menu |

---

## Custom Deck Format

Create any `.xlsx`, `.xls`, `.ods`, `.csv`, or `.tsv` file inside `decks/` with row 1 as headers:

| Column | Required | Accepted Header Aliases |
| --- | :---: | --- |
| `word` | Yes | `word`, `vocab`, `vocabulary`, `english`, `term`, `từ`, `từ vựng` |
| `meaning` | Yes | `meaning`, `definition`, `vietnamese`, `vn`, `vi`, `nghĩa`, `dịch` |
| `pos` | No | `pos`, `type`, `word_type`, `part_of_speech`, `từ loại` |
| `ipa` | No | `ipa`, `phonetic`, `pronunciation`, `phiên âm`, `furigana`, `reading`, `kana` |
| `example` | No | `example`, `sentence`, `context`, `ví dụ`, `câu ví dụ` |
| `example_meaning` | No | `example_meaning`, `example_vn`, `translation`, `dịch ví dụ`, `nghĩa ví dụ` |
| `note` | No | `note`, `notes`, `tip`, `collocation`, `topic`, `ghi chú` |

---

## Project Structure

```text
vocab-srs/
├── decks/                      # Excel/ODS/CSV/TSV vocabulary decks
├── examples/make_samples.rs    # Sample deck generator
├── src/
│   ├── main.rs                 # Terminal setup & event loop
│   ├── lib.rs                  # Public crate module exports
│   ├── error.rs                # Typed application errors
│   ├── model.rs                # Domain models & progress serialization
│   ├── loader.rs               # Excel/ODS/CSV/TSV deck discovery & parser
│   ├── storage.rs              # Atomic JSON progress persistence
│   ├── audio.rs                # Non-blocking TTS connector (SAPI5 / say / espeak-ng)
│   ├── srs.rs                  # Flashcard batching & adaptive SM-2 scheduler
│   ├── quiz/                   # Active recall & linguistic evaluation engine
│   │   ├── mod.rs              # Public re-exports & variant helpers
│   │   ├── evaluation.rs       # Typing evaluation & Levenshtein distance
│   │   ├── cloze.rs            # Cloze masking, sentence highlights & hints
│   │   ├── japanese.rs         # Kanji/Kana/Furigana & Kana→Romaji support
│   │   └── synonyms.rs         # Inverted SynonymIndex & same-meaning disambiguation
│   ├── app/                    # Application state & per-screen controllers
│   │   ├── mod.rs              # App state, DeckSlot & keyboard router
│   │   ├── menu.rs             # Deck menu navigation & preferences
│   │   ├── flashcard.rs        # Smart Flashcard micro-batch flow
│   │   ├── study.rs            # SRS typing, synonym nudge & retype flow
│   │   ├── stats.rs            # Weak-word stats & session summary controls
│   │   └── audio_ctrl.rs       # TTS playback & voice preference actions
│   └── ui/                     # Ratatui terminal views
│       ├── mod.rs              # Top-level screen render dispatcher
│       ├── theme.rs            # Shared palette, formatting & highlight helpers
│       ├── menu.rs             # Deck list & config panel
│       ├── flashcard.rs        # Smart Flashcard screen
│       ├── study.rs            # SRS typing & feedback screen
│       └── stats.rs            # Weak-word analytics & completion screen
└── tests/vocab_srs_tests.rs    # Integration tests
```

---

## Author

**Zyth** — Creator & Maintainer

[![GitHub](https://img.shields.io/badge/GitHub-@zizi0209-181717?style=flat-square&logo=github)](https://github.com/zizi0209)
[![Releases](https://img.shields.io/badge/Releases-Download_.exe-0078D6?style=flat-square&logo=windows)](https://github.com/zizi0209/vocab-srs/releases)
[![Issues](https://img.shields.io/badge/Feedback-Open_Issue-2EA44F?style=flat-square&logo=github)](https://github.com/zizi0209/vocab-srs/issues)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow?style=flat-square)](LICENSE)

If you find `vocab-srs` useful for your vocabulary study, feel free to star the repository or open an issue for bug reports, deck requests, and feature ideas.

## License

Licensed under the [MIT License](LICENSE).


