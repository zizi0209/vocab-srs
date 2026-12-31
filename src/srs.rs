use crate::model::{Deck, DeckProgress, DeckStats, NewWordOrder, VocabEntry, WordProgress};
use chrono::{DateTime, Duration, Utc};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use std::cmp::Ordering;

/// Result of a user's typing attempt for a single vocabulary prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerOutcome {
    /// Typed the word accurately without using hints.
    ExactCorrect,
    /// Typed the word accurately after revealing a hint.
    AssistedCorrect,
    /// Typed an incorrect spelling or skipped/gave up.
    Incorrect,
}

/// Reason a vocabulary word was selected for the current turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptReason {
    /// Reappearing after an incorrect attempt (`n` questions later).
    RetryAfterMiss { misses: u32 },
    /// Reappearing to verify first-time recall (`x` questions later).
    SessionVerification,
    /// Scheduled long-term spaced repetition review from an earlier session.
    LongTermDue,
    /// Brand-new word introduced from the deck.
    NewWord,
    /// Cram/free practice mode after all due words are mastered.
    CramPractice,
}

/// Output of selecting the next vocabulary card.
#[derive(Debug, Clone)]
pub struct NextPrompt<'a> {
    pub entry: &'a VocabEntry,
    pub reason: PromptReason,
    pub word_progress: WordProgress,
    pub fast_forwarded_turn: Option<u64>,
}

/// Human-readable scheduling feedback returned after grading an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewFeedback {
    pub new_box_level: u8,
    pub next_turn_gap: Option<u64>,
    pub next_interval_days: Option<u32>,
    pub summary_vi: String,
}

/// Target subset of words for voluntary practice outside scheduled SRS due dates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PracticeScope {
    AllLearned,
    Level(u8),
    AllInDeck,
}

/// Ordered list of selectable practice scopes shown in the practice picker.
pub const PRACTICE_SCOPES: [PracticeScope; 9] = [
    PracticeScope::AllLearned,
    PracticeScope::Level(0),
    PracticeScope::Level(1),
    PracticeScope::Level(2),
    PracticeScope::Level(3),
    PracticeScope::Level(4),
    PracticeScope::Level(5),
    PracticeScope::Level(6),
    PracticeScope::AllInDeck,
];

impl PracticeScope {
    /// Returns a concise Vietnamese label describing the practice scope.
    pub fn label(self) -> &'static str {
        match self {
            PracticeScope::AllLearned => "Tất cả từ đã học qua (Mọi cấp 0–6)",
            PracticeScope::Level(0) => "Cấp 0/6 — Chưa vững / mới sai",
            PracticeScope::Level(1) => "Cấp 1/6 — Mới nhớ bước đầu",
            PracticeScope::Level(2) => "Cấp 2/6 — Đang nhớ (chu kỳ 1 ngày)",
            PracticeScope::Level(3) => "Cấp 3/6 — Đang nhớ (chu kỳ 3 ngày)",
            PracticeScope::Level(4) => "Cấp 4/6 — Khá vững (chu kỳ 7 ngày)",
            PracticeScope::Level(5) => "Cấp 5/6 — Nhớ tốt (chu kỳ 15 ngày)",
            PracticeScope::Level(_) => "Cấp 6/6 — Thành thạo (chu kỳ 21+ ngày)",
            PracticeScope::AllInDeck => "Toàn bộ từ trong file (gồm cả từ chưa học)",
        }
    }

    /// Returns a compact badge label for the Study header.
    pub fn short_label(self) -> String {
        match self {
            PracticeScope::AllLearned => "Tất cả đã học".to_string(),
            PracticeScope::Level(lvl) => format!("Cấp {lvl}/6"),
            PracticeScope::AllInDeck => "Toàn bộ bộ từ".to_string(),
        }
    }
}

/// Per-scope word counts for a deck and its current progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PracticeScopeCounts {
    pub all_in_deck: usize,
    pub all_learned: usize,
    pub by_level: [usize; 7],
    pub unseen: usize,
}

/// Counts words available in each `PracticeScope` for the given deck.
pub fn count_practice_scopes(deck: &Deck, progress: &DeckProgress) -> PracticeScopeCounts {
    let mut all_learned = 0usize;
    let mut by_level = [0usize; 7];
    let mut unseen = 0usize;

    for entry in &deck.entries {
        match progress.records.get(&entry.id) {
            Some(wp) if wp.is_introduced() => {
                all_learned += 1;
                let idx = (wp.box_level as usize).min(6);
                by_level[idx] += 1;
            }
            _ => {
                unseen += 1;
            }
        }
    }

    PracticeScopeCounts {
        all_in_deck: deck.entries.len(),
        all_learned,
        by_level,
        unseen,
    }
}

/// Returns the word count corresponding to `scope`.
pub fn practice_scope_count(counts: &PracticeScopeCounts, scope: PracticeScope) -> usize {
    match scope {
        PracticeScope::AllLearned => counts.all_learned,
        PracticeScope::Level(lvl) => counts.by_level[(lvl as usize).min(6)],
        PracticeScope::AllInDeck => counts.all_in_deck,
    }
}

/// Filters deck entries matching the selected `PracticeScope`.
pub fn collect_practice_entries<'a>(
    deck: &'a Deck,
    progress: &DeckProgress,
    scope: PracticeScope,
) -> Vec<&'a VocabEntry> {
    deck.entries
        .iter()
        .filter(|entry| match scope {
            PracticeScope::AllInDeck => true,
            PracticeScope::AllLearned => progress
                .records
                .get(&entry.id)
                .is_some_and(WordProgress::is_introduced),
            PracticeScope::Level(lvl) => progress
                .records
                .get(&entry.id)
                .is_some_and(|wp| wp.is_introduced() && wp.box_level.min(6) == lvl.min(6)),
        })
        .collect()
}

/// Computes deck summary statistics at a given timestamp.
pub fn compute_deck_stats(deck: &Deck, progress: &DeckProgress, now: DateTime<Utc>) -> DeckStats {
    let mut unseen = 0usize;
    let mut learning = 0usize;
    let mut mastered = 0usize;
    let mut due_now = 0usize;

    for entry in &deck.entries {
        match progress.records.get(&entry.id) {
            None => {
                unseen += 1;
            }
            Some(wp) if !wp.is_introduced() => {
                unseen += 1;
            }
            Some(wp) => {
                if wp.box_level >= 2 && wp.due_at_turn.is_none() {
                    mastered += 1;
                    if wp.next_review_at.is_some_and(|due| due <= now) {
                        due_now += 1;
                    }
                } else {
                    learning += 1;
                    due_now += 1;
                }
            }
        }
    }

    let daily_reviewed = if progress.last_study_date == Some(now.date_naive()) {
        progress.daily_reviewed
    } else {
        0
    };

    DeckStats {
        total_words: deck.entries.len(),
        unseen,
        learning,
        mastered,
        due_now,
        daily_reviewed,
    }
}

/// Selects a batch of unseen vocabulary entries for Smart Flashcard introduction.
pub fn select_flashcard_batch<'a>(
    deck: &'a Deck,
    progress: &DeckProgress,
    batch_size: usize,
    rng_seed: u64,
) -> Vec<&'a VocabEntry> {
    if batch_size == 0 || deck.entries.is_empty() {
        return Vec::new();
    }

    let mut unseen: Vec<&VocabEntry> = deck
        .entries
        .iter()
        .filter(|entry| match progress.records.get(&entry.id) {
            None => true,
            Some(wp) => !wp.is_introduced(),
        })
        .collect();

    if unseen.is_empty() {
        return unseen;
    }

    if progress.new_word_order == NewWordOrder::Shuffled {
        let mut rng = StdRng::seed_from_u64(rng_seed);
        unseen.shuffle(&mut rng);
    }

    unseen.truncate(batch_size);
    unseen
}

/// Returns true if the deck currently has introduced words queued for SRS repetition.
pub fn has_due_repetition(deck: &Deck, progress: &DeckProgress, now: DateTime<Utc>) -> bool {
    deck.entries.iter().any(|entry| {
        let Some(wp) = progress.records.get(&entry.id) else {
            return false;
        };
        if wp.due_at_turn.is_some() {
            return true;
        }
        wp.next_review_at.is_some_and(|due| due <= now)
    })
}

/// Marks a word as introduced via Smart Flashcard and queues it for SRS typing repetition.
pub fn apply_flashcard_studied(
    progress: &DeckProgress,
    word_id: &str,
    confidence: u8,
    queue_offset: u64,
) -> DeckProgress {
    let mut next_progress = progress.clone();
    let mut wp = next_progress
        .records
        .get(word_id)
        .cloned()
        .unwrap_or_else(|| WordProgress::new(word_id.to_string()));

    wp.flashcard_seen = true;
    wp.flashcard_confidence = confidence.clamp(1, 3);
    if wp.due_at_turn.is_none() {
        wp.due_at_turn = Some(next_progress.total_turns + queue_offset.max(1));
    }

    next_progress.records.insert(word_id.to_string(), wp);
    next_progress
}

/// Selects the next vocabulary prompt without mutating input state.
pub fn select_next_prompt<'a>(
    deck: &'a Deck,
    progress: &DeckProgress,
    now: DateTime<Utc>,
    cram_mode: bool,
    last_word_id: Option<&str>,
    rng_seed: u64,
) -> Option<NextPrompt<'a>> {
    if deck.entries.is_empty() {
        return None;
    }

    if cram_mode {
        return select_cram_prompt(deck, progress, last_word_id, rng_seed);
    }

    // 1. Intra-session words whose turn gap has elapsed.
    if let Some(prompt) = select_intra_prompt(deck, progress, last_word_id, |_, due_turn| {
        due_turn <= progress.total_turns
    }) {
        return Some(prompt);
    }

    // 2. Long-term reviews due from previous days.
    let mut long_term_due: Vec<(&VocabEntry, WordProgress, DateTime<Utc>)> = deck
        .entries
        .iter()
        .filter_map(|entry| {
            let wp = progress.records.get(&entry.id)?;
            if wp.due_at_turn.is_some() {
                return None;
            }
            let due_at = wp.next_review_at?;
            if due_at <= now {
                Some((entry, wp.clone(), due_at))
            } else {
                None
            }
        })
        .collect();

    if !long_term_due.is_empty() {
        long_term_due.sort_by_key(|a| a.2);
        let (entry, wp, _) = long_term_due.remove(0);
        return Some(NextPrompt {
            entry,
            reason: PromptReason::LongTermDue,
            word_progress: wp,
            fast_forwarded_turn: None,
        });
    }

    // 3. Words introduced via Smart Flashcard still awaiting their first typing check.
    if let Some(prompt) = select_intra_prompt(deck, progress, last_word_id, |wp, _| {
        wp.last_reviewed_at.is_none()
    }) {
        return Some(prompt);
    }

    // 4. Unseen words from the deck.
    let unseen: Vec<&VocabEntry> = deck
        .entries
        .iter()
        .filter(|entry| match progress.records.get(&entry.id) {
            None => true,
            Some(wp) => !wp.is_introduced(),
        })
        .collect();

    if !unseen.is_empty() {
        let chosen = match progress.new_word_order {
            NewWordOrder::Sequential => unseen[0],
            NewWordOrder::Shuffled => {
                let mut rng = StdRng::seed_from_u64(rng_seed);
                let idx = rng.gen_range(0..unseen.len());
                unseen[idx]
            }
        };
        let wp = progress
            .records
            .get(&chosen.id)
            .cloned()
            .unwrap_or_else(|| WordProgress::new(chosen.id.clone()));
        return Some(NextPrompt {
            entry: chosen,
            reason: PromptReason::NewWord,
            word_progress: wp,
            fast_forwarded_turn: None,
        });
    }

    // 5. All unseen words introduced; fast-forward to the earliest remaining intra-session word.
    select_intra_prompt(deck, progress, last_word_id, |_, _| true)
}

fn select_intra_prompt<'a>(
    deck: &'a Deck,
    progress: &DeckProgress,
    last_word_id: Option<&str>,
    predicate: impl Fn(&WordProgress, u64) -> bool,
) -> Option<NextPrompt<'a>> {
    let mut candidates: Vec<(&VocabEntry, WordProgress, u64)> = deck
        .entries
        .iter()
        .filter_map(|entry| {
            let wp = progress.records.get(&entry.id)?;
            let due_turn = wp.due_at_turn?;
            predicate(wp, due_turn).then(|| (entry, wp.clone(), due_turn))
        })
        .collect();

    if candidates.is_empty() {
        return None;
    }

    candidates.sort_by(|a, b| compare_intra_due(a, b, last_word_id));
    let (entry, wp, due_turn) = candidates.remove(0);
    let reason = intra_prompt_reason(&wp);
    let fast_forwarded_turn = (due_turn > progress.total_turns).then_some(due_turn);
    Some(NextPrompt {
        entry,
        reason,
        word_progress: wp,
        fast_forwarded_turn,
    })
}

fn select_cram_prompt<'a>(
    deck: &'a Deck,
    progress: &DeckProgress,
    last_word_id: Option<&str>,
    rng_seed: u64,
) -> Option<NextPrompt<'a>> {
    let candidates: Vec<&VocabEntry> = if deck.entries.len() > 1 {
        deck.entries
            .iter()
            .filter(|e| Some(e.id.as_str()) != last_word_id)
            .collect()
    } else {
        deck.entries.iter().collect()
    };

    let mut rng = StdRng::seed_from_u64(rng_seed);
    let idx = rng.gen_range(0..candidates.len());
    let entry = candidates[idx];
    let wp = progress
        .records
        .get(&entry.id)
        .cloned()
        .unwrap_or_else(|| WordProgress::new(entry.id.clone()));

    Some(NextPrompt {
        entry,
        reason: PromptReason::CramPractice,
        word_progress: wp,
        fast_forwarded_turn: None,
    })
}

fn intra_prompt_reason(wp: &WordProgress) -> PromptReason {
    if wp.session_misses > 0 {
        PromptReason::RetryAfterMiss {
            misses: wp.session_misses,
        }
    } else if wp.last_reviewed_at.is_none() {
        PromptReason::NewWord
    } else {
        PromptReason::SessionVerification
    }
}

fn compare_intra_due(
    a: &(&VocabEntry, WordProgress, u64),
    b: &(&VocabEntry, WordProgress, u64),
    last_word_id: Option<&str>,
) -> Ordering {
    // Avoid repeating the exact same word back-to-back if another word is available.
    let a_is_last = Some(a.0.id.as_str()) == last_word_id;
    let b_is_last = Some(b.0.id.as_str()) == last_word_id;
    a_is_last
        .cmp(&b_is_last)
        .then_with(|| a.2.cmp(&b.2))
        .then_with(|| b.1.session_misses.cmp(&a.1.session_misses))
}

/// Applies an answer outcome to produce an updated `DeckProgress` and scheduling feedback.
pub fn apply_answer(
    progress: &DeckProgress,
    word_id: &str,
    outcome: AnswerOutcome,
    base_turn: u64,
    now: DateTime<Utc>,
) -> (DeckProgress, ReviewFeedback) {
    let mut next_progress = progress.clone();
    let current_turn = base_turn.max(progress.total_turns) + 1;
    next_progress.total_turns = current_turn;

    let today = now.date_naive();
    if next_progress.last_study_date == Some(today) {
        next_progress.daily_reviewed += 1;
    } else {
        next_progress.last_study_date = Some(today);
        next_progress.daily_reviewed = 1;
    }

    let existing = next_progress
        .records
        .get(word_id)
        .cloned()
        .unwrap_or_else(|| WordProgress::new(word_id.to_string()));

    let (updated_word, feedback) = grade_word_progress(&existing, outcome, current_turn, now);
    next_progress
        .records
        .insert(word_id.to_string(), updated_word);

    (next_progress, feedback)
}

/// Pure transition function for a single `WordProgress` record.
pub fn grade_word_progress(
    wp: &WordProgress,
    outcome: AnswerOutcome,
    current_turn: u64,
    now: DateTime<Utc>,
) -> (WordProgress, ReviewFeedback) {
    let mut next = wp.clone();
    next.last_reviewed_at = Some(now);
    next.flashcard_seen = true;

    match outcome {
        AnswerOutcome::Incorrect => {
            next.lapse_count += 1;
            next.session_misses += 1;
            next.box_level = next.box_level.saturating_sub(1);
            next.ease_factor = (next.ease_factor - 0.2).max(1.3);
            next.interval_days = 0;
            next.next_review_at = None;
            next.session_verified = false;
            next.recovery_pending = next.box_level >= 1;

            // Shorter intra-session interval when missed multiple times.
            let gap = match next.session_misses {
                1 => 3,
                2 => 2,
                _ => 1,
            };
            next.due_at_turn = Some(current_turn + gap);

            let feedback = ReviewFeedback {
                new_box_level: next.box_level,
                next_turn_gap: Some(gap),
                next_interval_days: None,
                summary_vi: format!(
                    "Hạ xuống Cấp {}/6 — lặp lại sau {} câu hỏi (sai {} lần liên tiếp)",
                    next.box_level, gap, next.session_misses
                ),
            };
            (next, feedback)
        }
        AnswerOutcome::AssistedCorrect => {
            next.correct_count += 1;
            next.session_misses = 0;
            next.box_level = next.box_level.saturating_sub(1);
            next.interval_days = 0;
            next.next_review_at = None;
            next.session_verified = false;
            next.recovery_pending = next.box_level >= 1;

            let gap = 4;
            next.due_at_turn = Some(current_turn + gap);

            let feedback = ReviewFeedback {
                new_box_level: next.box_level,
                next_turn_gap: Some(gap),
                next_interval_days: None,
                summary_vi: format!(
                    "Có dùng gợi ý (Cấp {}/6) — sẽ hỏi lại sau {} câu hỏi",
                    next.box_level, gap
                ),
            };
            (next, feedback)
        }
        AnswerOutcome::ExactCorrect => {
            next.correct_count += 1;
            next.session_misses = 0;

            if next.box_level == 0 {
                next.box_level = 1;
                next.session_verified = false;
                next.recovery_pending = false;
                let gap = if next.lapse_count > 0 { 5 } else { 6 };
                next.due_at_turn = Some(current_turn + gap);

                let feedback = ReviewFeedback {
                    new_box_level: next.box_level,
                    next_turn_gap: Some(gap),
                    next_interval_days: None,
                    summary_vi: format!("Sẽ kiểm tra lại sau {} câu hỏi để chắc chắn thuộc", gap),
                };
                (next, feedback)
            } else if next.recovery_pending && next.box_level >= 2 {
                next.recovery_pending = false;
                next.due_at_turn = None;
                next.session_verified = true;

                let days = compute_interval_days(next.box_level, next.interval_days, next.ease_factor);
                next.interval_days = days;
                next.next_review_at = Some(now + Duration::days(days as i64));

                let feedback = ReviewFeedback {
                    new_box_level: next.box_level,
                    next_turn_gap: None,
                    next_interval_days: Some(days),
                    summary_vi: format!(
                        "Đã nhớ lại (Cấp {}/6)! Hẹn ôn lại sau {} ngày",
                        next.box_level, days
                    ),
                };
                (next, feedback)
            } else {
                next.box_level = (next.box_level + 1).min(6);
                next.ease_factor = (next.ease_factor + 0.1).min(3.0);
                next.recovery_pending = false;
                next.due_at_turn = None;
                next.session_verified = true;

                let days = compute_interval_days(next.box_level, next.interval_days, next.ease_factor);
                next.interval_days = days;
                next.next_review_at = Some(now + Duration::days(days as i64));

                let feedback = ReviewFeedback {
                    new_box_level: next.box_level,
                    next_turn_gap: None,
                    next_interval_days: Some(days),
                    summary_vi: format!(
                        "Đã thuộc (Cấp {}/6)! Hẹn ôn lại sau {} ngày",
                        next.box_level, days
                    ),
                };
                (next, feedback)
            }
        }
    }
}

fn compute_interval_days(box_level: u8, previous_days: u32, ease_factor: f64) -> u32 {
    match box_level {
        0 | 1 => 0,
        2 => 1,
        3 => 3,
        4 => 7,
        5 => 15,
        _ => ((previous_days.max(15) as f64) * ease_factor)
            .round()
            .clamp(21.0, 180.0) as u32,
    }
}

/// Returns words sorted from weakest (most lapses, lowest box) to strongest.
pub fn rank_weak_words<'a>(
    deck: &'a Deck,
    progress: &DeckProgress,
) -> Vec<(&'a VocabEntry, WordProgress)> {
    let mut list: Vec<(&VocabEntry, WordProgress)> = deck
        .entries
        .iter()
        .filter_map(|entry| {
            let wp = progress.records.get(&entry.id)?;
            if wp.lapse_count > 0 || wp.box_level <= 1 {
                Some((entry, wp.clone()))
            } else {
                None
            }
        })
        .collect();

    list.sort_by(|a, b| {
        b.1.lapse_count
            .cmp(&a.1.lapse_count)
            .then_with(|| a.1.box_level.cmp(&b.1.box_level))
            .then_with(|| a.0.word.cmp(&b.0.word))
    });
    list
}
