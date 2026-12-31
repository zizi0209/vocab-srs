use super::{ActiveCard, App, DeckSlot, Screen, StudyPhase, SynonymNudge};
use crate::model::{VocabEntry, WordProgress};
use crate::quiz::{
    build_disambiguation_hint, evaluate_typing_with_reading, find_matching_sibling,
    mask_word_in_sentence, TypingEvaluation,
};
use crate::srs::{
    apply_answer, compute_deck_stats, has_due_repetition, select_next_prompt, AnswerOutcome,
    PromptReason, ReviewFeedback,
};
use crate::storage::save_progress;
use chrono::Utc;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl App {
    pub(super) fn start_session(&mut self, deck_idx: usize, cram_mode: bool) {
        self.reset_session_counters(deck_idx, cram_mode);
        if cram_mode {
            self.advance_to_next_card();
            return;
        }

        let now = Utc::now();
        let should_run_srs = self
            .decks
            .get(deck_idx)
            .is_some_and(|slot| has_due_repetition(&slot.deck, &slot.progress, now));

        if should_run_srs {
            self.advance_to_next_card();
        } else {
            self.start_flashcard_batch(deck_idx);
        }
    }

    pub(super) fn advance_to_next_card(&mut self) {
        let Some(deck_idx) = self.active_deck_idx else {
            self.screen = Screen::DeckMenu;
            return;
        };
        let Some(slot) = self.decks.get_mut(deck_idx) else {
            self.screen = Screen::DeckMenu;
            return;
        };

        self.rng_counter = self.rng_counter.wrapping_add(1);
        let now = Utc::now();
        slot.stats = compute_deck_stats(&slot.deck, &slot.progress, now);

        if let Some(ps) = self.practice_session.as_mut() {
            while !ps.queue.is_empty() {
                if ps.queue.len() > 1 && self.last_word_id.as_deref() == Some(ps.queue[0].as_str())
                {
                    ps.queue.swap(0, 1);
                }
                let word_id = ps.queue[0].clone();
                if let Some(entry) = slot.deck.entries.iter().find(|e| e.id == word_id) {
                    let wp = slot
                        .progress
                        .records
                        .get(&entry.id)
                        .cloned()
                        .unwrap_or_else(|| WordProgress::new(entry.id.clone()));
                    let base_turn = slot.progress.total_turns;
                    self.active_card = Some(make_active_card(
                        slot,
                        entry,
                        PromptReason::CramPractice,
                        wp,
                        base_turn,
                    ));
                    self.study_phase = StudyPhase::Answering;
                    self.screen = Screen::Study;
                    return;
                }
                ps.queue.remove(0);
            }

            let _ = self.speaker.stop();
            self.active_card = None;
            self.screen = Screen::SessionComplete;
            return;
        }

        let next = select_next_prompt(
            &slot.deck,
            &slot.progress,
            now,
            self.cram_mode,
            self.last_word_id.as_deref(),
            self.rng_counter,
        );

        match next {
            Some(prompt) => {
                // Flashcard-first rule: introduce unseen words via Smart Flashcard before SRS typing.
                if !self.cram_mode
                    && prompt.reason == PromptReason::NewWord
                    && !prompt.word_progress.is_introduced()
                {
                    self.start_flashcard_batch(deck_idx);
                    return;
                }

                let effective_base_turn = prompt
                    .fast_forwarded_turn
                    .unwrap_or(slot.progress.total_turns);
                if let Some(ff) = prompt.fast_forwarded_turn {
                    slot.progress.total_turns = ff;
                }

                self.active_card = Some(make_active_card(
                    slot,
                    prompt.entry,
                    prompt.reason,
                    prompt.word_progress,
                    effective_base_turn,
                ));
                self.study_phase = StudyPhase::Answering;
                self.screen = Screen::Study;
            }
            None => {
                let _ = self.speaker.stop();
                self.active_card = None;
                self.screen = Screen::SessionComplete;
            }
        }
    }

    pub(super) fn handle_study_key(&mut self, key: KeyEvent) {
        let Some(deck_idx) = self.active_deck_idx else {
            self.screen = Screen::DeckMenu;
            return;
        };

        if self.handle_study_global_shortcut(deck_idx, key) {
            return;
        }

        match self.study_phase.clone() {
            StudyPhase::Answering => self.handle_answering_key(key),
            StudyPhase::FeedbackCorrect { .. } => self.handle_feedback_correct_key(deck_idx, key),
            StudyPhase::FeedbackIncorrect {
                evaluation,
                feedback,
                retype_input,
                ..
            } => self.handle_feedback_incorrect_key(key, evaluation, feedback, retype_input),
        }
    }

    fn handle_study_global_shortcut(&mut self, deck_idx: usize, key: KeyEvent) -> bool {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('p' | 'P') => {
                    self.speak_current_word();
                    return true;
                }
                KeyCode::Char('e' | 'E') => {
                    self.speak_current_example();
                    return true;
                }
                _ => {}
            }
        }
        match key.code {
            KeyCode::F(3) => self.speak_current_word(),
            KeyCode::F(4) => self.speak_current_example(),
            KeyCode::F(5) => self.toggle_auto_pronounce(deck_idx),
            KeyCode::F(6) => self.toggle_voice_preference(deck_idx, true),
            _ => return false,
        }
        true
    }

    fn handle_feedback_correct_key(&mut self, deck_idx: usize, key: KeyEvent) {
        match key.code {
            KeyCode::Enter | KeyCode::Char(' ') => {
                self.status_message = None;
                self.advance_to_next_card();
            }
            KeyCode::Char('p' | 'P') => self.speak_current_word(),
            KeyCode::Char('e' | 'E') => self.speak_current_example(),
            KeyCode::Char('a' | 'A') => self.toggle_auto_pronounce(deck_idx),
            KeyCode::Char('v' | 'V') => self.toggle_voice_preference(deck_idx, true),
            KeyCode::Esc => {
                let _ = self.speaker.stop();
                self.status_message = None;
                self.active_card = None;
                self.screen = Screen::DeckMenu;
            }
            _ => {}
        }
    }

    fn handle_feedback_incorrect_key(
        &mut self,
        key: KeyEvent,
        evaluation: TypingEvaluation,
        feedback: ReviewFeedback,
        mut retype_input: String,
    ) {
        match key.code {
            KeyCode::Esc => {
                let _ = self.speaker.stop();
                self.status_message = None;
                self.active_card = None;
                self.screen = Screen::DeckMenu;
            }
            KeyCode::Tab | KeyCode::F(1) => {
                self.status_message = None;
                self.advance_to_next_card();
            }
            KeyCode::Backspace => {
                if key.modifiers.contains(KeyModifiers::CONTROL) {
                    retype_input.clear();
                } else {
                    retype_input.pop();
                }
                self.study_phase = StudyPhase::FeedbackIncorrect {
                    evaluation,
                    feedback,
                    retype_input,
                    retype_mismatch: false,
                };
            }
            KeyCode::Char(c) => {
                if !key.modifiers.contains(KeyModifiers::CONTROL) {
                    retype_input.push(c);
                }
                self.study_phase = StudyPhase::FeedbackIncorrect {
                    evaluation,
                    feedback,
                    retype_input,
                    retype_mismatch: false,
                };
            }
            KeyCode::Enter => {
                let reading = self
                    .active_card
                    .as_ref()
                    .and_then(|c| c.entry.ipa.as_deref());
                let check =
                    evaluate_typing_with_reading(&retype_input, &evaluation.expected, reading);
                if check.is_correct {
                    self.status_message = None;
                    self.advance_to_next_card();
                } else {
                    self.study_phase = StudyPhase::FeedbackIncorrect {
                        evaluation,
                        feedback,
                        retype_input,
                        retype_mismatch: true,
                    };
                }
            }
            _ => {}
        }
    }

    fn handle_answering_key(&mut self, key: KeyEvent) {
        let Some(card) = self.active_card.as_mut() else {
            return;
        };

        match key.code {
            KeyCode::Esc => {
                let _ = self.speaker.stop();
                self.active_card = None;
                self.screen = Screen::DeckMenu;
            }
            KeyCode::Tab => {
                card.hint_level = (card.hint_level + 1).min(2);
                card.empty_submit_notice = false;
            }
            KeyCode::F(2) => {
                card.show_example_meaning = !card.show_example_meaning;
            }
            KeyCode::F(1) => self.grade_current_card(true),
            KeyCode::Backspace => {
                if key.modifiers.contains(KeyModifiers::CONTROL) {
                    pop_last_word(&mut card.input);
                } else {
                    card.input.pop();
                }
                card.empty_submit_notice = false;
            }
            KeyCode::Char(c) => {
                if !key.modifiers.contains(KeyModifiers::CONTROL) {
                    card.input.push(c);
                    card.empty_submit_notice = false;
                }
            }
            KeyCode::Enter => {
                if card.input.trim().is_empty() {
                    card.empty_submit_notice = true;
                } else {
                    self.grade_current_card(false);
                }
            }
            _ => {}
        }
    }

    fn grade_current_card(&mut self, gave_up: bool) {
        self.status_message = None;
        let Some(card) = self.active_card.clone() else {
            return;
        };
        let Some(deck_idx) = self.active_deck_idx else {
            return;
        };
        if deck_idx >= self.decks.len() {
            return;
        }

        let evaluation = if gave_up {
            TypingEvaluation {
                is_correct: false,
                edit_distance: card.entry.word.chars().count(),
                normalized_input: "(Bỏ qua)".to_string(),
                expected: card.entry.word.clone(),
            }
        } else {
            evaluate_typing_with_reading(
                &card.input,
                &card.entry.word,
                card.entry.ipa.as_deref(),
            )
        };

        if !gave_up && !evaluation.is_correct {
            if let Some(sibling) = find_matching_sibling(&card.input, &card.meaning_siblings) {
                let disambiguation_hint = if sibling.pos_compatible {
                    Some(build_disambiguation_hint(&card.entry.word, &sibling.word))
                } else {
                    None
                };
                let typed_word = card.input.trim().to_string();
                if let Some(active) = self.active_card.as_mut() {
                    active.synonym_nudge = Some(SynonymNudge {
                        typed_word,
                        matched_sibling_word: sibling.word.clone(),
                        matched_sibling_meaning: sibling.meaning.clone(),
                        pos_compatible: sibling.pos_compatible,
                        disambiguation_hint,
                    });
                    active.input.clear();
                    active.empty_submit_notice = false;
                }
                return;
            }
        }

        let outcome = if evaluation.is_correct {
            if card.hint_level > 0 {
                AnswerOutcome::AssistedCorrect
            } else {
                AnswerOutcome::ExactCorrect
            }
        } else {
            AnswerOutcome::Incorrect
        };

        self.session_answered += 1;
        if evaluation.is_correct {
            self.session_correct += 1;
            self.session_streak += 1;
        } else {
            self.session_streak = 0;
        }
        self.last_word_id = Some(card.entry.id.clone());

        let mut practice_update_srs: Option<bool> = None;
        if let Some(ps) = self.practice_session.as_mut() {
            practice_update_srs = Some(ps.update_srs);
            if let Some(pos) = ps.queue.iter().position(|id| id == &card.entry.id) {
                ps.queue.remove(pos);
            }
            if evaluation.is_correct {
                ps.completed_words += 1;
            } else {
                let insert_at = 2.min(ps.queue.len());
                ps.queue.insert(insert_at, card.entry.id.clone());
            }
        }

        let should_update_srs = match practice_update_srs {
            Some(flag) => flag,
            None => !self.cram_mode,
        };

        let now = Utc::now();
        let (feedback, auto_pronounce, voice) = {
            let slot = &mut self.decks[deck_idx];
            let fb = if !should_update_srs {
                ReviewFeedback {
                    new_box_level: card.word_progress.box_level,
                    next_turn_gap: None,
                    next_interval_days: None,
                    summary_vi: if evaluation.is_correct {
                        "Chế độ ôn tự do (không thay đổi lịch SRS dài hạn)".to_string()
                    } else {
                        "Chế độ ôn tự do — sẽ hỏi lại sau 2 câu trong vòng này (không đổi lịch SRS)"
                            .to_string()
                    },
                }
            } else {
                let (updated_progress, fb) = apply_answer(
                    &slot.progress,
                    &card.entry.id,
                    outcome,
                    card.effective_base_turn,
                    now,
                );
                slot.progress = updated_progress;
                slot.stats = compute_deck_stats(&slot.deck, &slot.progress, now);
                if let Err(err) = save_progress(&slot.deck, &slot.progress) {
                    self.status_message = Some(format!("Cảnh báo lưu tiến trình: {err}"));
                }
                fb
            };
            (fb, slot.progress.auto_pronounce, slot.progress.voice_preference)
        };

        self.study_phase = if evaluation.is_correct {
            StudyPhase::FeedbackCorrect { feedback }
        } else {
            StudyPhase::FeedbackIncorrect {
                evaluation,
                feedback,
                retype_input: String::new(),
                retype_mismatch: false,
            }
        };

        if auto_pronounce {
            let spoken = Self::speech_text_for_entry(&card.entry);
            if let Err(err) = self.speaker.speak(&spoken, voice) {
                self.status_message = Some(format!("Lỗi phát âm: {err}"));
            }
        }
    }
}

fn make_active_card(
    slot: &DeckSlot,
    entry: &VocabEntry,
    reason: PromptReason,
    word_progress: WordProgress,
    effective_base_turn: u64,
) -> ActiveCard {
    let masked_example = entry
        .example
        .as_deref()
        .map(|s| mask_word_in_sentence(s, &entry.word));
    let meaning_siblings = slot.synonym_index.siblings_for(&slot.deck, entry);

    ActiveCard {
        entry: entry.clone(),
        reason,
        word_progress,
        masked_example,
        meaning_siblings,
        synonym_nudge: None,
        hint_level: 0,
        show_example_meaning: false,
        input: String::new(),
        empty_submit_notice: false,
        effective_base_turn,
    }
}

fn pop_last_word(text: &mut String) {
    while text.ends_with(' ') {
        text.pop();
    }
    while let Some(ch) = text.chars().last() {
        if ch == ' ' {
            break;
        }
        text.pop();
    }
}
